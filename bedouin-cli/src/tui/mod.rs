//! `bedouin tui` — the config and the plan, navigable, editable, diffable.
//!
//! Commands -- apply, sync, remove, absorb, adopt -- run as `bedouin <cmd> -y`
//! in a child whose output streams into a pane (`job.rs`). The one thing a
//! pane cannot do is take a sudo password: inside a raw-mode alternate screen
//! the prompt is invisible and the run hangs. So when sudo would ask, the TUI
//! steps out for `sudo -v` alone, then runs the command in the pane on the
//! credential that left behind. `$EDITOR` is suspended the same way.

mod art;
mod diff;
mod job;
mod model;
mod theme;
mod view;

use bedouin_core::host::OsHost;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::ExecutableCommand;
use model::{App, Mode, Pending, Section};
use ratatui::prelude::*;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

/// What the key handler asks the outer loop to do. Anything that needs the
/// terminal given back lives here rather than inside the handler, so there is
/// exactly one place that suspends and restores.
enum Step {
    Stay,
    Quit,
    Edit,
    Replan,
    Run(Pending),
}

pub fn run(host: &OsHost, config: Option<&Path>, cwd: &Path, verbose: bool) -> ExitCode {
    // Terminal first, then plan. Planning probes the machine and reads the
    // config, which is the one genuinely slow moment here -- doing it before
    // the screen exists spends that time on a blank terminal.
    let mut term = match enter() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("bedouin: could not start the terminal UI: {e}");
            return ExitCode::FAILURE;
        }
    };
    for frame in 1..=art::FRAMES {
        if term.draw(|f| view::splash(f, frame)).is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(45));
    }

    let mut app = match App::load(host, config, cwd) {
        Ok(a) => a,
        Err(e) => {
            let _ = leave(&mut term);
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };

    let code = loop {
        if let Mode::Job(j) = &mut app.mode {
            j.pump();
        }
        if term.draw(|f| view::draw(&mut app, f)).is_err() {
            break ExitCode::FAILURE;
        }
        let step = match key(&mut app, host) {
            Ok(s) => s,
            Err(e) => {
                app.note = Some(e);
                Step::Stay
            }
        };
        match step {
            Step::Stay => {}
            Step::Quit => break ExitCode::SUCCESS,
            Step::Replan => {
                app.note = Some(match app.replan(host, config, cwd) {
                    Ok(()) => "re-planned".into(),
                    Err(e) => e,
                });
            }
            Step::Edit => {
                let _ = leave(&mut term);
                let outcome = app.edit_in_editor(host, config, cwd);
                match enter() {
                    Ok(t) => term = t,
                    Err(e) => {
                        eprintln!("bedouin: {e}");
                        break ExitCode::FAILURE;
                    }
                }
                if let Err(e) = outcome {
                    app.note = Some(e);
                }
            }
            Step::Run(p) => {
                let root = app.needs_root() || matches!(p.args[0].as_str(), "sync" | "remove");
                if root && !sudo_ready() {
                    let _ = leave(&mut term);
                    println!("bedouin needs sudo for this run:");
                    let ok = std::process::Command::new("sudo")
                        .arg("-v")
                        .status()
                        .is_ok_and(|s| s.success());
                    match enter() {
                        Ok(t) => term = t,
                        Err(e) => {
                            eprintln!("bedouin: {e}");
                            break ExitCode::FAILURE;
                        }
                    }
                    if !ok {
                        app.note = Some("sudo was not granted; nothing ran".into());
                        continue;
                    }
                }
                let mut args = p.args.clone();
                if verbose {
                    args.insert(0, "-v".into());
                }
                match job::Job::start(&p.title, &args, config) {
                    Ok(j) => app.mode = Mode::Job(j),
                    Err(e) => app.note = Some(e),
                }
            }
        }
    };

    let _ = leave(&mut term);
    code
}

fn key(app: &mut App, host: &dyn bedouin_core::host::Host) -> Result<Step, String> {
    if !event::poll(Duration::from_millis(200)).map_err(|e| e.to_string())? {
        return Ok(Step::Stay);
    }
    let Event::Key(k) = event::read().map_err(|e| e.to_string())? else {
        return Ok(Step::Stay);
    };
    if k.kind != KeyEventKind::Press {
        return Ok(Step::Stay);
    }
    app.note = None;

    match &mut app.mode {
        // A form field being typed into. Everything is literal except the
        // three keys that end it.
        Mode::Form(form) => {
            match k.code {
                KeyCode::Esc => app.mode = Mode::Browse,
                KeyCode::Enter => {
                    let (creating, fields, idx, value) = (
                        form.creating,
                        form.fields.clone(),
                        form.idx,
                        form.value.clone(),
                    );
                    app.mode = Mode::Browse;
                    if creating {
                        app.commit_new(host, &fields, idx, &value)?;
                    } else {
                        app.commit_field(host, &fields[idx], &value)?;
                    }
                }
                // Between fields. Arrows and tab, not j/k: those are letters
                // you are trying to type into the value.
                KeyCode::Down | KeyCode::Tab => form.move_by(1),
                KeyCode::Up | KeyCode::BackTab => form.move_by(-1),
                KeyCode::Backspace => {
                    form.value.pop();
                }
                KeyCode::Char(c) => form.value.push(c),
                _ => {}
            }
            Ok(Step::Stay)
        }

        Mode::Confirm(_) => {
            let Mode::Confirm(p) = std::mem::replace(&mut app.mode, Mode::Browse) else {
                unreachable!()
            };
            Ok(match k.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => Step::Run(p),
                _ => Step::Stay,
            })
        }

        // A command running, or finished and waiting to be read.
        Mode::Job(j) => {
            match k.code {
                KeyCode::Down | KeyCode::Char('j') => j.scroll(1),
                KeyCode::Up | KeyCode::Char('k') => j.scroll(-1),
                KeyCode::PageDown => j.scroll(20),
                KeyCode::PageUp => j.scroll(-20),
                _ if j.done.is_some() => {
                    app.mode = Mode::Browse;
                    return Ok(Step::Replan);
                }
                _ => {}
            }
            Ok(Step::Stay)
        }

        Mode::Diff(_) => {
            match k.code {
                KeyCode::Down | KeyCode::Char('j') => app.scroll_diff(1),
                KeyCode::Up | KeyCode::Char('k') => app.scroll_diff(-1),
                _ => app.mode = Mode::Browse,
            }
            Ok(Step::Stay)
        }

        Mode::Browse => match k.code {
            KeyCode::Char('q') | KeyCode::Esc => Ok(Step::Quit),
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => Ok(Step::Quit),
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => {
                app.cycle_section(1);
                app.ensure(host);
                Ok(Step::Stay)
            }
            KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => {
                app.cycle_section(-1);
                app.ensure(host);
                Ok(Step::Stay)
            }
            KeyCode::Char(' ') if app.section == Section::Pickup => {
                app.toggle_mark();
                Ok(Step::Stay)
            }
            KeyCode::Enter if app.section == Section::Pickup => {
                app.add_picked(host)?;
                Ok(Step::Stay)
            }
            KeyCode::Char('p') if app.section == Section::Git => {
                app.push_selected(host);
                Ok(Step::Stay)
            }
            KeyCode::Char('s') => {
                app.ask(
                    "sync: pull the config and repos, push the ones you own, then apply?",
                    "bedouin sync",
                    &["sync", "-y"],
                );
                Ok(Step::Stay)
            }
            KeyCode::Char('x') => {
                match app.selected_entry() {
                    Some((name, lang)) => {
                        let mut args = vec!["remove", name.as_str(), "-y"];
                        if lang {
                            args.push("--language");
                        }
                        app.ask(
                            &format!("remove `{name}` from the config and apply?"),
                            &format!("bedouin remove {name}"),
                            &args,
                        );
                    }
                    None => app.note = Some("x removes a package or language".into()),
                }
                Ok(Step::Stay)
            }
            KeyCode::Char('A') => {
                app.ask(
                    "absorb: lift every hand edit of managed content back into the config?",
                    "bedouin absorb",
                    &["absorb", "-y"],
                );
                Ok(Step::Stay)
            }
            KeyCode::Char('C') => {
                app.ask(
                    "adopt: write the completion generators apply found into the config?",
                    "bedouin completions --adopt",
                    &["completions", "--adopt", "-y"],
                );
                Ok(Step::Stay)
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.move_by(1);
                Ok(Step::Stay)
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.move_by(-1);
                Ok(Step::Stay)
            }
            KeyCode::Char('g') => {
                app.select(0);
                Ok(Step::Stay)
            }
            KeyCode::Char('G') => {
                let last = app.rows().len().saturating_sub(1);
                app.select(last);
                Ok(Step::Stay)
            }
            KeyCode::Char('d') => {
                app.open_diff(host)?;
                Ok(Step::Stay)
            }
            KeyCode::Enter => {
                app.open_form();
                Ok(Step::Stay)
            }
            KeyCode::Char('n') => {
                app.open_new();
                Ok(Step::Stay)
            }
            KeyCode::Char('e') => Ok(Step::Edit),
            KeyCode::Char('r') => Ok(Step::Replan),
            KeyCode::Char('a') => {
                if app.plan_rows.is_empty() {
                    app.note = Some("nothing to apply".into());
                } else {
                    app.ask("apply these changes?", "bedouin apply", &["apply", "-y"]);
                }
                Ok(Step::Stay)
            }
            KeyCode::Char('1') => {
                app.go(Section::Plan);
                Ok(Step::Stay)
            }
            _ => Ok(Step::Stay),
        },
    }
}

/// Root, or sudo already holding a credential: nothing would prompt.
fn sudo_ready() -> bool {
    let root = std::process::Command::new("id")
        .arg("-u")
        .output()
        .is_ok_and(|o| o.stdout.trim_ascii() == b"0");
    root || std::process::Command::new("sudo")
        .args(["-n", "true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

type Term = Terminal<CrosstermBackend<std::io::Stdout>>;

fn enter() -> std::io::Result<Term> {
    enable_raw_mode()?;
    let mut out = std::io::stdout();
    out.execute(EnterAlternateScreen)?;
    let mut t = Terminal::new(CrosstermBackend::new(out))?;
    t.clear()?;
    Ok(t)
}

fn leave(term: &mut Term) -> std::io::Result<()> {
    disable_raw_mode()?;
    term.backend_mut().execute(LeaveAlternateScreen)?;
    term.show_cursor()
}

#[cfg(test)]
mod tests {
    use super::model::{App, Mode, Section};
    use super::view;
    use bedouin_core::host::{FakeHost, FakeRun};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::path::Path;

    const CONFIG: &str = r#"
version: 0
shell: bash
aliases:
  ll: ls -alh
languages:
  - { name: rust, installer: rustup }
packages:
  - name: jq
    from: apt
    version: "1.7"
files:
  - { src: templates/g.j2, dest: "~/.gitconfig" }
repos:
  - { url: "https://example.invalid/r", dest: "~/r" }
links:
  - { src: "~/r/x", dest: "~/x" }
"#;

    fn host() -> FakeHost {
        FakeHost::new()
            .with_env("HOME", "/home/t")
            .with_env("PATH", "/usr/bin:/bin")
            .with_env("BEDOUIN_EXE", "bedouin")
            .with_command("id -u", FakeRun::ok("1000"))
            .with_file(
                "/etc/os-release",
                "ID=ubuntu\nID_LIKE=debian\nVERSION_ID=\"24.04\"\n",
            )
            .with_binary("/usr/bin/apt-get")
            .with_file("/cfg/bedouin.yaml", CONFIG)
            .with_file("/cfg/templates/g.j2", "[user]\n\tname = {{ user }}\n")
    }

    fn app() -> App {
        App::load(
            &host(),
            Some(Path::new("/cfg/bedouin.yaml")),
            Path::new("/cfg"),
        )
        .expect("load")
    }

    fn screen(a: &mut App) -> String {
        let mut t = Terminal::new(TestBackend::new(100, 20)).expect("backend");
        t.draw(|f| view::draw(a, f)).expect("draw");
        t.backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn every_section_draws_and_names_itself() {
        let mut a = app();
        for s in Section::ALL {
            a.go(s);
            let out = screen(&mut a);
            assert!(
                out.contains(s.title()),
                "section `{}` does not name itself:\n{out}",
                s.title()
            );
        }
    }

    #[test]
    fn the_config_sections_show_what_the_config_declares() {
        let mut a = app();
        for (s, needle) in [
            (Section::Packages, "jq"),
            (Section::Files, ".gitconfig"),
            (Section::Repos, "example.invalid"),
            (Section::Links, "~/x"),
            (Section::Aliases, "ll"),
            (Section::Languages, "rust"),
        ] {
            a.go(s);
            let out = screen(&mut a);
            assert!(
                out.contains(needle),
                "`{needle}` missing from {}:\n{out}",
                s.title()
            );
        }
    }

    #[test]
    fn tab_moves_between_sections_and_wraps() {
        let mut a = app();
        assert!(a.section == Section::Plan);
        a.cycle_section(1);
        assert!(a.section == Section::Packages);
        a.cycle_section(-1);
        assert!(a.section == Section::Plan);
        // Backwards off the front lands on the last, not out of bounds.
        a.cycle_section(-1);
        assert!(a.section == Section::Env);
    }

    #[test]
    fn each_section_keeps_its_own_cursor() {
        let mut a = app();
        a.go(Section::Packages);
        a.move_by(1);
        let pkg = a.list_state().selected();
        a.go(Section::Aliases);
        a.select(0);
        a.go(Section::Packages);
        assert_eq!(a.list_state().selected(), pkg, "moving away lost the place");
    }

    #[test]
    fn the_cursor_cannot_leave_a_list() {
        let mut a = app();
        a.go(Section::Packages);
        for _ in 0..99 {
            a.move_by(1);
        }
        let last = a.rows().len() - 1;
        assert_eq!(a.list_state().selected(), Some(last));
        for _ in 0..99 {
            a.move_by(-1);
        }
        assert_eq!(a.list_state().selected(), Some(0));
    }

    #[test]
    fn a_form_offers_every_field_not_just_one() {
        let mut a = app();
        a.go(Section::Packages);
        a.select(0);
        a.open_form();
        let Mode::Form(f) = &a.mode else {
            panic!("a package should be editable")
        };
        let labels: Vec<&str> = f.fields.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(
            labels,
            ["from", "version", "only", "needs", "path", "script"],
            "every key edit.rs can set is offered"
        );
        // Seeded from what is WRITTEN, not from the resolved value.
        assert_eq!(f.value, "apt", "opens on the first field with its value");

        // And every field is reachable.
        let Mode::Form(f) = &mut a.mode else {
            unreachable!()
        };
        f.move_by(1);
        assert_eq!(f.fields[f.idx].label, "version");
        assert_eq!(f.value, "\"1.7\"", "reseeded from the config text");
        f.move_by(-1);
        assert_eq!(f.fields[f.idx].label, "from", "and it wraps back");

        assert!(screen(&mut a).contains("script"), "all of them are drawn");
    }

    #[test]
    fn a_conditional_value_is_offered_as_written_not_as_resolved() {
        // The hazard this design exists to avoid. `from: { macos: brew,
        // default: apt }` RESOLVES to `apt` on Linux; seeding the form from
        // the resolved value and committing would silently delete the macOS
        // arm. The form seeds from the config text instead.
        const COND: &str = "version: 0\nshell: bash\npackages:\n  \
                            - name: jq\n    from: { macos: brew, default: apt }\n";
        let h = host().with_file("/cfg/bedouin.yaml", COND);
        let mut a =
            App::load(&h, Some(Path::new("/cfg/bedouin.yaml")), Path::new("/cfg")).expect("load");
        a.go(Section::Packages);
        a.select(0);
        a.open_form();
        let Mode::Form(f) = &a.mode else {
            panic!("no form")
        };
        assert_eq!(
            f.value, "{ macos: brew, default: apt }",
            "the condition is what you edit, not the arm this machine won"
        );

        // Committing it back unchanged leaves the config alone.
        let field = f.fields[f.idx].clone();
        let value = f.value.clone();
        a.mode = Mode::Browse;
        a.commit_field(&h, &field, &value).expect("commit");
        let after = String::from_utf8(
            bedouin_core::host::Host::read(&h, Path::new("/cfg/bedouin.yaml"))
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert!(
            after.contains("{ macos: brew, default: apt }"),
            "the macOS arm survives:\n{after}"
        );
    }

    #[test]
    fn a_package_can_be_added_and_lands_in_the_config() {
        let h = host();
        let mut a =
            App::load(&h, Some(Path::new("/cfg/bedouin.yaml")), Path::new("/cfg")).expect("load");
        a.go(Section::Packages);
        a.open_new();
        let Mode::Form(f) = &a.mode else {
            panic!("no form")
        };
        assert!(f.creating, "this form creates rather than edits");
        let mut fields = f.fields.clone();
        assert_eq!(
            fields.iter().map(|x| x.label.as_str()).collect::<Vec<_>>(),
            ["name", "from", "version"]
        );
        fields[0].current = "ripgrep".into();
        fields[1].current = "apt".into();
        a.mode = Mode::Browse;
        a.commit_new(&h, &fields, 2, "").expect("create");

        let after = String::from_utf8(
            bedouin_core::host::Host::read(&h, Path::new("/cfg/bedouin.yaml"))
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert!(
            after.contains("ripgrep"),
            "the package is written:\n{after}"
        );
        // And what changed is shown, as with any other edit.
        assert!(matches!(a.mode, Mode::Diff(_)), "the addition is diffed");
    }

    #[test]
    fn adding_needs_a_name_and_a_manager() {
        let h = host();
        let mut a =
            App::load(&h, Some(Path::new("/cfg/bedouin.yaml")), Path::new("/cfg")).expect("load");
        a.go(Section::Packages);
        a.open_new();
        let Mode::Form(f) = &a.mode else {
            panic!("no form")
        };
        let fields = f.fields.clone();
        a.mode = Mode::Browse;

        let e = a.commit_new(&h, &fields, 0, "  ").expect_err("no name");
        assert!(e.contains("name is required"), "{e}");

        let mut named = fields.clone();
        named[0].current = "x".into();
        named[1].current = String::new();
        let e = a.commit_new(&h, &named, 2, "").expect_err("no manager");
        assert!(e.contains("`from` is required"), "{e}");
    }

    #[test]
    fn a_section_with_no_way_to_add_says_so() {
        let mut a = app();
        a.go(Section::Repos);
        a.open_new();
        assert!(matches!(a.mode, Mode::Browse), "no form opens");
        let n = a.note.clone().unwrap_or_default();
        assert!(n.contains("press e"), "and it points at the editor: {n}");
    }

    #[test]
    fn a_row_with_no_editable_field_opens_nothing() {
        let mut a = app();
        a.go(Section::Repos);
        a.select(0);
        a.open_form();
        assert!(matches!(a.mode, Mode::Browse), "nothing opens");
        assert!(a.note.is_some(), "and it says why");
    }

    #[test]
    fn a_diff_of_a_file_shows_what_apply_would_write() {
        let mut a = app();
        a.go(Section::Plan);
        // Find the gitconfig row rather than assuming an index.
        let i = a
            .rows()
            .iter()
            .position(|r| r.name.contains(".gitconfig"))
            .expect("the template is in the plan");
        a.select(i);
        a.open_diff(&host()).expect("diff");
        match &a.mode {
            Mode::Diff(v) => assert!(!v.rows.is_empty(), "a new file is all additions"),
            _ => panic!("expected a diff, note={:?}", a.note),
        }
        assert!(
            screen(&mut a).contains("name ="),
            "the rendered text is shown"
        );
    }

    #[test]
    fn editing_a_field_writes_it_and_shows_the_config_diff() {
        let h = host();
        let mut a =
            App::load(&h, Some(Path::new("/cfg/bedouin.yaml")), Path::new("/cfg")).expect("load");
        a.go(Section::Packages);
        a.select(0);
        a.open_form();
        let Mode::Form(f) = &a.mode else {
            panic!("no form")
        };
        let field = f.fields[f.idx].clone();
        a.mode = Mode::Browse;
        a.commit_field(&h, &field, "1.8").expect("commit");

        // The config on the (fake) disk really changed...
        let written = String::from_utf8(
            bedouin_core::host::Host::read(&h, Path::new("/cfg/bedouin.yaml"))
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert!(
            written.contains("1.8"),
            "the new value was written:\n{written}"
        );

        // ...and what changed is on screen, both sides.
        match &a.mode {
            Mode::Diff(v) => {
                let text = format!("{:?}", v.rows);
                assert!(text.contains("1.7"), "the old value is shown as removed");
                assert!(text.contains("1.8"), "the new value is shown as added");
            }
            _ => panic!("an edit should show its diff, note={:?}", a.note),
        }
    }

    #[test]
    fn an_inline_entry_says_to_use_the_editor_rather_than_a_yaml_error() {
        // Most real configs write packages as `- { name: jq, from: apt }`, and
        // the text surgery cannot change a key already inside the braces. It
        // refuses rather than corrupting -- but the refusal has to be readable.
        const FLOW: &str = "version: 0\nshell: bash\npackages:\n  \
                            - { name: jq, from: apt, version: \"1.7\" }\n";
        let h = host().with_file("/cfg/bedouin.yaml", FLOW);
        let mut a =
            App::load(&h, Some(Path::new("/cfg/bedouin.yaml")), Path::new("/cfg")).expect("load");
        a.go(Section::Packages);
        a.select(0);
        a.open_form();
        let Mode::Form(f) = &a.mode else {
            panic!("no form")
        };
        let field = f.fields[f.idx].clone();
        a.mode = Mode::Browse;

        let err = a.commit_field(&h, &field, "1.8").expect_err("must refuse");
        assert!(err.contains("press e"), "points at the editor: {err}");
        assert!(!err.contains("indicator"), "not a raw yaml error: {err}");
    }

    #[test]
    fn the_aside_opens_out_the_selected_item() {
        let mut a = app();
        a.go(Section::Packages);
        a.select(0);
        let out = screen(&mut a);
        assert!(out.contains("details"), "the pane is titled:\n{out}");
        // Fields the list has no room for, which is the point of the pane.
        assert!(out.contains("from"), "shows where it comes from:\n{out}");
        assert!(out.contains("apt"), "and the value:\n{out}");
    }

    #[test]
    fn the_aside_follows_the_cursor() {
        let mut a = app();
        a.go(Section::Aliases);
        a.select(0);
        let first = screen(&mut a);
        assert!(first.contains("expands to"), "alias detail:\n{first}");
        assert!(first.contains("ls -alh"), "the alias value:\n{first}");
    }

    #[test]
    fn a_narrow_terminal_drops_the_aside_rather_than_crushing_it() {
        let mut a = app();
        a.go(Section::Packages);
        let mut t = Terminal::new(TestBackend::new(70, 20)).expect("backend");
        t.draw(|f| view::draw(&mut a, f)).expect("draw");
        let out: String = t
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(!out.contains("details"), "no aside at 70 cols:\n{out}");
        assert!(out.contains("jq"), "but the list is still there:\n{out}");
    }

    #[test]
    fn confirming_is_asked_for_before_applying() {
        let mut a = app();
        assert!(matches!(a.mode, Mode::Browse));
        a.ask("apply these changes?", "bedouin apply", &["apply", "-y"]);
        assert!(screen(&mut a).contains("y / n"), "it asks first");
    }

    #[test]
    fn pickup_marks_rows_and_adds_them_in_one_edit() {
        let apt = bedouin_core::recipe::list_manual(bedouin_core::facts::Manager::Apt)
            .unwrap()
            .display();
        let h = host()
            .with_command(&apt, FakeRun::ok("htop\nbtop\njq"))
            .with_file("/home/t/.zsh_history", ": 1:0;btop\n");
        let mut a =
            App::load(&h, Some(Path::new("/cfg/bedouin.yaml")), Path::new("/cfg")).expect("load");
        a.go(Section::Pickup);
        a.ensure(&h);
        let out = screen(&mut a);
        assert!(out.contains("htop") && out.contains("btop"), "{out}");
        assert!(!out.contains(" jq "), "declared, so not offered:\n{out}");
        // Mark both, add them together.
        a.select(0);
        a.toggle_mark();
        a.toggle_mark();
        assert_eq!(a.marks.len(), 2);
        a.add_picked(&h).expect("add");
        let text =
            String::from_utf8(h.files.borrow()[Path::new("/cfg/bedouin.yaml")].clone()).unwrap();
        assert!(
            text.contains("name: htop") && text.contains("name: btop"),
            "{text}"
        );
        assert!(matches!(a.mode, Mode::Diff(_)), "the edit is shown");
    }
}
