//! What is on this machine that the config does not declare, ranked.
//!
//! Four signals, each weak alone. A package manager saying you installed
//! something by hand says you wanted it once. Your shell history saying you
//! ran it last week says you still do. A binary in ~/.local/bin that no
//! manager owns is something a fresh machine would be missing. And a package
//! the config declares only for *other* machines, installed here anyway, is
//! a hint its `only:` is too narrow. The score adds them up so the list reads
//! top-down: what to add first.

use crate::facts::Manager;
use crate::host::{Host, Line};
use crate::schema::Config;
use crate::state::State;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub name: String,
    /// None: on PATH under your home, from no manager bedouin asked.
    pub manager: Option<Manager>,
    pub score: u32,
    /// The manager lists it as asked-for, not pulled in as a dependency.
    pub by_hand: bool,
    pub uses: u32,
    /// Unix seconds of the last use the history recorded, when it records time.
    pub last_used: Option<i64>,
    /// The config has it, behind an `only:` this machine does not match.
    pub elsewhere: bool,
    /// Where it was found, for the ones no manager owns.
    pub path: Option<PathBuf>,
}

impl Candidate {
    /// What `bedouin add` takes, when adding is the fix. An `elsewhere` one
    /// is already in the config: the fix is its `only:`, not a second entry.
    pub fn spec(&self) -> Option<String> {
        match (self.manager, self.elsewhere) {
            (Some(m), false) => Some(format!("{m}:{}", self.name)),
            _ => None,
        }
    }

    pub fn reasons(&self, now: i64) -> String {
        let mut r = Vec::new();
        if self.by_hand {
            r.push("installed by hand".to_string());
        }
        if self.uses > 0 {
            let mut u = format!("used {}×", self.uses);
            if let Some(t) = self.last_used {
                u.push_str(&format!(", {}", ago(now - t)));
            }
            r.push(u);
        }
        if self.elsewhere {
            r.push("declared for other machines: widen its `only:`".into());
        }
        if let Some(p) = &self.path {
            r.push(format!("{} -- no package manager owns it", p.display()));
        }
        r.join(" · ")
    }
}

fn ago(secs: i64) -> String {
    let d = secs.max(0) / 86_400;
    match d {
        0 => "today".into(),
        1..=59 => format!("{d}d ago"),
        _ => format!("{}mo ago", d / 30),
    }
}

pub struct Pickup {
    pub candidates: Vec<Candidate>,
    /// Managers present that cannot say what was installed by hand.
    pub silent: Vec<Manager>,
}

/// Run a command and collect its stdout lines. A manager that cannot answer
/// right now is not a failure: pickup is a question, and a partial answer
/// beats an error.
fn lines(host: &dyn Host, cmd: &crate::host::Cmd) -> Vec<String> {
    let mut v = Vec::new();
    let _ = host.run(cmd, &mut |l| {
        // stdout only: a manager warning on stderr is not a package.
        if let Line::Out(t) = l {
            let t = t.trim();
            if !t.is_empty() {
                v.push(t.to_string());
            }
        }
    });
    v
}

// ------------------------------------------------------------------ history

/// Every command word in a history file, with when it ran if recorded.
/// zsh extended (`: 1700000000:0;cmd`), bash (`#1700000000` lines) and fish
/// (`- cmd: …` / `  when: …`) all parse; anything else counts without a time.
pub fn parse_history(text: &str) -> Vec<(String, Option<i64>)> {
    let mut out = Vec::new();
    let mut stamp: Option<i64> = None;
    let mut fish: Option<String> = None;
    for line in text.lines() {
        if let Some(c) = line.strip_prefix("- cmd: ") {
            if let Some(prev) = fish.replace(c.to_string()) {
                words(&prev, None, &mut out);
            }
            continue;
        }
        if let Some(w) = line.strip_prefix("  when: ") {
            if let Some(c) = fish.take() {
                words(&c, w.trim().parse().ok(), &mut out);
            }
            continue;
        }
        if let Some(ts) = line
            .strip_prefix('#')
            .filter(|t| t.bytes().all(|b| b.is_ascii_digit()) && !t.is_empty())
        {
            stamp = ts.parse().ok();
            continue;
        }
        if let Some(rest) = line.strip_prefix(": ") {
            if let Some((meta, cmd)) = rest.split_once(';') {
                let t = meta.split(':').next().and_then(|s| s.trim().parse().ok());
                words(cmd, t, &mut out);
                continue;
            }
        }
        words(line, stamp.take(), &mut out);
    }
    if let Some(c) = fish {
        words(&c, None, &mut out);
    }
    out
}

/// The commands a line runs: the first word of each pipeline stage, past
/// `sudo`, `env`, `time` and `VAR=value` prefixes.
fn words(line: &str, t: Option<i64>, out: &mut Vec<(String, Option<i64>)>) {
    const SKIP: [&str; 8] = [
        "sudo", "doas", "time", "nohup", "exec", "command", "env", "builtin",
    ];
    for stage in line.split(['|', ';', '&', '(', ')', '`']) {
        let mut toks = stage.split_whitespace();
        let w = toks.find(|w| !SKIP.contains(w) && !w.contains('=') && !w.starts_with('-'));
        let Some(w) = w else { continue };
        // A path names the binary; a bare word is looked up on PATH later.
        let w = w.rsplit('/').next().unwrap_or(w);
        let ok = !w.is_empty()
            && w.len() <= 64
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
        if ok {
            out.push((w.to_string(), t));
        }
    }
}

fn history_files(home: &Path, env: &BTreeMap<String, String>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = env.get("HISTFILE").map(PathBuf::from).into_iter().collect();
    for f in [
        ".zsh_history",
        ".bash_history",
        ".local/share/fish/fish_history",
    ] {
        let p = home.join(f);
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

// --------------------------------------------------------------- ownership

/// Follow symlinks to the file itself, the way the shell would reach it.
fn real(host: &dyn Host, p: &Path) -> PathBuf {
    let mut p = p.to_path_buf();
    for _ in 0..8 {
        match host.read_link(&p) {
            Ok(Some(t)) => {
                p = if t.is_absolute() {
                    t
                } else {
                    p.parent().unwrap_or(Path::new("/")).join(t)
                }
            }
            _ => break,
        }
    }
    // Collapse `..` without touching the disk: brew and npm link with them.
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Which package a binary came from, read off where it lives.
fn owner_by_path(p: &str) -> Option<(Manager, String)> {
    let after = |marker: &str| p.split_once(marker).map(|(_, r)| r);
    if let Some(r) = after("/Cellar/") {
        return r.split('/').next().map(|n| (Manager::Brew, n.to_string()));
    }
    if let Some(r) = after("/pipx/venvs/") {
        return r.split('/').next().map(|n| (Manager::Pipx, n.to_string()));
    }
    if let Some(r) = p.rsplit_once("/node_modules/").map(|(_, r)| r) {
        // Not rsplit-last for a scoped name: `@scope/pkg` is two segments.
        let mut seg = r.split('/');
        let first = seg.next()?;
        let name = if first.starts_with('@') {
            format!("{first}/{}", seg.next()?)
        } else {
            first.to_string()
        };
        return Some((Manager::Npm, name));
    }
    None
}

/// The crate behind each binary `cargo install` put in place.
fn cargo_bins(host: &dyn Host, env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut cmd = crate::host::Cmd::new(["cargo", "install", "--list"]);
    cmd.env = env.clone();
    let mut map = BTreeMap::new();
    let mut krate = String::new();
    for l in lines_raw(host, &cmd) {
        if let Some(bin) = l.strip_prefix("    ") {
            map.insert(bin.trim().to_string(), krate.clone());
        } else if let Some((name, _)) = l.split_once(' ') {
            krate = name.to_string();
        }
    }
    map
}

/// Like `lines`, but keeping indentation.
fn lines_raw(host: &dyn Host, cmd: &crate::host::Cmd) -> Vec<String> {
    let mut v = Vec::new();
    let _ = host.run(cmd, &mut |l| {
        if let Line::Out(t) = l {
            v.push(t);
        }
    });
    v
}

/// System paths to their package, one query for all of them.
fn system_owners(
    host: &dyn Host,
    m: Manager,
    env: &BTreeMap<String, String>,
    paths: &[String],
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if paths.is_empty() {
        return map;
    }
    let mut argv: Vec<String> = match m {
        Manager::Apt => vec!["dpkg".into(), "-S".into()],
        Manager::Pacman => vec!["pacman".into(), "-Qo".into()],
        _ => return map,
    };
    argv.extend(paths.iter().cloned());
    let mut cmd = crate::host::Cmd::new(argv);
    cmd.env = env.clone();
    for l in lines(host, &cmd) {
        // dpkg: `ripgrep: /usr/bin/rg` (`pkg:arch` on multiarch).
        // pacman: `/usr/bin/rg is owned by ripgrep 14.1.0-1`.
        if let Some((path, rest)) = l.split_once(" is owned by ") {
            if let Some(name) = rest.split_whitespace().next() {
                map.insert(path.to_string(), name.to_string());
            }
        } else if let Some((pkgs, path)) = l.split_once(": ") {
            if let Some(first) = pkgs.split(", ").next() {
                map.insert(
                    path.trim().to_string(),
                    first.split(':').next().unwrap_or(first).to_string(),
                );
            }
        }
    }
    map
}

// ---------------------------------------------------------------- the list

pub struct Inputs<'a> {
    pub config: &'a Config,
    pub state: &'a State,
    pub managers: &'a [Manager],
    pub home: &'a Path,
    /// The step environment: the PATH bedouin installs into, not the shell's.
    pub env: BTreeMap<String, String>,
    pub now: i64,
}

/// Directories under home where hand-placed binaries live. Toolchain
/// directories (~/.cargo/bin, mise, pyenv) are not: what is there belongs to
/// a declared language or is answered by its manager.
const LOOSE_BIN_DIRS: [&str; 5] = [".local/bin", "bin", "go/bin", ".bun/bin", ".deno/bin"];

pub fn gather(host: &dyn Host, i: &Inputs) -> Pickup {
    let declared: BTreeSet<&str> = i.config.packages.iter().map(|p| p.name.as_str()).collect();
    let elsewhere: BTreeSet<String> = i
        .config
        .pruned
        .iter()
        .filter_map(|p| p.strip_prefix("package/").map(str::to_string))
        .collect();

    // 1. What each manager says was asked for.
    let mut found: BTreeMap<(Manager, String), Candidate> = BTreeMap::new();
    let mut silent = Vec::new();
    for &m in i.managers {
        let Some(mut cmd) = crate::recipe::list_manual(m) else {
            silent.push(m);
            continue;
        };
        cmd.env = i.env.clone();
        for name in lines(host, &cmd) {
            if declared.contains(name.as_str()) && !elsewhere.contains(&name) {
                continue;
            }
            found.insert(
                (m, name.clone()),
                Candidate {
                    elsewhere: elsewhere.contains(&name),
                    name,
                    manager: Some(m),
                    score: 0,
                    by_hand: true,
                    uses: 0,
                    last_used: None,
                    path: None,
                },
            );
        }
    }

    // 2. What the history says gets run. Aliases count for what they run.
    let mut aliases: BTreeMap<&str, &str> = BTreeMap::new();
    for (k, v) in i
        .config
        .aliases
        .iter()
        .chain(i.config.packages.iter().flat_map(|p| p.aliases.iter()))
    {
        if let Some(w) = v.split_whitespace().next() {
            aliases.insert(k, w);
        }
    }
    let mut used: BTreeMap<String, (u32, Option<i64>)> = BTreeMap::new();
    for f in history_files(i.home, &i.env) {
        let Ok(Some(bytes)) = host.read(&f) else {
            continue;
        };
        for (w, t) in parse_history(&String::from_utf8_lossy(&bytes)) {
            let w = aliases.get(w.as_str()).map_or(w.clone(), |a| a.to_string());
            let e = used.entry(w).or_insert((0, None));
            e.0 += 1;
            e.1 = e.1.max(t);
        }
    }

    // 3. Which package each used command came from.
    let path: Vec<PathBuf> = i
        .env
        .get("PATH")
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    let cargo = if i.managers.contains(&Manager::Cargo) {
        cargo_bins(host, &i.env)
    } else {
        BTreeMap::new()
    };
    let owned: BTreeSet<String> = i
        .state
        .items
        .values()
        .flat_map(|s| s.owned_files.iter().cloned())
        .collect();
    let mut resolved: Vec<(String, PathBuf, PathBuf)> = Vec::new();
    for w in used.keys() {
        if let Some(at) = host.which(w, &path) {
            let r = real(host, &at);
            resolved.push((w.clone(), at, r));
        }
    }
    let system: Vec<String> = resolved
        .iter()
        .filter(|(w, _, r)| {
            !found.keys().any(|(_, n)| n == w) && (r.starts_with("/usr") || r.starts_with("/bin"))
        })
        .map(|(_, _, r)| r.display().to_string())
        .collect();
    let mut sys_owner = BTreeMap::new();
    for m in [Manager::Apt, Manager::Pacman] {
        if i.managers.contains(&m) {
            for (p, n) in system_owners(host, m, &i.env, &system) {
                sys_owner.insert(p, (m, n));
            }
        }
    }
    let mut loose_rows = Vec::new();
    for (w, at, r) in &resolved {
        let (count, last) = used[w];
        let rs = r.display().to_string();
        let owner = found
            .keys()
            .find(|(_, n)| n == w)
            .cloned()
            .or_else(|| owner_by_path(&rs))
            .or_else(|| cargo.get(w).map(|c| (Manager::Cargo, c.clone())))
            .or_else(|| sys_owner.get(&rs).cloned());
        match owner {
            Some(key) => {
                // Only something a manager lists as asked-for becomes a row:
                // a history hit on a dependency or the base system is not a
                // reason to declare it.
                if let Some(c) = found.get_mut(&key) {
                    c.uses += count;
                    c.last_used = c.last_used.max(last);
                }
            }
            None => {
                let loose = LOOSE_BIN_DIRS
                    .iter()
                    .any(|d| at.parent() == Some(&i.home.join(d)));
                let ours = owned.contains(&at.display().to_string()) || owned.contains(&rs);
                let away = elsewhere.contains(w);
                if loose && !ours && (away || !declared.contains(w.as_str())) && w != "bedouin" {
                    loose_rows.push(Candidate {
                        name: w.clone(),
                        manager: None,
                        score: 0,
                        by_hand: false,
                        uses: count,
                        last_used: last,
                        elsewhere: away,
                        // Declared already: where it sits is not the news.
                        path: (!away).then(|| at.clone()),
                    });
                }
            }
        }
    }

    // 4. Score, then rank.
    let mut candidates: Vec<Candidate> = found.into_values().chain(loose_rows).collect();
    for c in &mut candidates {
        c.score = score(c, i.now);
    }
    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(b.uses.cmp(&a.uses))
            .then(a.name.cmp(&b.name))
    });
    Pickup { candidates, silent }
}

/// Out of about ten. Installed by hand is the floor; use and recency are what
/// lift something from "you installed it once" to "you would miss it".
pub fn score(c: &Candidate, now: i64) -> u32 {
    let mut s = if c.by_hand { 3 } else { 1 };
    s += [1, 5, 20, 100].iter().filter(|&&n| c.uses >= n).count() as u32;
    if let Some(t) = c.last_used {
        let days = (now - t) / 86_400;
        s += if days <= 30 {
            2
        } else if days <= 180 {
            1
        } else {
            0
        };
    }
    if c.elsewhere {
        s += 2;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_formats_all_parse_to_command_words() {
        let zsh = ": 1700000000:0;sudo rg foo | jq .x && FOO=1 env lazygit\n: 1700000100:0;/usr/bin/fd -e rs\n";
        assert_eq!(
            parse_history(zsh),
            vec![
                ("rg".into(), Some(1700000000)),
                ("jq".into(), Some(1700000000)),
                ("lazygit".into(), Some(1700000000)),
                ("fd".into(), Some(1700000100)),
            ]
        );
        let bash = "#1700000000\nhtop\nls -la\n";
        assert_eq!(
            parse_history(bash),
            vec![("htop".into(), Some(1700000000)), ("ls".into(), None)]
        );
        let fish = "- cmd: btop\n  when: 1700000000\n- cmd: gh pr list\n";
        assert_eq!(
            parse_history(fish),
            vec![("btop".into(), Some(1700000000)), ("gh".into(), None)]
        );
    }

    #[test]
    fn ownership_is_read_off_the_path() {
        assert_eq!(
            owner_by_path("/home/linuxbrew/.linuxbrew/Cellar/ripgrep/14.1/bin/rg"),
            Some((Manager::Brew, "ripgrep".into()))
        );
        assert_eq!(
            owner_by_path("/home/u/.local/share/mise/installs/node/22/lib/node_modules/@biomejs/biome/bin/biome"),
            Some((Manager::Npm, "@biomejs/biome".into()))
        );
        assert_eq!(
            owner_by_path("/home/u/.local/share/pipx/venvs/black/bin/black"),
            Some((Manager::Pipx, "black".into()))
        );
        assert_eq!(owner_by_path("/usr/bin/rg"), None);
    }

    #[test]
    fn the_list_ranks_what_you_use_over_what_you_installed_once() {
        use crate::facts::{Arch, Distro, Facts, Os};
        use crate::host::{FakeHost, FakeRun};
        let raw: crate::schema::RawConfig = serde_yaml_ng::from_str(
            "version: 0\nshell: bash\npackages:\n  - {name: git, from: apt}\n",
        )
        .unwrap();
        let facts = Facts::fixture(Os::Linux, Distro::Ubuntu, Arch::X86_64);
        let vocab = crate::target::Vocabulary::new(vec![]).unwrap();
        let cfg = crate::schema::resolve(&raw, &vocab, &facts).unwrap();
        let state = State::default();
        let now = 1_800_000_000;
        let hist = format!(
            ": {}:0;jq . x.json\n: {}:0;jq -r .a\n: {}:0;mytool run\n: {}:0;git status\n",
            now - 99,
            now - 50,
            now - 10,
            now - 5
        );
        let apt = crate::recipe::list_manual(Manager::Apt).unwrap().display();
        let host = FakeHost::new()
            .with_command(&apt, FakeRun::ok("htop\njq\ngit"))
            .with_file("/home/u/.zsh_history", &hist)
            .with_binary("/usr/bin/jq")
            .with_binary("/home/u/.local/bin/mytool");
        let env = BTreeMap::from([(
            "PATH".to_string(),
            "/home/u/.local/bin:/usr/bin".to_string(),
        )]);
        let got = gather(
            &host,
            &Inputs {
                config: &cfg,
                state: &state,
                managers: &[Manager::Apt],
                home: Path::new("/home/u"),
                env,
                now,
            },
        );
        let names: Vec<_> = got
            .candidates
            .iter()
            .map(|c| (c.name.as_str(), c.spec()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("jq", Some("apt:jq".to_string())),
                ("mytool", None),
                ("htop", Some("apt:htop".to_string())),
            ],
            "jq: installed and used; mytool: used today, no manager; htop: installed, \
             never run; git: declared, so not listed"
        );
        assert_eq!(got.candidates[0].uses, 2);
    }

    #[test]
    fn used_and_recent_outranks_installed_and_forgotten() {
        let now = 1_800_000_000;
        let c = |uses, last: Option<i64>| Candidate {
            name: "x".into(),
            manager: Some(Manager::Apt),
            score: 0,
            by_hand: true,
            uses,
            last_used: last,
            elsewhere: false,
            path: None,
        };
        let forgotten = score(&c(0, None), now);
        let daily = score(&c(150, Some(now - 86_400)), now);
        let once_long_ago = score(&c(1, Some(now - 400 * 86_400)), now);
        assert!(
            daily > once_long_ago && once_long_ago > forgotten,
            "{daily} {once_long_ago} {forgotten}"
        );
    }
}
