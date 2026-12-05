//! Keeping the config repository in step with edits bedouin makes to it.
//!
//! `add`, `remove`, `alias`, `absorb` and the web UI edit bedouin.yaml; without
//! this the edit sat uncommitted, and `sync` then refused the dirty tree. On by
//! default. Off is a per-clone setting -- `git config bedouin.autosync false`,
//! which `bedouin sync --auto off` writes -- for batching several edits and
//! running `bedouin sync` once at the end. Stored in git's own config rather
//! than bedouin.yaml so turning it off is not itself an edit to commit.

use crate::host::{Host, Line};
use std::path::Path;

/// What happened after an edit, for the caller to say in one line.
#[derive(Debug, PartialEq, Eq)]
pub enum Synced {
    NotARepo,
    Off,
    Committed,
    Pushed,
    /// Committed, but the push did not go through. The commit is kept.
    PushFailed(String),
    Failed(String),
}

fn run(host: &dyn Host, root: &Path, args: &[&str]) -> Result<String, String> {
    let mut full = vec!["-C".to_string(), root.display().to_string()];
    full.extend(args.iter().map(|s| s.to_string()));
    let cmd = crate::gitcmd::git(host, host.env().clone(), &full);
    let (mut out, mut err) = (String::new(), String::new());
    let status = host
        .run(&cmd, &mut |l| match l {
            Line::Out(s) => {
                out.push_str(&s);
                out.push('\n');
            }
            Line::Err(s) => {
                err.push_str(&s);
                err.push('\n');
            }
            _ => {}
        })
        .map_err(|e| e.to_string())?;
    if status.ok() {
        Ok(out.trim().to_string())
    } else {
        Err(err.trim().to_string())
    }
}

pub fn is_repo(host: &dyn Host, root: &Path) -> bool {
    run(host, root, &["rev-parse", "--is-inside-work-tree"]).is_ok_and(|o| o == "true")
}

/// On unless this clone says otherwise.
pub fn enabled(host: &dyn Host, root: &Path) -> bool {
    run(host, root, &["config", "--get", "bedouin.autosync"]).map_or(true, |v| v != "false")
}

pub fn set_enabled(host: &dyn Host, root: &Path, on: bool) -> Result<(), String> {
    let v = if on { "true" } else { "false" };
    run(host, root, &["config", "bedouin.autosync", v]).map(|_| ())
}

fn has_upstream(host: &dyn Host, root: &Path) -> bool {
    run(host, root, &["rev-parse", "--abbrev-ref", "@{u}"]).is_ok()
}

/// Commit everything changed under the config root. `Ok(false)` when there
/// was nothing to commit. Everything, not just bedouin.yaml: `absorb` writes
/// templates too, and .gitignore is what keeps .env.bedouin out.
pub fn commit_all(host: &dyn Host, root: &Path, msg: &str) -> Result<bool, String> {
    run(host, root, &["add", "-A"])?;
    if run(host, root, &["diff", "--cached", "--quiet"]).is_ok() {
        return Ok(false);
    }
    run(host, root, &["commit", "-q", "-m", msg])?;
    Ok(true)
}

/// Push when there is somewhere to push to. `Ok(false)` without an upstream.
pub fn push(host: &dyn Host, root: &Path) -> Result<bool, String> {
    if !has_upstream(host, root) {
        return Ok(false);
    }
    run(host, root, &["push", "-q"])?;
    Ok(true)
}

/// Pull, putting local commits on top. A conflict is not bedouin's to settle:
/// the rebase is undone and the repository left as it was before the pull.
pub fn pull(host: &dyn Host, root: &Path) -> Result<String, String> {
    if !has_upstream(host, root) {
        return Ok(String::new());
    }
    run(host, root, &["pull", "--rebase", "-q"]).map_err(|e| {
        let _ = run(host, root, &["rebase", "--abort"]);
        format!("{e}\n  The pull was undone; resolve it in the repository by hand")
    })
}

/// After an edit: commit it, and push it when the clone has an upstream.
pub fn after_edit(host: &dyn Host, root: &Path, msg: &str) -> Synced {
    if !is_repo(host, root) {
        return Synced::NotARepo;
    }
    if !enabled(host, root) {
        return Synced::Off;
    }
    match commit_all(host, root, msg) {
        Err(e) => Synced::Failed(e),
        Ok(false) => Synced::Committed,
        Ok(true) => match push(host, root) {
            Ok(true) => Synced::Pushed,
            Ok(false) => Synced::Committed,
            Err(e) => Synced::PushFailed(e),
        },
    }
}

/// Where a working tree stands, from what is on disk: no network. Ahead and
/// behind are against the upstream as of the last fetch.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Status {
    pub branch: String,
    pub upstream: bool,
    /// Files with uncommitted changes, untracked ones included.
    pub changed: usize,
    pub ahead: usize,
    pub behind: usize,
}

pub fn status(host: &dyn Host, root: &Path) -> Result<Status, String> {
    let out = run(host, root, &["status", "--porcelain=v2", "--branch"])?;
    let mut st = Status::default();
    for l in out.lines() {
        if let Some(b) = l.strip_prefix("# branch.head ") {
            st.branch = b.to_string();
        } else if l.starts_with("# branch.upstream ") {
            st.upstream = true;
        } else if let Some(ab) = l.strip_prefix("# branch.ab ") {
            let mut it = ab.split(' ');
            st.ahead = it
                .next()
                .and_then(|a| a.trim_start_matches('+').parse().ok())
                .unwrap_or(0);
            st.behind = it
                .next()
                .and_then(|b| b.trim_start_matches('-').parse().ok())
                .unwrap_or(0);
        } else if !l.starts_with('#') && !l.is_empty() {
            st.changed += 1;
        }
    }
    Ok(st)
}

/// A repository declared `push: true`, brought level with its remote in both
/// directions: what changed here is committed, the remote's commits are
/// replayed under it, and the result is pushed. Returns one line saying what
/// happened. A conflict undoes the pull and is an error -- never a force.
pub fn push_owned(host: &dyn Host, root: &Path, msg: &str) -> Result<String, String> {
    // Repos are cloned --depth 1. A shallow history can neither rebase onto a
    // remote that moved on nor always be pushed, so the first push fetches
    // the rest of it, once.
    if host
        .read(&root.join(".git/shallow"))
        .ok()
        .flatten()
        .is_some()
    {
        run(host, root, &["fetch", "-q", "--unshallow"])?;
    }
    let committed = commit_all(host, root, msg)?;
    pull(host, root)?;
    let st = status(host, root)?;
    if !st.upstream {
        return Err(format!(
            "branch `{}` has no upstream to push to -- `git -C {} push -u origin {}` once",
            st.branch,
            root.display(),
            st.branch
        ));
    }
    if st.ahead == 0 {
        return Ok(if committed {
            "committed; nothing new to push".into()
        } else {
            "up to date".into()
        });
    }
    push(host, root)?;
    Ok(format!(
        "pushed {} commit{}",
        st.ahead,
        if st.ahead == 1 { "" } else { "s" }
    ))
}

/// One repository as doctor and the TUI show it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RepoHealth {
    pub path: std::path::PathBuf,
    pub remote: String,
    /// Declared `push: true`, or the config repository itself.
    pub push: bool,
    pub status: Result<Status, String>,
}

impl RepoHealth {
    pub fn read(host: &dyn Host, path: &Path, push: bool) -> Self {
        RepoHealth {
            path: path.to_path_buf(),
            remote: run(host, path, &["remote", "get-url", "origin"]).unwrap_or_default(),
            push,
            status: status(host, path),
        }
    }

    /// What needs doing, in a few words; empty when nothing does.
    pub fn summary(&self) -> String {
        let st = match &self.status {
            Ok(s) => s,
            Err(e) => return format!("cannot read: {e}"),
        };
        let mut parts = Vec::new();
        if st.changed > 0 {
            parts.push(format!("{} changed", st.changed));
        }
        if st.ahead > 0 {
            parts.push(format!("{} to push", st.ahead));
        }
        if st.behind > 0 {
            parts.push(format!("{} to pull", st.behind));
        }
        if parts.is_empty() {
            return "clean".into();
        }
        if !self.push && (st.changed > 0 || st.ahead > 0) {
            parts.push("pull-only: `push: true` has sync push it".into());
        }
        parts.join(", ")
    }
}

/// How GitHub is reached from here, in one line with its fix, or None when
/// ssh works or nothing could be asked.
pub fn github_line(
    host: &dyn Host,
    env: &std::collections::BTreeMap<String, String>,
) -> Option<String> {
    let said = crate::gitcmd::ssh_answer(host, env)?;
    if !said.contains("Permission denied") {
        return None;
    }
    let path: Vec<std::path::PathBuf> = env
        .get("PATH")
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    let gh = host.which("gh", &path).is_some_and(|gh| {
        let mut c =
            crate::host::Cmd::new([gh.display().to_string(), "auth".into(), "status".into()]);
        c.env = env.clone();
        c.stdin_null = true;
        host.run(&c, &mut |_| {}).is_ok_and(|s| s.ok())
    });
    Some(if gh {
        "GitHub refuses this machine's ssh key; git@github.com remotes go over https through gh instead.\n      \
         To use ssh: gh auth refresh -s admin:public_key && gh ssh-key add ~/.ssh/id_ed25519.pub"
            .into()
    } else {
        "GitHub refuses this machine's ssh key, and gh is not signed in: private GitHub repos cannot be reached.\n      \
         Fix one: `gh auth login`, or add ~/.ssh/id_ed25519.pub at github.com/settings/keys"
            .into()
    })
}

/// The repositories bedouin keeps on this machine: the config repository,
/// which always pushes, and every declared clone that is there. A `subdir:`
/// snapshot has no history of its own and is left out.
pub fn kept(
    host: &dyn Host,
    root: &Path,
    repos: &[crate::schema::Repo],
    home: &Path,
) -> Vec<(std::path::PathBuf, bool)> {
    let mut v = vec![(root.to_path_buf(), true)];
    for r in repos.iter().filter(|r| r.subdir.is_none()) {
        let dest = crate::loader::normalize(&r.dest, home, home);
        if host
            .symlink_meta(&dest.join(".git"))
            .ok()
            .flatten()
            .is_some()
        {
            v.push((dest, r.push));
        }
    }
    v.retain(|(p, _)| is_repo(host, p));
    v
}
