//! The only thing that runs on a fresh machine.

mod install;
mod provision;
mod release;
mod selfcmd;
mod sidecar;
#[cfg(feature = "tui")]
mod tui;

use bedouin_core::host::OsHost;
use bedouin_core::run;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "bedouin", version, about = "Declarative environment manager")]
struct Cli {
    /// Config file. Otherwise $BEDOUIN_CONFIG, ./bedouin.yaml, then
    /// ~/.config/bedouin/bedouin.yaml.
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,
    /// Show which arm won for each conditional value, and what `only:` pruned.
    #[arg(short, long, global = true)]
    verbose: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Clone)]
enum DaemonAction {
    /// Write the unit file and print how to enable it.
    Install {
        /// Seconds between reconciles.
        #[arg(long, default_value_t = 900)]
        interval: u64,
    },
    /// Remove the unit file.
    Uninstall,
}

#[derive(Subcommand, Clone)]
enum SelfAction {
    /// Check for a newer release, then install it. Exits 2 under `--check`
    /// when there is one.
    Upgrade {
        /// Report what is out of date and stop. Exit 2 means an update is
        /// available, the same way `plan` means changes are pending.
        #[arg(long)]
        check: bool,
        /// Install it without asking.
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// What is installed on this machine. Needs no network.
    Version,
}

#[derive(Subcommand)]
enum Command {
    /// Show what apply would do. Exits 2 when changes are pending.
    Plan {
        /// Also write the plan, so `apply -f` can run exactly this one later.
        #[arg(short, long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Print the resolved facts for this machine.
    Facts,
    /// Write a starter config here.
    Init,
    /// Pull the config repository, then apply what changed.
    Sync {
        #[arg(short = 'y', long)]
        yes: bool,
        /// Turn committing and pushing after each edit on or off for this
        /// clone, then exit. Off is for batching edits: make them, then run
        /// `bedouin sync` once.
        #[arg(long, value_name = "on|off")]
        auto: Option<String>,
        /// Steps not to run, by id or name, comma separated. The same as on
        /// `apply`: for the one step this machine cannot do yet, so it does
        /// not strand the rest.
        #[arg(long, value_name = "STEP", value_delimiter = ',')]
        skip: Vec<String>,
    },
    /// Set an alias in the config, then apply.
    Alias {
        /// `name=value`, e.g. `gs=git status`.
        spec: String,
        /// Scope it to a package instead of making it global.
        #[arg(long, value_name = "PACKAGE")]
        package: Option<String>,
        #[arg(long)]
        no_apply: bool,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Set a package's completion generator, then apply. Or, with --adopt,
    /// write the generators apply found by itself into the config.
    Completions {
        /// The package the completions belong to.
        #[arg(required_unless_present = "adopt")]
        package: Option<String>,
        /// The command that prints them, e.g. `-- zellij setup --dump-completion {{ shell.name }}`.
        #[arg(last = true, required_unless_present = "adopt")]
        generate: Vec<String>,
        /// Write every generator apply detected into the config, so the next
        /// machine runs it without having to look.
        #[arg(long, conflicts_with_all = ["package", "generate"])]
        adopt: bool,
        #[arg(long)]
        no_apply: bool,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Add a package to the config, then apply.
    Add {
        /// `manager:package` or `manager:package@version`, e.g. `cargo:zellij@0.40.1`.
        spec: String,
        /// Also give it an alias: `--alias z=zellij`. Repeatable.
        #[arg(long, value_name = "NAME=VALUE")]
        alias: Vec<String>,
        /// Also set its completion generator, as one command string.
        #[arg(long, value_name = "COMMAND")]
        completions: Option<String>,
        /// Also add a PATH entry it owns. Repeatable.
        #[arg(long, value_name = "DIR")]
        path: Vec<String>,
        #[arg(long)]
        no_apply: bool,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Apply once if anything drifted, then exit. What the timer runs.
    Reconcile {
        /// Stay resident and re-check on an interval instead of exiting.
        #[arg(long)]
        watch: bool,
        /// Seconds between checks under --watch.
        #[arg(long, default_value_t = 900)]
        interval: u64,
    },
    /// Write the unit file that runs `reconcile` unattended.
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
    /// Lift hand edits of managed content back into the config.
    Absorb {
        /// Absorb everything absorbable without asking.
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Install a binary from a GitHub release. `org/repo`, optionally
    /// `@tag`, `@prerelease`, or `@/regex/` for repositories that publish
    /// several products from one place.
    Install {
        /// `org/repo[@selector]`, e.g. `sharkdp/fd` or `helix-editor/helix@prerelease`.
        spec: String,
        /// Use this release file instead of choosing one.
        #[arg(long)]
        asset: Option<String>,
        /// Call the installed binary this.
        #[arg(long)]
        bin: Option<String>,
        /// Install without asking.
        #[arg(short = 'y', long)]
        yes: bool,
        /// Write a `curl … | sh` installer for this release to stdout instead
        /// of installing. Pinned to the release it was generated from.
        #[arg(long)]
        generate: bool,
    },
    /// What is on this machine that the config does not declare, ranked by
    /// how much you use it. Pick rows to add them in one edit.
    Pickup {
        /// Add these rows without asking: `1-3,5`, or `all` for every one that
        /// can be added.
        #[arg(long, value_name = "ROWS")]
        add: Option<String>,
        #[arg(long)]
        no_apply: bool,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// List the environment variables this config reads.
    Env {
        /// Write a commented .env.bedouin beside the config.
        #[arg(long)]
        write: bool,
    },
    /// Report managed content that changed since the last apply.
    Doctor,
    /// Drop a package or language from the config, then apply.
    Remove {
        /// The package name. Use --language for a toolchain.
        name: String,
        /// Remove from `languages:` rather than `packages:`.
        #[arg(long)]
        language: bool,
        /// Edit the config and stop, without applying.
        #[arg(long)]
        no_apply: bool,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Make the machine match the config.
    Apply {
        /// Apply a plan written earlier by `plan -o`, rather than re-planning.
        #[arg(short = 'f', long, value_name = "FILE")]
        plan: Option<PathBuf>,
        /// Show what would change and stop. Same as `plan`.
        #[arg(long)]
        dry_run: bool,
        /// Skip the confirmation prompt.
        #[arg(short = 'y', long)]
        yes: bool,
        /// Steps not to run, by id (`package/jq`) or name (`jq`), comma
        /// separated. For the one step a machine cannot do yet -- a package
        /// from a repository you have not added -- so it does not strand the
        /// rest of the run.
        #[arg(long, value_name = "STEP", value_delimiter = ',')]
        skip: Vec<String>,
    },
    /// Show the plan on screen, with a key to apply it.
    #[cfg(feature = "tui")]
    Tui,
    /// Serve the web UI. Runs `bedouin-ui`, fetching it once if it is absent:
    /// the HTTP stack and the built assets live there, not in this binary.
    Ui {
        #[arg(short, long, default_value_t = 7777)]
        port: u16,
        /// Address to bind. Loopback by default: the UI has no
        /// authentication, so `0.0.0.0` means anyone who can reach the port
        /// can read this machine's configuration.
        #[arg(short = 'H', long, default_value = "127.0.0.1")]
        hostname: String,
        /// Fetch `bedouin-ui` without asking, if it is missing.
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Install bedouin on a machine over ssh, clone the config, apply.
    /// Your agent is forwarded for the first clone; nothing credential-shaped
    /// is stored on the machine unless you pass --env.
    Ssh {
        /// An ssh destination: user@host, or a Host alias from ~/.ssh/config.
        target: String,
        /// Config repository to clone there. Defaults to this machine's own
        /// config repo `origin`.
        #[arg(long)]
        repo: Option<String>,
        /// Provision without asking.
        #[arg(short = 'y', long)]
        yes: bool,
        /// Environment assignments for the install script, e.g.
        /// `BEDOUIN_VERSION=0.21.1`. Else $BEDOUIN_INSTALL_OPTIONS.
        #[arg(long, value_name = "VAR=VALUE ...")]
        install_options: Option<String>,
        /// Extra arguments for `git clone` of the config, e.g. `--branch dev`.
        /// Else $BEDOUIN_CLONE_OPTIONS.
        #[arg(long, value_name = "ARGS")]
        clone_options: Option<String>,
        /// Extra arguments for `bedouin sync` on the machine, e.g.
        /// `--skip language/go`. Else $BEDOUIN_APPLY_OPTIONS.
        #[arg(long, value_name = "ARGS")]
        apply_options: Option<String>,
        /// Also copy `.env.bedouin` from beside this config to the machine
        /// (mode 600), so its applies see the same variables. Off by default:
        /// the file usually holds secrets.
        #[arg(long)]
        env: bool,
        /// Extra arguments handed to ssh verbatim, e.g. `-- -p 2222 -i key`.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        ssh_args: Vec<String>,
    },
    /// Write a cloud-init user-data file: install bedouin, clone the config
    /// with a read-only deploy key, apply on first boot. age-encrypted,
    /// because the file holds a private key.
    Cloudinit {
        /// Config repository the machine will clone. Defaults to this
        /// machine's own config repo `origin`; must be ssh-cloneable.
        #[arg(long)]
        repo: Option<String>,
        /// Where to write it.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Skip encryption. The file then holds a plain private key.
        #[arg(long)]
        plain: bool,
    },
    /// This binary and the pieces released with it. Not `bedouin upgrade`:
    /// that would read as upgrading the packages bedouin manages, which it
    /// deliberately does not do.
    #[command(name = "self")]
    Selfy {
        #[command(subcommand)]
        action: SelfAction,
    },
    /// Print bedouin's own completion script. Hidden: the plan runs it for
    /// you, and `bedouin completions` is the one that takes a package.
    #[command(hide = true)]
    CompletionScript {
        /// bash, zsh or fish.
        shell: String,
    },
}

fn run_apply(
    host: &OsHost,
    outcome: run::Outcome,
    _verbose: bool,
    skip: &std::collections::BTreeSet<String>,
) -> ExitCode {
    // Exclusive for the length of the run: two applies sharing one state file
    // is how an item ends up owned by neither.
    let _lock = match bedouin_core::host::StateLock::acquire(&bedouin_core::state::default_path(
        &outcome.facts.home,
    )) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };

    // sudo's timestamp expires after 15 minutes by default and a real apply can
    // outlast that, so "one prompt, up front" needs refreshing to stay true.
    // Whenever sudo needs a password, not only when the plan shows a root
    // step: a fallback or a manager's own installer can ask halfway through.
    // Refreshing a timestamp nobody has created yet is a harmless no-op.
    let _keepalive = (outcome.facts.privilege == bedouin_core::facts::Privilege::Password)
        .then(bedouin_core::host::SudoKeepalive::start);

    println!();
    let report = match bedouin_core::apply::apply(
        &outcome.plan,
        &outcome.config,
        &outcome.facts,
        outcome.state,
        host,
        skip,
        &mut print_line,
    ) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };
    print!("{}", report.render());
    if report.ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The machine already matches the plan. Still a pass through apply, quietly:
/// nothing to do is not nothing to record -- a package `bedouin add` just
/// declared and the machine already had must reach state -- and an already
/// installed tool is where an undeclared completion generator is found.
fn converged(
    host: &OsHost,
    outcome: run::Outcome,
    skip: &std::collections::BTreeSet<String>,
    nothing: &str,
) -> ExitCode {
    let _lock = match bedouin_core::host::StateLock::acquire(&bedouin_core::state::default_path(
        &outcome.facts.home,
    )) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };
    match bedouin_core::apply::apply(
        &outcome.plan,
        &outcome.config,
        &outcome.facts,
        outcome.state,
        host,
        skip,
        &mut print_line,
    ) {
        Ok(r) if r.ok() && r.completed.is_empty() => {
            println!("{nothing}");
            ExitCode::SUCCESS
        }
        Ok(r) => {
            print!("{}", r.render());
            if r.ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("bedouin: the machine matches, but the record could not be saved: {e}");
            ExitCode::FAILURE
        }
    }
}

/// How a step's output looks. Command chatter is dimmed and indented so the
/// headings between steps are what the eye catches; a heading is bold, and
/// stderr is red.
fn print_line(line: bedouin_core::host::Line) {
    use bedouin_core::host::Line;
    use bedouin_core::style;
    match line {
        Line::Step { index, total, id } => println!(
            "\n{} {}",
            style::blue("::"),
            style::bold(&format!("[{index}/{total}] {id}"))
        ),
        // The CLI already shows failure in the report; a tick per step would
        // double every line for no gain.
        Line::StepEnd { .. } => {}
        Line::Out(s) => println!("   {}", style::dim(&s)),
        Line::Err(s) => eprintln!("   {}", style::red(&s)),
    }
}

fn confirm_absorb() -> bool {
    use std::io::Write;
    print!("  Lift this into the config? [y/N] ");
    let _ = std::io::stdout().flush();
    let mut a = String::new();
    if std::io::stdin().read_line(&mut a).is_err() {
        return false;
    }
    matches!(a.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Write an edited config, then prove it still loads.
///
/// The edit was written before anything checked it could still be read, and
/// `main` loads the config before dispatching ANY subcommand -- so a bad edit
/// bricked the tool: plan, doctor, facts and remove itself all died at load,
/// and the only way out was a text editor. Back up, write, verify, restore on
/// failure.
/// `bedouin facts`, on the loaded document and the probe alone.
fn cmd_facts(host: &OsHost, config: Option<&std::path::Path>, cwd: &std::path::Path) -> ExitCode {
    let (_, facts) = match run::load_only(host, config, cwd) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Names only. The values are the same secrets class the plan artifact
    // withholds, and this output ends up in bug reports.
    let mut facts = facts;
    facts.env = facts
        .env
        .keys()
        .map(|k| (k.clone(), "<set>".to_string()))
        .collect();
    match serde_json::to_string_pretty(&facts) {
        Ok(j) => println!("{j}"),
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn cmd_env(
    host: &OsHost,
    config: Option<&std::path::Path>,
    cwd: &std::path::Path,
    write: bool,
) -> ExitCode {
    let (loaded, facts) = match run::load_only(host, config, cwd) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };
    use bedouin_core::envfile;
    let refs = envfile::referenced(&loaded.raw, &facts.env, &loaded.root, host);
    if refs.is_empty() {
        println!("This config reads no environment variables.");
        return ExitCode::SUCCESS;
    }

    println!("Variables this config reads:\n");
    let w = refs.iter().map(|r| r.name.len()).max().unwrap_or(4);
    for r in &refs {
        // Names and set/unset, never values -- this output lands in
        // bug reports.
        println!(
            "  {:<w$}  {:<7}  {}{}",
            r.name,
            if r.set { "set" } else { "not set" },
            r.site,
            // A `match:` on an unset variable is not a failure -- the target
            // simply does not match. Different from a template guarded by
            // `| default(...)`, and worth saying differently.
            //
            // From `match_key`, not from the site string: `targets.work.vars.x`
            // starts with `targets.` too, and is an ordinary template read that
            // fails like any other.
            if r.match_key {
                "   (a target; unset just means it will not match)"
            } else if r.has_default {
                "   (has a default)"
            } else {
                ""
            },
            w = w
        );
    }
    let unset: Vec<&_> = refs.iter().filter(|r| !r.set).collect();
    let risky = unset.iter().filter(|r| !r.has_default).count();
    println!();
    if unset.is_empty() {
        println!("All set.");
    } else {
        println!("{} of {} unset.", unset.len(), refs.len());
        if risky > 0 {
            let (s_, v) = if risky == 1 {
                ("", "has")
            } else {
                ("s", "have")
            };
            println!("{risky} of those{s_} {v} no default and will fail to resolve.");
        }
    }

    if write {
        let path = envfile::path_beside(&loaded.root);
        if path.exists() {
            eprintln!(
                "bedouin: {} already exists. Refusing to overwrite it",
                path.display()
            );
            return ExitCode::FAILURE;
        }
        if let Err(e) = std::fs::write(&path, envfile::scaffold(&refs)) {
            eprintln!("bedouin: {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
        println!("\nWrote {}", path.display());
        println!("Bedouin reads it before resolving facts, so what you put there takes effect.");

        // It holds values; it does not belong in the repository.
        let gi = loaded.root.join(".gitignore");
        if gi.exists() {
            let cur = std::fs::read_to_string(&gi).unwrap_or_default();
            if !cur.lines().any(|l| l.trim() == envfile::FILE_NAME) {
                let sep = if cur.ends_with('\n') || cur.is_empty() {
                    ""
                } else {
                    "\n"
                };
                if std::fs::write(&gi, format!("{cur}{sep}{}\n", envfile::FILE_NAME)).is_ok() {
                    println!("Added it to {}", gi.display());
                }
            }
        } else {
            println!("It holds values -- add it to your .gitignore.");
        }
    }
    ExitCode::SUCCESS
}

/// Set a package's `completions.generate`, as a YAML argv list.
fn set_completions(
    text: &str,
    package: &str,
    argv: &[String],
) -> Result<String, bedouin_core::schema::ConfigError> {
    let list = argv
        .iter()
        .map(|a| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(", ");
    // `generate:` sits under `completions:`, so the field is the whole block.
    bedouin_core::edit::set_field(
        text,
        bedouin_core::edit::Section::Packages,
        package,
        "completions",
        &format!("{{ generate: [{list}] }}"),
    )
}

/// Split a command string into argv.
///
/// Whitespace separates words, except inside `{{ ... }}` -- a naive split turns
/// `{{ shell.name }}` into three arguments and the template stops being one.
/// Quotes group too, so a generator with a real argument survives. Anything
/// with actual shell syntax should use the `--` form, which needs no guessing.
fn shell_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                depth += 1;
                cur.push(c);
                cur.push(chars.next().unwrap_or('{'));
            }
            '}' if chars.peek() == Some(&'}') && depth > 0 => {
                depth -= 1;
                cur.push(c);
                cur.push(chars.next().unwrap_or('}'));
            }
            '\'' | '"' if quote.is_none() => quote = Some(c),
            c if Some(c) == quote => quote = None,
            c if c.is_whitespace() && depth == 0 && quote.is_none() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Edit the config, verify it still loads, then apply -- the shape every
/// config-editing command shares.
#[allow(clippy::too_many_arguments)]
fn edit_then_apply(
    host: &OsHost,
    outcome: &run::Outcome,
    cli_config: Option<&std::path::Path>,
    verbose: bool,
    cwd: &std::path::Path,
    no_apply: bool,
    yes: bool,
    edit: impl FnOnce(&str) -> Result<String, bedouin_core::schema::ConfigError>,
    done: &str,
) -> ExitCode {
    let entry = &outcome.loaded.entry;
    let text = match std::fs::read_to_string(entry) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("bedouin: {}: {e}", entry.display());
            return ExitCode::FAILURE;
        }
    };
    let edited = match edit(&text) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };
    let after = match run::write_verified(host, entry, &edited, cli_config, cwd) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!("{done}");
    autosync(host, entry, done);
    if no_apply {
        return ExitCode::SUCCESS;
    }
    if !after.plan.has_changes() {
        println!("Nothing to do on this machine.");
        return ExitCode::SUCCESS;
    }
    print!("{}", after.plan.render(verbose));
    if !yes && !confirm() {
        println!("Config edited, nothing applied.");
        return ExitCode::SUCCESS;
    }
    run_apply(host, after, verbose, &Default::default())
}

/// Commit (and push) an edit bedouin just made to the config, and say so in
/// one line. Never fails the command: the edit is on disk either way.
fn autosync(host: &OsHost, entry: &std::path::Path, msg: &str) {
    use bedouin_core::gitsync::Synced;
    let root = entry.parent().unwrap_or(std::path::Path::new("."));
    match bedouin_core::gitsync::after_edit(host, root, msg) {
        Synced::NotARepo => {}
        Synced::Off => {
            println!("  git sync is off for this config; `bedouin sync` commits and pushes")
        }
        Synced::Committed => println!("  committed"),
        Synced::Pushed => println!("  committed and pushed"),
        Synced::PushFailed(e) => eprintln!(
            "bedouin: committed, but the push failed: {e}\n  `bedouin sync` pulls and pushes again"
        ),
        Synced::Failed(e) => eprintln!("bedouin: the edit is saved but was not committed: {e}"),
    }
}

/// Applying changes a machine, so say so and wait.
fn confirm() -> bool {
    use std::io::Write;
    print!("\nApply these changes? [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

const STARTER: &str = r#"# bedouin.yaml -- one config, every machine.
#
# `bedouin plan` shows what would change; `bedouin apply` makes it so.
# Anything conditional is written as a mapping: `{ macos: brew, default: apt }`.
version: 0

# The shell you are configuring. On a fresh box this is usually NOT the shell
# you are running, which is why it is declared rather than detected.
shell: zsh

vars:
  editor: nvim

# Named conditions. Use one wherever a built-in arm name is not enough --
# a distro version, a hostname, an environment variable.
# targets:
#   - name: work
#     match: { env: { BEDOUIN_PROFILE: work } }

aliases:
  ll: ls -alh

packages:
  - name: jq
    # A mapping means branches. `default:` is what runs on a machine none of
    # the named arms match. Without one, such a machine is an error rather than
    # a fallback -- deliberately: a missing default means you have not decided
    # yet, and bedouin would rather say so than guess on your behalf.
    from: { macos: brew, debian-like: apt, suse-like: zypper, default: apt }

# files:
#   - src: templates/gitconfig.j2
#     dest: ~/.gitconfig
"#;

/// Run a prebuilt command, keeping only stderr for the failure message.
fn run_quiet(host: &OsHost, cmd: &bedouin_core::host::Cmd) -> Result<(), String> {
    let mut err = String::new();
    let status = bedouin_core::host::Host::run(host, cmd, &mut |l| {
        if let bedouin_core::host::Line::Err(s) = l {
            err.push_str(&s);
            err.push('\n');
        }
    })
    .map_err(|e| e.to_string())?;
    if status.ok() {
        Ok(())
    } else if err.trim().is_empty() {
        Err(format!("`{}` failed", cmd.display()))
    } else {
        Err(err.trim().to_string())
    }
}

fn git(root: &std::path::Path, args: &[&str]) -> Result<String, String> {
    // Through the shared builder: prompt disabled, gh borrowed when
    // installed. `bedouin sync` against a private config repository is the
    // most likely place any of that matters.
    let host = OsHost::new();
    let mut full = vec!["-C".to_string(), root.display().to_string()];
    full.extend(args.iter().map(|s| s.to_string()));
    let cmd = bedouin_core::gitcmd::git(&host, std::env::vars().collect(), &full);
    let (mut out, mut err) = (String::new(), String::new());
    let status = bedouin_core::host::Host::run(&host, &cmd, &mut |l| match l {
        bedouin_core::host::Line::Out(s) => {
            out.push_str(&s);
            out.push('\n');
        }
        bedouin_core::host::Line::Err(s) => {
            err.push_str(&s);
            err.push('\n');
        }
        // Step markers are for the apply renderer; a one-off git has none.
        _ => {}
    })
    .map_err(|e| e.to_string())?;
    if status.ok() {
        Ok(out.trim().to_string())
    } else {
        Err(if err.trim().is_empty() {
            format!("git {} failed", args.join(" "))
        } else {
            err.trim().to_string()
        })
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Decided once, here: a pipe or a CI log gets plain text, and NO_COLOR is
    // honoured because output this long ends up in files and bug reports.
    bedouin_core::style::set_enabled(
        std::io::IsTerminal::is_terminal(&std::io::stdout())
            && std::env::var_os("NO_COLOR").is_none()
            && std::env::var("TERM").map(|t| t != "dumb").unwrap_or(true),
    );
    let host = OsHost::new();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    // `init` has no config to load yet, so it runs before the pipeline.
    if matches!(cli.command, Command::Init) {
        let target = cli
            .config
            .clone()
            .unwrap_or_else(|| cwd.join("bedouin.yaml"));
        if target.exists() {
            eprintln!(
                "bedouin: {} already exists. Refusing to overwrite it",
                target.display()
            );
            return ExitCode::FAILURE;
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
            let _ = std::fs::create_dir_all(parent.join("templates"));
        }
        if let Err(e) = std::fs::write(&target, STARTER) {
            eprintln!("bedouin: {}: {e}", target.display());
            return ExitCode::FAILURE;
        }
        println!("Wrote {}", target.display());
        println!("Next: edit it, then `bedouin plan`.");
        return ExitCode::SUCCESS;
    }

    // `env` diagnoses configs that will not resolve, so it must not need
    // resolution -- it runs on the loaded document and the facts alone.
    if let Command::Env { write } = cli.command {
        return cmd_env(&host, cli.config.as_deref(), &cwd, write);
    }

    // `facts` answers "what does bedouin think this machine is", which is a
    // question about the MACHINE, not the config. Computing it from a full
    // plan meant a config that would not resolve -- a package with no arm for
    // this platform, say -- took `facts` down with it, on exactly the
    // unsupported box where it is the first thing you would reach for.
    if matches!(cli.command, Command::Facts) {
        return cmd_facts(&host, cli.config.as_deref(), &cwd);
    }

    // Emits a script and exits; it needs no config, and the plan step that
    // runs it must work before anything is resolved.
    if let Command::CompletionScript { shell } = &cli.command {
        use clap::CommandFactory;
        let Some(gen) = (match shell.as_str() {
            "bash" => Some(clap_complete::Shell::Bash),
            "zsh" => Some(clap_complete::Shell::Zsh),
            "fish" => Some(clap_complete::Shell::Fish),
            _ => None,
        }) else {
            eprintln!("bedouin: no completion for `{shell}`\n  known: bash, zsh, fish");
            return ExitCode::FAILURE;
        };
        clap_complete::generate(gen, &mut Cli::command(), "bedouin", &mut std::io::stdout());
        return ExitCode::SUCCESS;
    }

    // Hands over to another binary; it needs no config resolved here, and
    // the config path is passed straight through.
    if let Command::Ui {
        port,
        ref hostname,
        yes,
    } = cli.command
    {
        return sidecar::run(&host, cli.config.as_deref(), hostname, port, yes);
    }

    // `self` is about the binary, not the machine's configuration. Resolving
    // a config first would make `self upgrade` fail on exactly the box whose
    // broken config you are upgrading to fix.
    // Provisioning talks to OTHER machines; the local config is only read
    // to find the repo URL, and lazily.
    if let Command::Ssh {
        ref target,
        ref repo,
        yes,
        ref install_options,
        ref clone_options,
        ref apply_options,
        env,
        ref ssh_args,
    } = cli.command
    {
        // A flag wins over the environment, and the environment over nothing.
        let pick = |flag: &Option<String>, var: &str| {
            flag.clone()
                .or_else(|| std::env::var(var).ok())
                .filter(|v| !v.trim().is_empty())
        };
        let opts = provision::StageOptions {
            install: pick(install_options, "BEDOUIN_INSTALL_OPTIONS"),
            clone: pick(clone_options, "BEDOUIN_CLONE_OPTIONS"),
            apply: pick(apply_options, "BEDOUIN_APPLY_OPTIONS"),
            env,
        };
        return provision::ssh(
            &host,
            cli.config.as_deref(),
            &cwd,
            target,
            repo.clone(),
            yes,
            opts,
            ssh_args,
        );
    }
    if let Command::Cloudinit {
        ref repo,
        ref out,
        plain,
    } = cli.command
    {
        let out = out.clone().unwrap_or_else(|| {
            PathBuf::from(if plain {
                "user-data.yaml"
            } else {
                "user-data.age"
            })
        });
        return provision::cloudinit(
            &host,
            cli.config.as_deref(),
            &cwd,
            repo.clone(),
            &out,
            plain,
        );
    }

    if let Command::Selfy { ref action } = cli.command {
        return match *action {
            SelfAction::Upgrade { check, yes } => selfcmd::upgrade(&host, check, yes),
            SelfAction::Version => selfcmd::version(&host),
        };
    }

    // `tui` plans for itself, and re-plans after each apply.
    #[cfg(feature = "tui")]
    if matches!(cli.command, Command::Tui) {
        return tui::run(&host, cli.config.as_deref(), &cwd, cli.verbose);
    }

    // `apply -f` takes facts AND config from the artifact, so like `env` it
    // must not need the live config to resolve first. Planning here defeated
    // the frozen environment in precisely the case it exists for: applying a
    // reviewed plan in a session where the variable is not exported, which
    // died on `undefined value` before the artifact was ever opened.
    if let Command::Apply {
        plan: Some(file),
        skip,
        ..
    } = &cli.command
    {
        let skip: std::collections::BTreeSet<String> = skip.iter().cloned().collect();
        println!("Applying the plan in {}.\n", file.display());
        let report = match run::apply_artifact(&host, file, &skip, &mut print_line) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("bedouin: {e}");
                return ExitCode::FAILURE;
            }
        };
        print!("{}", report.render());
        return if report.ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    // Captured before the match moves out of `cli.command`.
    let cli_config = cli.config.clone();
    let verbose = cli.verbose;

    let outcome = match run::plan(&host, cli.config.as_deref(), &cwd) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("bedouin: {e}");
            return ExitCode::FAILURE;
        }
    };

    match cli.command {
        Command::Sync { yes, auto, skip } => {
            use bedouin_core::gitsync;
            let root = &outcome.loaded.root;
            if !gitsync::is_repo(&host, root) {
                eprintln!("bedouin: {} is not a git repository", root.display());
                return ExitCode::FAILURE;
            }
            if let Some(v) = auto {
                let on = match v.as_str() {
                    "on" | "true" => true,
                    "off" | "false" => false,
                    other => {
                        eprintln!("bedouin: --auto takes on or off, not `{other}`");
                        return ExitCode::FAILURE;
                    }
                };
                return match gitsync::set_enabled(&host, root, on) {
                    Ok(()) => {
                        println!(
                            "git sync {} for {}",
                            if on { "on" } else { "off" },
                            root.display()
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("bedouin: {e}");
                        ExitCode::FAILURE
                    }
                };
            }
            // Local edits are committed rather than refused: with git sync off
            // this is where a batch of them lands, and with it on it catches
            // edits made by hand.
            match gitsync::commit_all(&host, root, "bedouin sync: local changes") {
                Ok(true) => println!("committed local changes"),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("bedouin: could not commit local changes: {e}");
                    return ExitCode::FAILURE;
                }
            }
            // Rebase rather than --ff-only: with local commits a fast-forward
            // is impossible, and replaying them on top is what anyone wants
            // from a config repo. A conflict undoes the pull and stops here.
            if let Err(e) = gitsync::pull(&host, root) {
                eprintln!("bedouin: git pull failed: {e}");
                return ExitCode::FAILURE;
            }
            match gitsync::push(&host, root) {
                Ok(true) => println!("pushed"),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("bedouin: git push failed: {e}");
                    return ExitCode::FAILURE;
                }
            }
            // Declared repos are pulled here rather than on every apply: a
            // repo that is present is done, and this is the command whose job
            // is "go and get what changed".
            //
            // A repo that fails does not stop the others, but it is remembered:
            // the exit code is the only part of this a script reads, and
            // `bedouin ssh` ends on `bedouin sync -y`. Reporting success for a
            // provision whose config repo never landed is the worst of the
            // available answers.
            let mut repo_failed = false;
            for repo in &outcome.config.repos {
                let dest = bedouin_core::loader::normalize(
                    &repo.dest,
                    &outcome.facts.home,
                    &outcome.facts.home,
                );
                // A subdir snapshot has no .git at dest on purpose: the clone
                // is in the store. Fetch there, then re-export -- clearing
                // dest only after the fetch succeeded, so a dead network
                // leaves a stale snapshot rather than an empty one.
                if let Some(sub) = &repo.subdir {
                    // Only a snapshot bedouin itself exported gets refreshed
                    // here. Anything else at dest -- a hand-managed dir the
                    // plan adopted, a plain clone that predates `subdir:` --
                    // goes through `bedouin apply`, where the ownership and
                    // dirty guards live. sync consulting no state was how a
                    // hand-managed ~/.config/nvim could be deleted by a
                    // command whose job is "go and get what changed".
                    let id = format!("repo/{}", dest.display());
                    let ours = outcome.state.items.get(&id).is_some_and(|st| {
                        st.owner == bedouin_core::state::Owner::Bedouin
                            && st.version
                                == bedouin_core::plan::repo_spec(&repo.r#ref, &repo.subdir)
                    });
                    if !ours {
                        eprintln!(
                            "bedouin: {}: not applied as this snapshot yet -- run `bedouin apply` first",
                            dest.display()
                        );
                        continue;
                    }
                    let store = bedouin_core::gitcmd::store_dir(&outcome.facts.home, &repo.url);
                    let (prep, export) = bedouin_core::gitcmd::subdir_export(
                        &host,
                        std::env::vars().collect(),
                        &repo.url,
                        &store,
                        &dest,
                        repo.r#ref.as_deref(),
                        sub,
                    );
                    let all = prep
                        .iter()
                        .try_for_each(|c| run_quiet(&host, c))
                        .and_then(|()| {
                            let _ = std::fs::remove_dir_all(&dest);
                            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                            run_quiet(&host, &export)
                        });
                    match all {
                        Ok(()) => println!("{}: exported", dest.display()),
                        // Not fatal: one repo should not stop the rest.
                        Err(e) => {
                            eprintln!("bedouin: {}: {e}", dest.display());
                            repo_failed = true;
                        }
                    }
                    continue;
                }
                if !dest.join(".git").exists() {
                    continue;
                }
                if repo.push {
                    match gitsync::push_owned(&host, &dest, "bedouin sync: local changes") {
                        Ok(what) => println!("{}: {what}", dest.display()),
                        Err(e) => {
                            eprintln!("bedouin: {}: {e}", dest.display());
                            repo_failed = true;
                        }
                    }
                    continue;
                }
                match git(&dest, &["pull", "--ff-only"]) {
                    Ok(out) => {
                        println!("{}: {}", dest.display(), out.lines().next().unwrap_or("ok"))
                    }
                    Err(e) => {
                        // Not fatal: one repo that diverged should not stop
                        // the rest, and it is the user's call what to do --
                        // but the machine is not in the declared state, so it
                        // is not a success either.
                        eprintln!("bedouin: {}: {e}", dest.display());
                        repo_failed = true;
                    }
                }
            }

            // Re-plan against what was just pulled. The plan IS the diff.
            let after = match run::plan(&host, cli.config.as_deref(), &cwd) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("bedouin: {e}");
                    return ExitCode::FAILURE;
                }
            };
            // One line naming the count, because the per-repo errors are far
            // up the scrollback by now.
            let repos_code = || {
                if repo_failed {
                    eprintln!("bedouin: some declared repos did not sync -- see above");
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                }
            };
            if !after.plan.has_changes() {
                let skip: std::collections::BTreeSet<String> = skip.into_iter().collect();
                let code = converged(&host, after, &skip, "Up to date; nothing to apply.");
                return if code == ExitCode::SUCCESS {
                    repos_code()
                } else {
                    code
                };
            }
            print!("{}", after.plan.render(cli.verbose));
            if !yes && !confirm() {
                println!("Pulled, nothing applied.");
                return repos_code();
            }
            let skip: std::collections::BTreeSet<String> = skip.into_iter().collect();
            let applied = run_apply(&host, after, cli.verbose, &skip);
            if repo_failed {
                repos_code()
            } else {
                applied
            }
        }

        Command::Add {
            spec,
            alias,
            completions,
            path: path_entries,
            no_apply,
            yes,
        } => {
            let Some((manager, rest)) = spec.split_once(':') else {
                eprintln!(
                    "bedouin: `{spec}` is not `manager:package`.\n  For example: `bedouin add apt:ripgrep` or `bedouin add cargo:zellij@0.40.1`"
                );
                return ExitCode::FAILURE;
            };
            let (name, version) = match rest.split_once('@') {
                Some((n, v)) => (n, Some(v)),
                None => (rest, None),
            };
            if bedouin_core::facts::Manager::parse(manager).is_none() {
                let known: Vec<&str> = bedouin_core::facts::Manager::ALL
                    .iter()
                    .map(|m| m.as_str())
                    .collect();
                eprintln!(
                    "bedouin: unknown manager `{manager}`\n  known: {}",
                    known.join(", ")
                );
                return ExitCode::FAILURE;
            }

            let entry = &outcome.loaded.entry;
            let text = match std::fs::read_to_string(entry) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("bedouin: {}: {e}", entry.display());
                    return ExitCode::FAILURE;
                }
            };
            let mut edited = match bedouin_core::edit::add_package(&text, name, manager, version) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("bedouin: {e}");
                    return ExitCode::FAILURE;
                }
            };
            // The extras, applied to the same text before any of it is
            // written -- so a bad `--alias` leaves nothing half-added.
            for a in &alias {
                let Some((k, v)) = a.split_once('=') else {
                    eprintln!("bedouin: `--alias {a}` is not `name=value`");
                    return ExitCode::FAILURE;
                };
                match bedouin_core::edit::set_alias(&edited, Some(name), k, v) {
                    Ok(t) => edited = t,
                    Err(e) => {
                        eprintln!("bedouin: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            if let Some(cmd) = &completions {
                match set_completions(&edited, name, &shell_words(cmd)) {
                    Ok(t) => edited = t,
                    Err(e) => {
                        eprintln!("bedouin: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            if !path_entries.is_empty() {
                let list = path_entries
                    .iter()
                    .map(|p| format!("\"{p}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                match bedouin_core::edit::set_field(
                    &edited,
                    bedouin_core::edit::Section::Packages,
                    name,
                    "path",
                    &format!("[{list}]"),
                ) {
                    Ok(t) => edited = t,
                    Err(e) => {
                        eprintln!("bedouin: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            let after =
                match run::write_verified(&host, entry, &edited, cli.config.as_deref(), &cwd) {
                    Ok(o) => o,
                    Err(e) => {
                        eprintln!("bedouin: {e}");
                        return ExitCode::FAILURE;
                    }
                };
            println!("Added `{name}` from `{manager}` to {}.", entry.display());
            autosync(&host, entry, &format!("Add {manager}:{name}"));
            if no_apply {
                return ExitCode::SUCCESS;
            }
            if !after.plan.has_changes() {
                return converged(
                    &host,
                    after,
                    &Default::default(),
                    "Already on this machine; nothing to do.",
                );
            }
            print!("{}", after.plan.render(cli.verbose));
            if !yes && !confirm() {
                println!("Config edited, nothing applied.");
                return ExitCode::SUCCESS;
            }
            run_apply(&host, after, cli.verbose, &Default::default())
        }

        // `init` has no config yet; `env` and `facts` answer questions that
        // must survive a config which does not resolve. All three return
        // before the pipeline above.
        Command::Ui { .. } => unreachable!("handed over above"),
        Command::Selfy { .. } => unreachable!("handled before the config is resolved"),
        Command::Ssh { .. } | Command::Cloudinit { .. } => {
            unreachable!("handled before the config is resolved")
        }
        Command::Init | Command::Env { .. } | Command::Facts => {
            unreachable!("handled before the config is resolved")
        }
        #[cfg(feature = "tui")]
        Command::Tui => unreachable!("handled above"),
        Command::CompletionScript { .. } => unreachable!("handled above"),

        Command::Reconcile { watch, interval } => {
            let mut first = Some(outcome);
            loop {
                let o = match first.take() {
                    Some(o) => o,
                    None => match run::plan(&host, cli.config.as_deref(), &cwd) {
                        Ok(o) => o,
                        Err(e) => {
                            // Under --watch a bad config is temporary: someone
                            // is editing it. Say so and keep waiting rather
                            // than dying and needing a restart.
                            eprintln!("bedouin: {e}");
                            if !watch {
                                return ExitCode::FAILURE;
                            }
                            std::thread::sleep(std::time::Duration::from_secs(interval));
                            continue;
                        }
                    },
                };
                if o.plan.has_changes() {
                    println!("{} change(s) pending; applying.", o.plan.changes().count());
                    let code = run_apply(&host, o, cli.verbose, &Default::default());
                    if !watch {
                        return code;
                    }
                } else if !watch {
                    println!("Nothing to reconcile.");
                    return ExitCode::SUCCESS;
                }
                // ponytail: polling, not inotify. inotify is a dependency and
                // another platform split; a reconcile loop is not latency
                // sensitive. Revisit if seconds ever matter.
                std::thread::sleep(std::time::Duration::from_secs(interval));
            }
        }

        Command::Daemon { action } => {
            let exe = std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "bedouin".into());
            let config = outcome.loaded.entry.display().to_string();
            match action {
                DaemonAction::Install { interval } => {
                    let mut units = vec![bedouin_core::daemon::unit_for(
                        &outcome.facts,
                        &exe,
                        &config,
                        interval,
                    )];
                    units.extend(bedouin_core::daemon::service_for(
                        &outcome.facts,
                        &exe,
                        &config,
                    ));
                    for u in &units {
                        if let Some(d) = u.path.parent() {
                            let _ = std::fs::create_dir_all(d);
                        }
                        if let Err(e) = std::fs::write(&u.path, &u.contents) {
                            eprintln!("bedouin: {}: {e}", u.path.display());
                            return ExitCode::FAILURE;
                        }
                        println!("Wrote {}", u.path.display());
                    }
                    let enable: Vec<&String> = units.iter().flat_map(|u| u.enable.iter()).collect();
                    if !enable.is_empty() {
                        // Printed, not run: enabling a background service that
                        // mutates the machine is the user's decision.
                        println!("\nTo start it:");
                        for c in enable {
                            println!("  {c}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                DaemonAction::Uninstall => {
                    let mut units = vec![bedouin_core::daemon::unit_for(
                        &outcome.facts,
                        &exe,
                        &config,
                        900,
                    )];
                    units.extend(bedouin_core::daemon::service_for(
                        &outcome.facts,
                        &exe,
                        &config,
                    ));
                    for u in &units {
                        match std::fs::remove_file(&u.path) {
                            Ok(()) => println!("Removed {}", u.path.display()),
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => eprintln!("bedouin: {}: {e}", u.path.display()),
                        }
                    }
                    println!("Disable it with your service manager if it is still loaded.");
                    ExitCode::SUCCESS
                }
            }
        }

        Command::Absorb { yes } => {
            let report = match bedouin_core::doctor::check(
                &outcome.state,
                &outcome.config,
                &outcome.facts,
                &host,
            ) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("bedouin: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let edited: Vec<&bedouin_core::doctor::Drift> = report
                .drift
                .iter()
                .filter(|d| matches!(d, bedouin_core::doctor::Drift::Edited { .. }))
                .collect();
            if edited.is_empty() {
                println!("Nothing to absorb: no managed content has been edited by hand.");
                return ExitCode::SUCCESS;
            }

            let entry = outcome.loaded.entry.clone();
            let mut text = match std::fs::read_to_string(&entry) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("bedouin: {}: {e}", entry.display());
                    return ExitCode::FAILURE;
                }
            };
            let mut absorbed = 0usize;

            for d in edited {
                let bedouin_core::doctor::Drift::Edited { id, file } = d else {
                    continue;
                };
                // `rc/{package}/{basename}` -- the block is between markers
                // bedouin owns, so its current text IS the new content.
                let Some(rest) = id.strip_prefix("rc/") else {
                    println!("  ? {id}\n      not absorbable yet; edit the config by hand");
                    continue;
                };
                let Some((package, basename)) = rest.split_once('/') else {
                    continue;
                };
                if package == "bedouin" {
                    println!(
                        "  ? {id}\n      bedouin owns this block itself; nothing to absorb into"
                    );
                    continue;
                }
                let current = match std::fs::read_to_string(file) {
                    Ok(t) => t,
                    Err(e) => {
                        eprintln!("  ! {file}: {e}");
                        continue;
                    }
                };
                let Ok(Some(block)) = bedouin_core::writers::extract_block(&current, package)
                else {
                    println!("  ? {id}\n      could not read the block back; edit by hand");
                    continue;
                };

                println!("\n{id}\n  from {file}:");
                for l in block.lines() {
                    println!("    | {l}");
                }
                if !yes && !confirm_absorb() {
                    println!("  skipped");
                    continue;
                }
                match bedouin_core::edit::set_rc_content(&text, package, basename, &block) {
                    Ok(t) => {
                        text = t;
                        absorbed += 1;
                    }
                    Err(e) => eprintln!("  ! {e}"),
                }
            }

            if absorbed == 0 {
                println!("\nNothing absorbed.");
                return ExitCode::SUCCESS;
            }
            if let Err(e) = run::write_verified(&host, &entry, &text, cli.config.as_deref(), &cwd) {
                eprintln!("bedouin: {e}");
                return ExitCode::FAILURE;
            }
            println!("\nAbsorbed {absorbed} edit(s) into {}.", entry.display());
            autosync(&host, &entry, &format!("Absorb {absorbed} hand edit(s)"));
            // The config now matches the disk, but state still records the old
            // hash, so doctor keeps reporting drift until apply re-records it.
            // Applying writes the same bytes back -- it is the bookkeeping that
            // moves, not the machine.
            println!("Run `bedouin apply` to record it, then commit the config.");
            ExitCode::SUCCESS
        }

        Command::Alias {
            spec,
            package,
            no_apply,
            yes,
        } => {
            let Some((name, value)) = spec.split_once('=') else {
                eprintln!("bedouin: `{spec}` is not `name=value`.");
                eprintln!("  For example: `bedouin alias gs='git status'`");
                return ExitCode::FAILURE;
            };
            edit_then_apply(
                &host,
                &outcome,
                cli_config.as_deref(),
                verbose,
                &cwd,
                no_apply,
                yes,
                |text| bedouin_core::edit::set_alias(text, package.as_deref(), name, value),
                &match &package {
                    Some(p) => format!("Set alias `{name}` on package `{p}`."),
                    None => format!("Set global alias `{name}`."),
                },
            )
        }

        Command::Completions {
            adopt: true,
            no_apply,
            yes,
            ..
        } => {
            let lock = bedouin_core::complete::load(&host, &outcome.facts.home);
            let shell = outcome.config.shell.to_string();
            let mut found: Vec<(String, Vec<String>)> = Vec::new();
            for p in &outcome.config.packages {
                if p.completions.is_some() || p.completions_off {
                    continue;
                }
                let Some(e) = lock.get(&p.name).filter(|e| e.shell == shell) else {
                    continue;
                };
                let Some(argv) = &e.generate else { continue };
                // Written as `{{ shell.name }}` only when the form was seen to
                // follow the shell. Otherwise the config would carry a
                // generator that prints this shell's script on every machine.
                if !e.portable {
                    println!(
                        "  {}: `{}` works here, but the tool did not answer it for \
                         another shell, so it is not written for every machine. Add it \
                         by hand if it is right: bedouin completions {} -- …",
                        p.name,
                        argv.join(" "),
                        p.name
                    );
                    continue;
                }
                found.push((
                    p.name.clone(),
                    bedouin_core::complete::template(argv, &shell),
                ));
            }
            if found.is_empty() {
                println!(
                    "Nothing to adopt: apply has not found a generator the config does not \
                     already name."
                );
                return ExitCode::SUCCESS;
            }
            let entry = outcome.loaded.entry.clone();
            let text = std::fs::read_to_string(&entry).unwrap_or_default();
            // Packages declared in an include live in another file, and an
            // edit here cannot reach them. Said, rather than failing the rest.
            let (here, elsewhere): (Vec<_>, Vec<_>) = found.into_iter().partition(|(n, _)| {
                bedouin_core::edit::has_entry(&text, bedouin_core::edit::Section::Packages, n)
            });
            for (n, argv) in &elsewhere {
                println!(
                    "  {n} is declared in an included file; add it there:\n    completions: {{ generate: [{}] }}",
                    argv.iter()
                        .map(|a| format!("\"{a}\""))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            if here.is_empty() {
                return ExitCode::SUCCESS;
            }
            let names = here
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            edit_then_apply(
                &host,
                &outcome,
                cli_config.as_deref(),
                verbose,
                &cwd,
                no_apply,
                yes,
                |text| {
                    here.iter().try_fold(text.to_string(), |t, (n, argv)| {
                        set_completions(&t, n, argv)
                    })
                },
                &format!("Wrote completions for {names} into the config."),
            )
        }

        Command::Completions {
            package,
            generate,
            no_apply,
            yes,
            ..
        } => {
            let package = package.unwrap_or_default();
            edit_then_apply(
                &host,
                &outcome,
                cli_config.as_deref(),
                verbose,
                &cwd,
                no_apply,
                yes,
                |text| set_completions(text, &package, &generate),
                &format!("Set completions for `{package}`: `{}`.", generate.join(" ")),
            )
        }

        Command::Install {
            spec,
            bin,
            generate,
            ..
        } if generate => install::generate(&host, &outcome.facts, &spec, bin.as_deref()),

        Command::Install {
            spec,
            asset,
            bin,
            yes,
            generate: _,
        } => install::run(
            &host,
            &outcome.facts,
            &spec,
            asset.as_deref(),
            bin.as_deref(),
            yes,
        ),

        Command::Pickup { add, no_apply, yes } => {
            use bedouin_core::pickup;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            let got = pickup::gather(
                &host,
                &pickup::Inputs {
                    config: &outcome.config,
                    state: &outcome.state,
                    managers: &outcome.facts.managers,
                    home: &outcome.facts.home,
                    env: bedouin_core::apply::step_env(&outcome.state, &outcome.facts),
                    now,
                },
            );
            if cli.verbose && !got.silent.is_empty() {
                let list: Vec<String> = got.silent.iter().map(|m| m.to_string()).collect();
                println!(
                    "Not asked (they cannot say what was installed by hand): {}\n",
                    list.join(", ")
                );
            }
            if got.candidates.is_empty() {
                println!("Nothing here that the config does not already declare.");
                return ExitCode::SUCCESS;
            }
            // Installed by hand and never run here is most of an apt list
            // (cloud-init, grub, lvm2): fold it unless asked, or unless it
            // is all there is.
            let mut got = got;
            let all_rows = got.candidates.len();
            if !cli.verbose && got.candidates.iter().any(|c| c.score > 3) {
                got.candidates.retain(|c| c.score > 3);
            }
            let folded = all_rows - got.candidates.len();
            println!("{:>3}  {:>5}  {:<30}  why", "#", "score", "add");
            for (i, c) in got.candidates.iter().enumerate() {
                let what = c.spec().unwrap_or_else(|| c.name.clone());
                println!(
                    "{:>3}  {:>5}  {:<30}  {}",
                    i + 1,
                    c.score,
                    what,
                    c.reasons(now)
                );
            }
            if folded > 0 {
                println!("  … and {folded} more installed by hand but never run here: `bedouin -v pickup` lists them");
            }
            let answer = match add {
                Some(a) => a,
                None if std::io::IsTerminal::is_terminal(&std::io::stdin()) => {
                    use std::io::Write;
                    print!("\nAdd which? Rows like 1-3,5, `all`, or enter for none: ");
                    let _ = std::io::stdout().flush();
                    let mut a = String::new();
                    let _ = std::io::stdin().read_line(&mut a);
                    a
                }
                None => {
                    println!("\n`bedouin pickup --add 1-3,5` adds rows. Adding records what is there; it does not reinstall.");
                    return ExitCode::SUCCESS;
                }
            };
            let rows = match pickup_rows(answer.trim(), got.candidates.len()) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("bedouin: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let all = answer.trim().eq_ignore_ascii_case("all");
            let mut specs: Vec<(String, String)> = Vec::new();
            for r in rows {
                let c = &got.candidates[r];
                match (c.manager, c.spec()) {
                    (Some(m), Some(_)) => specs.push((c.name.clone(), m.to_string())),
                    // Named outright, so say why nothing happened to it.
                    _ if !all => eprintln!("  skipped {}: {}", c.name, c.reasons(now)),
                    _ => {}
                }
            }
            if specs.is_empty() {
                println!("Nothing added.");
                return ExitCode::SUCCESS;
            }
            let names: Vec<&str> = specs.iter().map(|(n, _)| n.as_str()).collect();
            let done = format!("Added {}.", names.join(", "));
            edit_then_apply(
                &host,
                &outcome,
                cli.config.as_deref(),
                cli.verbose,
                &cwd,
                no_apply,
                yes,
                |text| {
                    specs.iter().try_fold(text.to_string(), |t, (n, m)| {
                        bedouin_core::edit::add_package(&t, n, m, None)
                    })
                },
                &done,
            )
        }

        Command::Doctor => {
            use bedouin_core::gitsync;
            let report = match bedouin_core::doctor::check(
                &outcome.state,
                &outcome.config,
                &outcome.facts,
                &host,
            ) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("bedouin: {e}");
                    return ExitCode::FAILURE;
                }
            };
            print!("{}", report.render(cli.verbose));
            // Git: how GitHub is reached, and each repository bedouin keeps.
            // Read-only and offline apart from the one ssh question.
            let env: std::collections::BTreeMap<String, String> = std::env::vars().collect();
            let mut repos = vec![(outcome.loaded.root.clone(), true)];
            for r in outcome.config.repos.iter().filter(|r| r.subdir.is_none()) {
                let dest = bedouin_core::loader::normalize(
                    &r.dest,
                    &outcome.facts.home,
                    &outcome.facts.home,
                );
                if dest.join(".git").exists() {
                    repos.push((dest, r.push));
                }
            }
            let rows: Vec<_> = repos
                .iter()
                .filter(|(p, _)| gitsync::is_repo(&host, p))
                .map(|(p, push)| gitsync::RepoHealth::read(&host, p, *push))
                .collect();
            let github = gitsync::github_line(&host, &env);
            let noisy: Vec<_> = rows.iter().filter(|r| r.summary() != "clean").collect();
            if github.is_some() || !noisy.is_empty() || cli.verbose {
                println!("\ngit");
                if let Some(g) = github {
                    println!("  ! {g}");
                }
                for r in if cli.verbose {
                    rows.iter().collect()
                } else {
                    noisy
                } {
                    println!("  {}  {}", tilde(&r.path, &outcome.facts.home), r.summary());
                }
            }
            // 0 clean, 2 drift -- mirroring `plan`, so a CI check reads the same.
            ExitCode::from(report.exit_code() as u8)
        }

        Command::Remove {
            name,
            language,
            no_apply,
            yes,
        } => {
            use bedouin_core::edit::{remove_entry, Section};
            let section = if language {
                Section::Languages
            } else {
                Section::Packages
            };
            let entry = &outcome.loaded.entry;

            // A package that was already on the machine is adopted, never
            // owned -- dropping it from the config must not read as a promise
            // to uninstall it.
            let id = format!("{}/{name}", if language { "language" } else { "package" });
            if outcome
                .state
                .items
                .get(&id)
                .is_some_and(|i| i.owner == bedouin_core::state::Owner::Preexisting)
            {
                eprintln!(
                    "bedouin: `{name}` was already on this machine when bedouin first ran,
                       so bedouin does not own it and will not uninstall it.
                       Removing it from the config is safe; use your package manager to                      uninstall it."
                );
            }

            let text = match std::fs::read_to_string(entry) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("bedouin: {}: {e}", entry.display());
                    return ExitCode::FAILURE;
                }
            };
            let edited = match remove_entry(&text, section, &name) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("bedouin: {e}");
                    return ExitCode::FAILURE;
                }
            };
            // Re-plan against the edited config: the removal is a plan outcome
            // like any other, not a special path. Verified before it sticks.
            let after =
                match run::write_verified(&host, entry, &edited, cli.config.as_deref(), &cwd) {
                    Ok(o) => o,
                    Err(e) => {
                        eprintln!("bedouin: {e}");
                        return ExitCode::FAILURE;
                    }
                };
            println!(
                "Removed {} `{name}` from {}.",
                section.label(),
                entry.display()
            );
            autosync(&host, entry, &format!("Remove {} {name}", section.label()));
            if no_apply {
                println!("Config edited only. Run `bedouin apply` when ready.");
                return ExitCode::SUCCESS;
            }
            if !after.plan.has_changes() {
                println!("Nothing to undo on this machine.");
                return ExitCode::SUCCESS;
            }
            print!("{}", after.plan.render(cli.verbose));
            if !yes && !confirm() {
                println!("Config edited, nothing applied.");
                return ExitCode::SUCCESS;
            }
            run_apply(&host, after, cli.verbose, &Default::default())
        }

        // The `plan: Some(..)` case returned above, before the live plan.
        Command::Apply {
            dry_run, yes, skip, ..
        } => {
            let skip: std::collections::BTreeSet<String> = skip.into_iter().collect();
            if dry_run {
                print!("{}", outcome.plan.render(cli.verbose));
                return ExitCode::from(outcome.plan.exit_code() as u8);
            }
            if !outcome.plan.has_changes() {
                return converged(
                    &host,
                    outcome,
                    &skip,
                    "No changes. The machine already matches the config.",
                );
            }
            print!("{}", outcome.plan.render(cli.verbose));
            if !yes && !confirm() {
                println!("Nothing applied.");
                return ExitCode::SUCCESS;
            }
            run_apply(&host, outcome, cli.verbose, &skip)
        }
        Command::Plan { out } => {
            print!("{}", outcome.plan.render(cli.verbose));
            if let Some(to) = out {
                let a = bedouin_core::artifact::build(
                    &outcome.plan,
                    &outcome.config,
                    &outcome.facts,
                    &outcome.loaded.raw,
                    &outcome.state,
                    &outcome.loaded.root,
                    &host,
                );
                if let Err(e) = bedouin_core::artifact::write(&a, &host, &to) {
                    eprintln!("bedouin: {e}");
                    return ExitCode::FAILURE;
                }
                println!("\nPlan written to {} (mode 0600).", to.display());
            }
            // 0 nothing pending, 2 changes pending -- so a CI drift check can
            // just look at the exit status.
            ExitCode::from(outcome.plan.exit_code() as u8)
        }
    }
}

fn tilde(p: &std::path::Path, home: &std::path::Path) -> String {
    match p.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => p.display().to_string(),
    }
}

/// `1-3,5` or `all` into zero-based rows; empty is none.
fn pickup_rows(s: &str, n: usize) -> Result<Vec<usize>, String> {
    if s.eq_ignore_ascii_case("all") {
        return Ok((0..n).collect());
    }
    let mut out = Vec::new();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (a, b): (usize, usize) = match (a.trim().parse(), b.trim().parse()) {
            (Ok(a), Ok(b)) if a >= 1 && a <= b && b <= n => (a, b),
            _ => return Err(format!("`{part}` is not a row between 1 and {n}")),
        };
        out.extend(a - 1..b);
    }
    out.sort();
    out.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::shell_words;

    #[test]
    fn a_template_survives_being_split_into_argv() {
        // A naive whitespace split turns `{{ shell.name }}` into three
        // arguments, and the template stops being one.
        assert_eq!(
            shell_words("zellij setup --dump-completion {{ shell.name }}"),
            ["zellij", "setup", "--dump-completion", "{{ shell.name }}"]
        );
        assert_eq!(
            shell_words("kubectl completion {{ shell.name }}"),
            ["kubectl", "completion", "{{ shell.name }}"]
        );
    }

    #[test]
    fn quotes_group_and_plain_words_do_not() {
        assert_eq!(
            shell_words("gh completion -s zsh"),
            ["gh", "completion", "-s", "zsh"]
        );
        assert_eq!(
            shell_words("tool --flag 'two words'"),
            ["tool", "--flag", "two words"]
        );
        assert_eq!(shell_words("   spaced   out  "), ["spaced", "out"]);
        assert!(shell_words("").is_empty());
    }
}
