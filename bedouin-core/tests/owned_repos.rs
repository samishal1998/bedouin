//! `push: true` repositories against real git: a bare remote, a shallow clone
//! like the one apply makes, and `push_owned` in between.

use bedouin_core::gitsync::{push_owned, status};
use bedouin_core::host::OsHost;
use std::path::Path;
use std::process::Command;

/// A fresh directory, removed when dropped.
struct Tmp(std::path::PathBuf);
impl Tmp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("bedouin-owned-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A bare remote with two commits, and a --depth 1 clone of it.
fn setup(t: &Path) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let (remote, seed, here) = (t.join("remote.git"), t.join("seed"), t.join("here"));
    git(
        t,
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            remote.to_str().unwrap(),
        ],
    );
    git(
        t,
        &[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            seed.to_str().unwrap(),
        ],
    );
    for n in ["a", "b"] {
        std::fs::write(seed.join(n), n).unwrap();
        git(&seed, &["add", "-A"]);
        git(&seed, &["commit", "-qm", n]);
    }
    git(&seed, &["push", "-q", "origin", "HEAD:main"]);
    let url = format!("file://{}", remote.display());
    git(
        t,
        &["clone", "-q", "--depth", "1", &url, here.to_str().unwrap()],
    );
    for d in [&seed, &here] {
        git(d, &["config", "user.name", "t"]);
        git(d, &["config", "user.email", "t@t"]);
    }
    (remote, seed, here)
}

#[test]
fn an_edit_in_a_shallow_clone_is_committed_and_pushed_under_the_remotes_news() {
    let t = Tmp::new("push");
    let (remote, seed, here) = setup(t.path());
    // Someone else pushed meanwhile; and this machine edited a file.
    std::fs::write(seed.join("c"), "c").unwrap();
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "c"]);
    git(&seed, &["push", "-q"]);
    std::fs::write(here.join("a"), "edited here").unwrap();

    let host = OsHost::new();
    let said = push_owned(&host, &here, "bedouin sync: local changes").unwrap();
    assert_eq!(said, "pushed 1 commit");
    assert!(
        !here.join(".git/shallow").exists(),
        "unshallowed before the rebase"
    );
    let log = git(&remote, &["log", "--format=%s", "main"]);
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["bedouin sync: local changes", "c", "b", "a"]
    );

    // Run again: nothing to do, and it says so.
    assert_eq!(push_owned(&host, &here, "x").unwrap(), "up to date");
    let st = status(&host, &here).unwrap();
    assert_eq!((st.changed, st.ahead, st.behind), (0, 0, 0));
}

#[test]
fn a_conflict_is_an_error_that_leaves_the_commit_and_never_forces() {
    let t = Tmp::new("conflict");
    let (remote, seed, here) = setup(t.path());
    std::fs::write(seed.join("a"), "theirs").unwrap();
    git(&seed, &["commit", "-qam", "theirs"]);
    git(&seed, &["push", "-q"]);
    std::fs::write(here.join("a"), "mine").unwrap();

    let err = push_owned(&OsHost::new(), &here, "mine").unwrap_err();
    assert!(err.contains("resolve it"), "{err}");
    // The remote still has their change on top; ours waits locally, intact.
    assert_eq!(
        git(&remote, &["log", "-1", "--format=%s", "main"]),
        "theirs"
    );
    assert_eq!(git(&here, &["log", "-1", "--format=%s"]), "mine");
    assert!(
        !here.join(".git/rebase-merge").exists(),
        "the rebase was undone"
    );
}
