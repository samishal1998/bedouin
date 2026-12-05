//! A bedouin command run from inside the TUI, its output streamed into a pane.
//!
//! The command is this same binary run as a child -- `bedouin apply -y`, `sync
//! -y`, `remove -y` -- so what runs is exactly what the CLI runs, with no second
//! code path to drift. Its stdin is /dev/null: anything that would prompt has
//! been answered (`-y`) or asked before the child starts (`sudo -v`, see
//! `mod.rs`), and a prompt nobody can see would hang the pane.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

enum Msg {
    Line(String),
    Done(bool),
}

pub struct Job {
    pub title: String,
    pub lines: Vec<String>,
    /// None while running; then whether it exited 0.
    pub done: Option<bool>,
    /// Lines scrolled up from the bottom. 0 follows the output.
    pub back: usize,
    rx: Receiver<Msg>,
}

impl Job {
    pub fn start(title: &str, args: &[String], config: Option<&Path>) -> Result<Job, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(exe);
        if let Some(c) = config {
            cmd.arg("--config").arg(c);
        }
        let mut child = cmd
            .args(args)
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not start bedouin: {e}"))?;
        let (tx, rx) = channel();
        let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let etx = tx.clone();
        let errs = std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = etx.send(Msg::Line(plain(&l)));
            }
        });
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(Msg::Line(plain(&l)));
            }
            let _ = errs.join();
            let ok = child.wait().is_ok_and(|s| s.success());
            let _ = tx.send(Msg::Done(ok));
        });
        Ok(Job {
            title: title.to_string(),
            lines: Vec::new(),
            done: None,
            back: 0,
            rx,
        })
    }

    /// Take whatever arrived since the last frame.
    pub fn pump(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Line(l) => self.lines.push(l),
                Msg::Done(ok) => self.done = Some(ok),
            }
        }
    }

    pub fn scroll(&mut self, d: isize) {
        let max = self.lines.len().saturating_sub(1) as isize;
        self.back = (self.back as isize - d).clamp(0, max) as usize;
    }
}

/// Escape sequences out. NO_COLOR covers bedouin's own renderer; a package
/// manager it runs may colour regardless.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            if it.peek() == Some(&'[') {
                it.next();
                for c in it.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        // A progress bar redraws itself with \r; keep the last redraw.
        if c == '\r' {
            out.clear();
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn colour_and_redraws_come_out() {
        assert_eq!(super::plain("\x1b[32m✓\x1b[0m done"), "✓ done");
        assert_eq!(super::plain(" 10%\r 55%\r100% ok"), "100% ok");
    }
}
