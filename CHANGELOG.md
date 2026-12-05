# Changelog

Dates are release dates. Versions before 0.2.0 are omitted: they predate this
file and nothing depended on them.

## 0.26.0 — 2026-12-05

**GitHub over https when GitHub refuses the ssh key.** A config cloned as
`git@github.com:…` keeps that remote on every machine, and on one whose key
GitHub does not know, `sync`, `absorb` and every edit's commit-and-push failed
with `Permission denied (publickey)`, while gh sat there signed in and unasked,
because credential helpers only answer https. Every network git command that
would reach GitHub over ssh now asks GitHub once (`ssh -T`, no prompt) and, on
an explicit refusal, runs over https through gh for that command. The remote is
not changed, and no ssh, no network or a timeout leaves the command alone.

**`bedouin doctor` has a git section**: how GitHub is reached from here, with
the one command that fixes it, and every repository bedouin keeps that has
uncommitted files or commits to push or pull.

**`push: true` on a repo.** `bedouin sync` commits what changed in it, pulls
with `--rebase`, and pushes, the way it already did for the config repository.
For a dotfiles clone whose directories are linked into place, edits made
through the links now go back instead of piling up until a re-clone refuses to
run over them. The shallow clone is unshallowed once before the first push. A
conflict undoes the pull and is reported; nothing is force-pushed. `push:` with
`subdir:` is refused when the config is read.

**`pickup` ranks and lets you pick.** Each row gets a score from four signals:
installed by hand, how often and how recently your shell history runs it, and
whether the config declares it only for other machines. It also lists binaries
in `~/.local/bin` (and `~/bin`, `~/go/bin`, `~/.bun/bin`, `~/.deno/bin`) that
you run and no manager owns. History is matched to packages by name and, where
the names differ, by where the binary lives (Cellar, node_modules, pipx venvs,
`cargo install --list`, `dpkg -S`, `pacman -Qo`). Pick rows by number (`1-3,5`,
`all`) at the prompt or with `--add`, and they go into the config in one edit.
Rows installed by hand and never run here are folded unless `-v`.

**The TUI grows git and pickup tabs, and runs commands in a pane.** Apply,
sync (`s`), remove (`x`), absorb (`A`) and adopt completions (`C`) each ask
first, then run as `bedouin <cmd> -y` with output streamed into a pane, instead
of dropping out of the screen. When sudo would ask for a password, the TUI steps
out for `sudo -v` alone first. The git tab pushes a `push: true` repository with
`p`; the pickup tab marks rows with space and adds them with enter.

**Fixed:** `r` in the TUI said "re-planned" and did not re-plan.

## 0.25.0 — 2026-11-06

**Completions are found without being declared.** For a package with no
`completions:`, apply runs its `--help`, looks for a completion subcommand or
flag (`completion`, `completions`, `autocomplete`, `generate-shell-completion`,
`--completions`, ...), and tries the forms tools take the shell in:
positional, `--shell`, `-s`, `--zsh`, `--flag=zsh`. Output counts only if the
configured shell can load it (for zsh, `#compdef` on line one, the only line
compinit reads). `gh completion zsh` exits 0 with a bash script, and npm
prints a sourced bash script for every shell, so a zero exit alone was never
going to be the test. A command counts only where help lists it as one, a
name followed by a gap or a colon and a description: node's help wraps a bare
`completion` onto a line of its own, and `node completion` would run
`./completion.js`. Probes get no stdin, run from `/`, have their children killed at the
timeout too, and never fail a run.

Answers, a "no" included, are kept in `~/.local/state/bedouin/completions.lock`
with the tool's `--version` and a fingerprint of the binary (real path, size,
mtime), so a binary is asked once rather than on every apply. A changed
fingerprint, or a package this run installed, asks again. A mise shim or
rustup proxy is also compared by `--version`, because the shim does not change
when the tool behind it does. A probe that timed out is not recorded as a
"no".

Found generators become ordinary `completion/<pkg>` items, so they regenerate
on upgrade, repair drift, and go when the package goes. A lost lock does not
remove them. A detected generator that stops working does not stop the run:
it is reported, and the tool is asked again. A tool that drops its generator
has the file removed in the run that finds out. A package held back with
`--skip` (directly or through `--skip manager/...`) holds back its completion.
`completions: false` opts a package out, and removes what detection set up.

**`bedouin completions --adopt`** writes the detected generators into the
config with the shell as `{{ shell.name }}`, so other machines run them
without asking. Apply suggests it whenever it finds something new. Only forms
seen to follow the shell are written. Each found form is also asked for a
second shell, because a tool that ignores the word prints this machine's
script everywhere.

**Converged machines run through apply too.** `bedouin apply`, `sync` and
`add` used to stop at "no changes", so they never reached detection. They now
pass through apply's nothing-to-do path, which records adoptions as before
and also finds completions. A state file that cannot be written there is now
reported as a failure rather than passed over in silence.

**One-line entries can be edited.** `set_field` added a new key on the line
below `- { name: gh, from: apt }`, which is outside the mapping, so the edit
was refused. In a typical config that is most packages. The key now goes
inside the braces, and a trailing comment stays where it was. `bedouin
completions`, `add --completions`/`--path` and the TUI form all use this.
Changing a key that is already inside the braces is still refused, with a
message saying so.

**Timeouts hold.** A command that outran its timeout but left a child holding
the output pipe kept bedouin waiting until that child finished. The children
are killed now, and the pipe is no longer waited on after a timeout.

## 0.24.0 — 2026-11-01

**`bedouin ssh --env` copies `.env.bedouin` to the machine.** The clone never
carried it, since it is gitignored, so on a provisioned machine every variable
it set was unset: a target matching `BEDOUIN_PROFILE` silently did not apply.
With `--env` the file beside this config is sent over the existing connection's
stdin to `~/.config/bedouin/.env.bedouin`, mode 600, and listed in that clone's
`.git/info/exclude` so autosync there cannot commit and push it, whatever the
repo's `.gitignore` says. Off by default, because it is a secret landing on
another disk.

## 0.23.2 — 2026-10-31

Four reports from real machines. Each was reproduced in a container and checked
against 0.23.1 before and after.

**Homebrew's installer waited for a keypress.** It was run without
`NONINTERACTIVE=1`, its documented switch, and stopped at "Press RETURN to
continue". Every step now runs with `NONINTERACTIVE=1` and `MISE_YES=1` beside
the existing `DEBIAN_FRONTEND`. But that alone just swaps a hang for a failure:
non-interactive, Homebrew will not ask for the sudo it needs to create
/home/linuxbrew, and its own apt prerequisites were root steps the plan never
showed. 0.23.1 failed at `manager/brew` with "a password is required". Now sudo
is asked for once, Homebrew installs, and `brew install hello` runs.

**`--skip manager/brew` skips what needs brew.** Every `from: brew` package and
every language brew would install are skipped with it, whether or not brew is
already present. Before, each one failed on the missing brew, and the first
failure stopped the run.

**sudo is asked for wherever it is first needed.** Every root step runs as
`sudo -n`, which never prompts, so it assumed the password had been asked for
up front. That only happened when the plan could see a root step, and three
paths reach one without the plan knowing: a language falling back to apt,
Homebrew's prerequisites, and npm into a root-owned prefix. The question now
lives in the one function every root step passes through, and is asked at most
once a run. The keepalive that stops it expiring runs whenever sudo needs a
password, not only when the plan shows a root step.

A user granted sudo by a line in `/etc/sudoers.d` was told the machine "offers
no way to escalate": the check went by group membership, and such a user is in
no sudo group. Measured on Ubuntu 24.04: without a password, that user and one
with no rights at all get the same answer from both `sudo -n true` and
`sudo -n -l`. So a machine with sudo is now one where sudo is asked. A user with
no rights hears "Sorry, user may not run sudo" from sudo and nothing changes.
Only a machine with no sudo is refused without asking.

**npm into a root-owned prefix is escalated.** `needs_root` for npm was a
static `false`: right for a mise node, wrong for a distro node, whose globals go
to /usr/local. That is exactly what the 0.23.0 apt fallback for node installs.
0.23.1 failed with `EACCES, mkdir '/usr/local/lib/node_modules/…'`. Whether
npm's directories are writable is now checked when the step runs, and npm goes
through sudo only when they are not. Checked both ways: a distro npm prompts
once and installs, and a mise npm (this machine's) is writable and never asks.

## 0.23.1 — 2026-10-03

**The system-package fallback can ask for a sudo password.** It chose
`apt golang-1.23-go` correctly and then died on `sudo: a password is required`.
Bedouin asks for the password up front only when the *plan* has a step that
needs root, and a language is planned as a mise install, which does not. The
need appears halfway through, after the download fails, and every apt command
runs as `sudo -n`, which never asks.

The question is asked where the need appears: `sudo -v` first, on the same
terminal, with a line saying why. A user with no sudo rights at all is told
that, rather than being sent into `sudo: a password is required`. Verified for
real with a non-root user whose sudo needs a password, on a pty that answers the
prompt when it shows up: the prompt appears, apt runs, `go1.23.1` is installed.

Under `bedouin ssh` there is a terminal (`-t`), so the prompt reaches you.

## 0.23.0 — 2026-10-03

**A language falls back to the system's package manager.** When every download
of a toolchain fails, `go` and `node` now try the machine's own package manager
before giving up: apt, dnf, zypper, pacman, apk or brew. Reproduced end to end:
Ubuntu 24.04 with `dl.google.com` unreachable and no mirror configured installs
Go 1.23.1 from apt, a fresh shell finds it, and the plan converges.

It never installs a different version than the config asked for. No version,
`latest` and `lts` take whatever the system has. A `major.minor` pin is met only
where the version is in the package name (Debian and Ubuntu's `golang-1.23-go`).
A patch pin, or a pin on a distro that ships one version, is refused and the
original error reported, since 1.27 for a config that said 1.23 is a wrong
answer rather than a degraded one. node brings `npm` with it, because Debian
splits them.

Versioned Debian packages do not put `go` on PATH. Where the toolchain landed is
recorded, steps later in the run see it, and the next `apply` adds it to the
generated PATH file (the plan is made before the fallback is known, so that one
needs a second run, which the output says).

**Built-in mirrors, for same-publisher hosts only.** Go tries `golang.google.cn`
after `dl.google.com`. I looked for more and there are not any to ship: Google
has no second Go host (`storage.googleapis.com/golang` is a 403), and the
popular third-party mirrors fail mise's `.sha256` check or lack the version.
Node has two that work (Tsinghua's and npmmirror), but a mirror is trusted for
the checksum as well as the bytes, so a third-party default would widen who can
put a toolchain on your machine whenever nodejs.org has a bad minute. They are
documented for `mirrors:` instead, chosen by whoever trusts them.

## 0.22.1 — 2026-10-02

**`bedouin ssh` brings the machine's bedouin up to the one driving it.** The
install stage skipped whenever a bedouin was present, so a machine provisioned
before 0.22.0 answered `--apply-options "--skip language/go"` with
`error: unexpected argument '--skip'`: the options were written for this
version and handed to an older one. The stage now compares versions with
`sort -V` and installs the matching release when the machine's is older. Equal
or newer is left alone, so it never downgrades. The comparison is numeric (0.9
is older than 0.10), and the test runs the real shell in a sandbox with a fake
`bedouin` and `curl` rather than checking the string.

If you drive `bedouin ssh` from a build that has not been released, a machine
with an older bedouin will fail the install stage with a 404 for that tag. Use
a released build, or `--install-options BEDOUIN_VERSION=v0.22.0` to say which.

`Shared connection to host closed.` is gone. It was ssh logging at INFO each
time a stage ended on the shared connection; errors and host-key warnings are
still shown.

## 0.22.0 — 2026-10-02

**A language download can fall back to a mirror.** `go@1.23.12` was a 404 from
one machine's network while `dl.google.com` served it fine from another, and the
whole `bedouin ssh` stopped at `language/go`. A language now takes `mirrors:`,
tried in order after the default source fails:

    languages:
      - {name: go, version: "1.23", installer: mise, mirrors: ["https://golang.google.cn/dl"]}

Works for go and node through mise and rust through rustup. Anything else is
refused when the config is read, since a mirror that is accepted and never used
looks exactly like one that failed. If every source fails, the error names the
mirrors that were tried.

Verified for real, not just against a fake: with `dl.google.com` made
unreachable, a plain config fails at `language/go` and the same config with a
mirror installs go 1.23.12. It is also worth knowing what did **not** work. mise
checks every Go download against a `.sha256` served beside it, and the popular
third-party mirrors (aliyun, nju) serve the tarball but 404 on that file, so
they fail; others do not carry the version. `golang.google.cn` serves both but
redirects to `dl.google.com` outside China. There is no built-in default
mirror, because the one I would have shipped does not help where it matters.

**`bedouin ssh` takes options for each stage it runs on the machine.**
`--install-options`, `--clone-options` and `--apply-options`, with
`$BEDOUIN_INSTALL_OPTIONS`, `$BEDOUIN_CLONE_OPTIONS` and `$BEDOUIN_APPLY_OPTIONS`
as the fallback; a flag wins. The apply options go to `bedouin sync`, so
`--apply-options "--skip language/go"` gets a provisioning past a step that
cannot work yet. They are handed to the remote shell as written. The install
options are assignments for the install script and are placed after the pipe,
since `A=1 curl url | sh` sets A for curl alone.

**`bedouin sync` has `--skip`**, as `apply` always did. It is what the last
stage runs.

`tests/sshprivate.sh` now preloads the binary under test onto the target, so the
remote half of a run is the build being tested rather than the last release. It
covers the options, and that a flag beats the environment.

## 0.21.1 — 2026-10-02

**`bedouin ssh` can clone a private repository.** It failed with
`Host key verification failed`, and it failed even with exactly the right key
in the agent: a fresh machine has never seen the git host, `GIT_TERMINAL_PROMPT=0`
silences git but not ssh, and ssh stopped to ask for a typed `yes`. The clone
now uses `StrictHostKeyChecking=accept-new`, which trusts a new host and still
refuses one whose key changed.

The agent is checked on the machine before cloning, so the failure says which
of three things is wrong — no agent reached it, the agent is empty, or the
key is not allowed to read the repository — instead of
`Could not read from remote repository`. It is asked of the machine rather
than inferred from `$SSH_AUTH_SOCK` here, because `IdentityAgent` and
`ForwardAgent <path>` in an ssh config make that variable the wrong thing to
look at.

**The stages share one connection.** Four stages were four logins, so a
password or passphrase was asked for four times. They ride on ssh's own
`ControlMaster` now (verified: one sshd login for a whole run), and the
stages stay separate commands so a failure still names the one that failed.
The socket is under /tmp, since macOS's per-user temp directory leaves no
room for it inside the 104-byte limit on a unix socket path.

**Colour.** Stage headers, `✓` with timings, `✗` and the summary are styled,
and `NO_COLOR` and non-terminals still get plain text.

`tests/sshprivate.sh` runs this against a git server that accepts one key and
a machine that receives it only through the forwarded agent. It fails on 0.21.0.

## 0.21.0 — 2026-09-27

**Edits to the config are committed and pushed.** `add`, `remove`, `alias`,
`completions`, `absorb` and the web UI each commit their edit and push it when
the branch has an upstream. Before, the edit sat uncommitted, the next machine
never saw it, and `bedouin sync` then refused the dirty tree it had left.

On by default, and a no-op when the config is not a git repository. To batch
edits, `bedouin sync --auto off`, make them, then `bedouin sync` once. The
setting is the clone's own `git config bedouin.autosync`, not a line in
bedouin.yaml, so each machine has its own and turning it off is not itself a
change to commit.

**`bedouin sync` pushes as well as pulls.** It commits local changes rather
than refusing them, pulls with `--rebase` so those commits land on top of the
remote, and pushes. A conflict undoes the pull and stops.

## 0.20.2 — 2026-09-20

`bedouin install` had no container coverage, which is the same gap 0.16.2
found for `subdir:` and hooks: the feature was verified by hand and then the
verification was thrown away. There is a fixture now, and a CI row, covering
both checksum shapes, the refusal path, that the archive names the binary,
that the tag is recorded, and the 0.20.1 case where a rename must not delete
the file it just wrote.

**A token can come from the environment.** `$GH_TOKEN` and `$GITHUB_TOKEN` are
read before `gh auth token` is asked — CI has no `gh` to ask, and 60 anonymous
requests an hour shared across every runner behind one address is not a budget
a test can rely on. `step_env` carries both through, so `from: github` resolves
with the same token during apply.

**Two errors that said nothing useful.** A 401 now says the token was rejected
and where to look for it, rather than `curl: (22) ... error: 401`. A 404 now
says the repository may be private and invisible to this token, because GitHub
answers 404 rather than 403 to someone who cannot see a repository — so "it
does not exist" and "you cannot read it" are the same reply.

## 0.20.1 — 2026-09-19

Two bugs found by pointing 0.20.0 at a real config.

**A package name with a slash became a directory.** `from: github` names a
package `org/repo`, and every filename bedouin derives from a package name
took the slash with it: `eza-community/eza` wanted to write
`~/.zshrc.d/30-eza-community/eza-aliases.zsh`, which is two path components.
Derived filenames use the last segment now.

Completion files are named for the *command*, not the package. zsh loads `_gh`
to complete `gh`; a file called `_cli` (from `cli/cli`) would sit in the
directory doing nothing. `generate:` already names the command as its first
word, so that is what the file is called — reduced to a basename, because
bedouin's own generator names itself by full path.

**A renamed package deleted the file it had just written.** Removals are
planned last, so `gh` becoming `cli/cli` wrote `_gh` under the new item and
then unlinked it under the old one. A removal now skips any file another item
already owns: the record is dropped, the file stays. This is only reachable
because the fix above makes two different package names produce one filename,
which is the point of it.

**The matcher prefers a tarball to a zip.** eza publishes
`eza_x86_64-unknown-linux-musl.tar.gz` beside a `.zip` of the same build, and
with no preference the two tied and the whole release was refused as
ambiguous. zip stays a candidate — some projects ship nothing else — it just
loses to a tarball on a system that does not run Windows.

## 0.20.0 — 2026-09-13

**`bedouin install org/repo` — packages from GitHub releases.**

    bedouin install sharkdp/fd
    bedouin install helix-editor/helix@prerelease
    bedouin install foo/bar@/^tui-/        # one product out of a shared repo

and declaratively, so it survives a fresh machine:

    packages:
      - name: BurntSushi/ripgrep
        from: github
        version: 15.2.0

Resolve a release, choose the file that runs here, verify it, unpack it, place
one binary in ~/.local/bin. Plan, apply, pinning an older tag and dropping the
line all behave like any other package.

**Choosing refuses rather than guesses.** Release naming is not standardised
and the four projects this was built against use four schemes. helix publishes
`helix-25.07.1-source.tar.xz` in the same release as its binaries, and it
scores like a real asset until the filter throws it out. A tie at the top, or
nothing that fits, prints the whole asset list and stops. On Alpine a `gnu`
build is rejected outright rather than ranked below musl: there is no glibc
there, so it is not a worse answer, it is not an answer.

**The archive decides what the binary is called.** `BurntSushi/ripgrep` ships
`rg`, and the first real run installed it as `ripgrep` — a working binary under
a name nobody types.

**Every archive shape names the program that opens it**, checked before the
download. `tar -xJf` does not decompress xz itself, it execs `xz`, and the
first helix install failed on `tar (child): xz: Cannot exec` after fetching
40MB.

Checksums are verified in both shapes that exist — a `.sha256` beside each
asset, and one `checksums.txt` for the release — and a mismatch discards the
download. A release with none says so: fd and helix publish none, and refusing
would rule out much of the ecosystem.

`gh auth token` is borrowed when present, as `gitcmd` borrows its credential
helper: 60 anonymous requests an hour against 5000.

**`--generate`** writes a `curl … | sh` installer for one release: a
`case "$(uname -s)-$(uname -m)"` table of direct URLs and the checksums the
project published, resolved at generate time. Verified by running the output
with no bedouin present. Deliberately not a general asset matcher in shell —
that is the subtlest code here and a second copy would drift.

**`bedouin-installer`** is the same engine standalone: no config, no state,
1.9MB against the main binary's 7MB, released for every platform. A workspace
member over bedouin-core rather than a second implementation.

Three things this manager does not share with the others. `recipe::install`
returns `Option<Cmd>` now, because installing from a release is a pipeline and
returning a command for it would be a lie the executor had to work around.
Removal uses the path recorded at install time, since `sharkdp/fd` is not the
name of a file. And `probe_bin` for github is `curl`: it is not a program on
this machine, it is a service, and what it needs locally is something to fetch
with.

`pickup` cannot see tools installed this way, and that is not closeable: every
other manager has an installed set to ask for, and GitHub has none.

## 0.19.0 — 2026-09-13

**Six more package managers, and two platforms Bedouin could not manage at
all.**

    pacman  pnpm
    apk     bun
            yarn
            pipx

pacman and apk were missing rather than merely absent. Bedouin already knew
`Distro::ArchLinux` and `DistroLike::Arch`, and the ssh bootstrap already had a
pacman branch — but there was no `Manager::Pacman`, so an Arch user could match
on their own distro and then had nothing to install packages with. Alpine was
not a distro at all, which is why the bootstrap refused it by name. Alpine now
brings `Distro::Alpine`, `DistroLike::Alpine`, the `alpine` and `alpine-like`
arms, and an apk branch in the bootstrap, so `bedouin ssh` reaches it.

**Nothing to do was not nothing to record.** A package whose name matches its
binary — `tree`, `jq`, most things — planned as a NoOp, and a plan with no
changes returned before the adoption sweep ever ran. So `bedouin add apt:tree`
for a package you already had declared it in the config and then never wrote it
down, which is precisely the "Bedouin never learns about it" that `pickup`
exists to answer. `apply::adopt_only` runs on that path now, under the state
lock. This is the second half of 0.16.3: that release stopped Bedouin claiming
what it had not installed, and this one starts it recording what it adopted.

**Three measurements changed the code rather than confirming it:**

  - `pnpm add -g` refuses outright unless `$PNPM_HOME/bin` is on PATH, and pnpm
    reads the variable rather than inferring it. `step_env` sets it — the first
    per-manager environment variable, with a comment saying a second one wants
    a table.
  - pnpm puts binaries in `$PNPM_HOME/bin`, not `$PNPM_HOME`.
  - `yarn@4` does not exist on npm at all (ETARGET). The npm `yarn` package is
    classic, which is the only yarn with globals; yarn 2 removed them. Install
    and remove work; `pickup` does not ask yarn anything.

`pickup` learns pacman, apk, pnpm, bun and pipx. Arch and Alpine are better
signals than apt: `pacman -Qe` is what was asked for explicitly, and
`/etc/apk/world` is the same list kept as a plain file.

**Three tests now loop over `Manager::ALL`** rather than checking one manager,
because the matches that bite are the ones with a wildcard arm where the
compiler stays quiet. One immediately caught `pinned` dropping pacman's
version. Arch repositories carry only the current version of a package, so a
pin cannot be satisfied — it is refused when the config is read now, via
`Manager::pins_versions`, rather than silently installing the current one and
reporting success.

CI gains an Arch row and an Alpine row that install a package, converge, and
run the whole pickup-and-adopt loop.

## 0.18.1 — 2026-09-13

pickup offered crates it cannot install. `cargo install --git` records a source
rather than a published version, and `from: cargo` has no way to spell that, so
`bedouin add cargo:<name>` for one of those adopts cleanly on the machine you
are standing at — the manager has it, so nothing is installed — and then fails
on a fresh machine, because the crate was never published.

Found by running the real pipeline against a real crate list rather than the
test's: one of the four crates on the development machine is installed from a
git URL, and pickup was suggesting it.

Registry crates only now. A config that cannot rebuild the machine is the one
outcome worth leaving a row out over, and the docs say so rather than leaving
it a silent omission.

## 0.18.0 — 2026-09-13

**`bedouin pickup` finds what you installed without thinking about it.**

You need ripgrep, you type `apt install ripgrep`, and the config that is
supposed to rebuild this machine never hears about it. pickup asks each manager
what a person installed on purpose, subtracts what the config declares, and
prints the difference with the line that adopts it:

    3 installed by hand, not in the config:

      ripgrep                       bedouin add apt:ripgrep
      is-odd                        bedouin add npm:is-odd
      eza                           bedouin add cargo:eza

It reads, never writes, and always exits 0. This is information, not drift, and
a status that never returns to zero says nothing the second time.

Adopting is the printed line and nothing more. The first `apply` after it asks
the manager whether the package is already there, finds that it is, installs
nothing and records the package as yours — which is 0.16.3's work paying for
itself: without it, adopting a package Bedouin had not installed was how you
got it uninstalled later.

**What each manager is asked**, because "what did someone install" is a
different question in each one. apt: manually-installed filtered to priority
`optional`/`extra` — `apt-mark showmanual` alone is 93 packages on a bare
image, and the filter cuts that to 3, which on debian:12 is exactly the three
that were installed by hand. brew: `leaves`, which already means this. cargo:
`install --list`. npm: globals minus `npm` and `corepack`, which ship with node.

dnf and zypper are not asked, and say so under `--verbose`. `dnf
repoquery --userinstalled` is right on a real install and returns the whole base
system in a container, because the image build marked it user-installed; rpm has
no `Priority` to filter on. The clean signal is `dnf history`, where the first
transaction is the image and later ones are the user — which means parsing
transactions rather than reading a list. Marked, not guessed at.

`apply::step_env` is public now. pickup asks managers questions and has to find
them the way apply does: npm lives in mise's shims and cargo in `~/.cargo/bin`,
neither of which is on a login PATH. Caught in a container, where pickup found
every apt package and silently no npm ones.

## 0.17.0 — 2026-09-13

**npm is a package manager now, and adding the next one is a shorter walk.**

`from: npm` installs a global. npm is never bootstrapped: it arrives with node,
so declaring node under `languages:` is what makes npm resolvable — and if the
machine already has its own node, that is the npm Bedouin drives. Globals go
where your npm puts them, not somewhere of Bedouin's choosing.

    languages:
      - {name: node, version: lts}
    packages:
      - {name: prettier, from: npm}

Bedouin never runs `sudo npm`. Under a node it manages, the global prefix
belongs to the user and root would be wrong — worse than wrong, since root has
no mise and would resolve a different node, or none. A distro-packaged node
puts globals under `/usr/local` and a non-root install fails loudly with
`EACCES` naming the path. That is the safe half of a question whose honest
answer depends on the machine; the ceiling is marked in `needs_root`.

Verified on a bare Ubuntu image: no node, no npm, `apply`, and both the
language and the npm package land and converge. A global installed by hand
records `owner: preexisting`; one Bedouin installed records `owner: bedouin`.

**The groundwork.** Adding a manager meant finding every place that knew
something about managers. The exhaustive matches in `recipe.rs` were never the
problem — the compiler names those, and for npm it named exactly four. The
hazard was the matches with a default arm, where a new manager is silently
wrong instead. Three of those are now `probe_bin`, `installs_packages` and
`installs_toolchains` on `Manager`, beside `runs_on` and `is_bootstrappable`.

One remained, and it bit during this very change: `pinned` has a `_` arm
returning the bare package name, so npm would have accepted `version:` and
installed latest, reporting success. It is asserted in a test now rather than
assumed.

`recipe::provides_manager` says which manager a language brings with it — node
ships npm — which is the general form of the rule that already existed for
rust and cargo.

## 0.16.3 — 2026-09-13

**Bedouin could remove software it never installed.** Found while designing
package discovery, reproduced against real apt and real dnf, fixed here rather
than shipped alongside a feature that would have made it far more likely.

`plan` decides whether a package is installed by looking for a binary named
after it. That is simply wrong whenever the two differ, which is common:
`dnsutils` ships `dig`, `bind-utils` ships `dig`, `git-delta` ships `delta`.
For those, `which` said "not installed", `plan` said Create, the manager turned
the install into a no-op because the package was already there — and Bedouin
recorded itself as the owner. Dropping the line from the config later scheduled
a remove:

    - package   dnsutils    was: apt, owner: bedouin
    Plan: 0 to add, 0 to change, 1 to remove.

`apply` now asks the manager before it installs, through a new
`recipe::installed`: `dpkg-query` for apt, `rpm -q` for dnf and zypper,
`brew list --versions`, `cargo install --list`. A package that is already there
is adopted as `Preexisting` and the install is skipped. A manager with no cheap
way to answer returns `None` and installs exactly as before — not knowing is
the old behaviour, not a new failure. The probe is deliberately not escalated:
asking whether a package is present is not a privileged question.

The question is asked in `apply` and not in `plan` on purpose. `plan` runs no
commands at all, which is what makes it safe on the hot paths — every web API
read, every TUI refresh, every reconcile tick — and it stays that way.

The package match also gains the `Owner::Preexisting` guard that the repo match
has had since 0.16.0. Without it a pinned `version:` fired the Upgrade arm
against an adopted package, installing over somebody's own copy and claiming it
on the way through.

Verified end to end in containers on both families: a hand-installed package
records `owner: preexisting`, one Bedouin installed records `owner: bedouin`,
and dropping either from the config no longer touches the first.

## 0.16.2 — 2026-09-12

**A twelve-distro container run found three bugs in provisioning, all of them
in code 0.16.0 and 0.16.1 shipped.** CI smoke-tested three images; the features
added over those two releases — `subdir:` export, hooks, `bedouin ssh`,
`bedouin cloudinit` — had no container coverage on any distro, and the ssh
bootstrap's dnf, pacman and zypper branches had never run anywhere.

Rocky 9 and Alma 9 could not be provisioned at all. Both ship `curl-minimal`,
which provides curl(1) and conflicts with the full `curl` package, so a machine
that has curl and lacks git — the RHEL 9 default — asked for `git curl` and
lost the whole transaction to the half it already had. Both provisioning paths
made the same mistake: `bedouin ssh` in its bootstrap, and `bedouin cloudinit`
in a `packages:` list. They now share one string that asks for only what is
missing, so they cannot drift on what a new machine needs.

`subdir:` could not work on openSUSE Leap. The export is
`git archive | tar -x`, Leap's base image has no tar, and git does not pull one
in, so it died mid-pipeline on `tar: command not found`. tar is checked in the
same pre-flight that proves the subdir exists — which already runs before
`dest` is cleared, so a machine without tar keeps the snapshot it had and is
told what to install — and both provisioning paths install it.

`bedouin sync` exited 0 when a declared repo failed to pull or export. One repo
failing should not stop the others, but the exit code is the only part a script
reads, and `bedouin ssh` ends on `bedouin sync -y` — so a provision whose
config repo never landed reported success.

Testing: a fixture for `subdir:` and hooks that needs no package manager, so it
runs on Arch too, which has no `Manager` and had no container coverage at all.
It pins two decisions that were previously only comments: `sync` is what chases
a moved remote, and `plan` deliberately does not, because plan decides offline
and convergence depends on it. CI gains an Arch row and a Leap row, and pulls
the bootstrap string out of the Rust source rather than a copy.

Docs: `subdir:` is documented, including the tar requirement; `links.mdx` no
longer claims a subdirectory cannot be a repo on its own; private-repo
credentials and `sync`'s exit code are written down.

## 0.16.1 — 2026-09-08

**The web UI went through a full interface review — accessibility, layout,
copy, typography, colour and motion — and this is the result.** Five findings
were blockers.

Editing a value was reachable by pointer only; it is a real `<button>` now,
so the keyboard works and the focus ring and accessible name come free. The
inline editor had no focus indicator at all — a `:focus` rule was
out-specifying the global `:focus-visible` one, and its border was madder
either way. Four of the nine section tabs were invisible at 420px behind a
scrollbar-less scroll container; they wrap now. On a phone the details pane —
the only place the edit and delete controls live — sat thousands of pixels
below the list, so tapping a row did nothing you could see; it sits above the
list and stays pinned.

Two dyes failed contrast as 14px sigil text, one per theme: light ochre and
dark madder. Both corrected, and the selection tint eased from 11% to 8%,
which was the worst case and also lifts the row detail above its threshold.

Then: the verdict's "to add" rendered 8.32px on every phone; the band's
animation replayed for a second after every save; the save and cancel buttons
were 20×20 and four pixels apart with no shape at rest; nothing acknowledged
a press during a write; the row detail was the one machine value set in the
annotation face; text inputs had no visible boundary until focused; the tab
strip announced tabs with no panel and nine tab stops; the page had no
headings; one icon shipped an invisible dead stroke; and refusals stated a
fact without naming the next step.

## 0.16.0 — 2026-09-06

**Private repositories work, quietly.** Every git command bedouin runs now
carries `GIT_TERMINAL_PROMPT=0` — a private repo used to make git wait for a
username on a terminal nobody is watching, ten silent minutes to the timeout,
which in the reconcile daemon was a machine that just stopped converging. And
when `gh` is installed, it is appended as a credential helper for that one
command: signed into gh means private GitHub repos clone and `bedouin sync`
pulls, with no global gitconfig edits and the user's own helpers untouched.

**Repos: a moved pin is a change, and `subdir:` syncs one directory.**
Changing `ref:` used to plan NoOp forever. It now plans as an upgrade and
re-clones — refusing first if the tree is dirty, a guard the changed-remote
path also gained (it used to delete uncommitted work without asking).
`subdir: nvim` puts that directory's contents at `dest` with nothing nested
and no symlink: the clone lives in `~/.local/share/bedouin/repos`, `dest` is
an exported snapshot bedouin owns, and `bedouin sync` re-exports it — fetch
first, clear second, unpack third, so files deleted upstream leave, and a
dead network leaves a stale snapshot rather than an empty one.

**Hooks.** `hooks: {before_apply, before_step, after_step, on_failure,
after_apply}` — conditional arms and `{{ env }}` included, frozen into the
plan artifact like everything else, so `apply -f` runs exactly the hooks that
were reviewed. `before_apply` failing stops the run before the first step;
the step hooks see `BEDOUIN_STEP` and `BEDOUIN_ACTION`; the observers see
`BEDOUIN_STATUS`. One block per config, across includes.

**`bedouin ssh user@host`.** Install bedouin on a machine, clone the config,
apply — four staged commands over your ssh connection, agent forwarded for
exactly that long, nothing credential-shaped stored on the box. Running it
again pulls and applies the delta, which makes it the re-provision command
too. Extra ssh flags pass through after `--`. Verified against a bare
ubuntu:24.04 container: no git, no curl, no bedouin — one command later,
five steps applied.

**`bedouin cloudinit`.** The same walk written down for a machine that boots
unattended: user-data that installs bedouin, clones with a generated
read-only deploy key, applies. The public half is printed for the forge; the
private half exists only inside the file, which is why the file is
age-encrypted by default (`age -d user-data.age | …`) and `--plain` comes
with a warning that means it.

**Reviewed before release.** An adversarial review of this diff confirmed 22
findings; every one is fixed. The theme: the snapshot's "clear and re-export"
rule must never touch a dest that is not yet a snapshot — an adopted
directory stays adopted no matter what the config says, a dest that is still
a git clone gets the dirty guard (which now also counts unpushed commits and
stashes, and fails closed), sync refreshes only what state says bedouin
exported, and a typo'd `subdir:` is refused before anything is cleared.
Deploy keys are 0600 from the first byte, the provisioned clone remembers its
key so the second sync still pulls, and the forwarded agent reaches the
declared repos too.

Configs using `hooks:` or `subdir:` are rejected by older binaries — upgrade
the fleet first (`bedouin self upgrade`), then the config.

## 0.15.2 — 2026-09-04

**An entry from an `includes:` file says so, instead of offering a button that
cannot work.** A config is the merge of the entry file and everything it
includes, while every edit rewrites the entry file alone. The edits already
refused an entry they could not find — nothing was ever corrupted — but the
refusal read "no package named `ripgrep` in this config" about a package
plainly in the config. Those rows now show where they are declared, with no
delete button and no editable fields.

## 0.15.1 — 2026-09-04

**Clearing a field in the browser wrote a null instead of removing it.**
`version:` with nothing after it parses as null, and null is a value — an
absent `version:` means "latest", a null one is a config saying something
nobody typed. `edit::unset_field` takes the key back out, and an emptied alias
is removed rather than set to nothing.

## 0.15.0 — 2026-09-04

**The web UI edits the config.** Add, change and remove entries in any
section, from the browser. Three things stand in the way of that being a
mistake, and none is optional.

**Writes exist only on a loopback bind.** `--hostname 0.0.0.0` still serves a
read-only view — the mutating routes are not registered at all, so they 404
rather than 403. An edit here decides what `bedouin apply` runs, and offering
that to a network that never proved who it was is not a thing to do by
default. Reach it through an ssh tunnel, which presents as loopback anyway.

**A header a form cannot set.** Binding to 127.0.0.1 is not a boundary against
a browser: any page you visit can POST to it, and a plain `<form>` goes
cross-origin with no preflight. A drive-by page could add a package with a
`script:` field and your next apply would run it under sudo. Every write must
carry `X-Bedouin: 1` — a form cannot set a header, and a `fetch` that sets one
becomes a preflight this server never answers. Origin is checked too, when the
browser sends it.

**Forms are seeded from the config's own text.** `/api/state` now ships the
raw value of every editable key beside the resolved one. This is the whole
game: `from: { macos: brew, default: apt }` RESOLVES to `apt` on Linux, and a
form seeded from that would write `apt` over the mapping and delete the macOS
arm — on a machine where nothing looks wrong afterwards. A key that no
single-line form can round-trip is left out and shown read-only rather than
flattened.

Every write goes through `run::write_verified`: back up, write, re-plan, and
put the original back if the result no longer loads. One lock spans the whole
read-modify-write, so two tabs cannot read the same text and write over one
another. The server hands the new snapshot back with the response rather than
making the page ask again and race the next edit.

The footer stopped claiming "this view reads" — it says which of the two
things an edit changes, and says so differently when the view is read-only.

## 0.14.0 — 2026-09-04

**Search.** `/` focuses it. Typing filters every section at once and the tab
counts become match counts, so "where is zellij" is answered without knowing
it is a package. If the section you are on has no matches and another does, it
moves you there. A row matches on everything it shows — its name, the detail
beside it, and every field in the pane that opens when you pick it. The band
answers the query too: non-matching threads fade rather than vanish, so where
a match sits in the whole plan stays visible.

**Marks.** One inline SVG sprite, no icon font and no request — this page is
embedded in a binary that runs on machines with no network. They replace the
tracked uppercase kind word, on the tent's own 24 grid and its 45-degree
diagonals. The action sigils stay text: `+ ~ -` in madder, ochre and olive
already read at a glance and belong to the monospace voice. The page also has
a real favicon at last, instead of the deliberate blank it has shipped since
0.10.

**Every config section is now editable.** `edit.rs` could only find an entry
by `name:`, so files, repos and links were invisible to every edit in the
module — no create, no update, no delete. They are keyed by `dest:` instead,
which is the only thing unique about them. `Section` grows an `id_field()`,
`add_entry` generalises `add_package`, and `remove_alias` closes the last gap.
Values are quoted only when leaving them bare would change their meaning:
`~/.config/nvim` is fine, but `1.80` is a float, `0644` is an int, `no` is
false and a bare `~` is null.

**Two things that were quietly wrong.** `verify_only_change` promised that an
edit changed nothing else and never checked — its body ended `let _ =
before_text;`. It counts now. And `expected_after`, the guard that a removal
touched exactly one entry, compared against a document with nothing removed
for any dest-keyed section.

**`write_config_verified` moved into core** as `run::write_verified`, so the
web UI can edit a config with the same net the CLI has: back up, write,
re-plan, and put the original back if the result no longer loads. It carries
the file's existing mode through the write now — `Host::write` always sets
one, and picking a number silently re-permissions a config that is in git.

The browser can search and read, not yet write; the endpoints are next.

## 0.13.0 — 2026-09-04

**`bedouin self upgrade`.** It checks for a newer release, shows what is out
of date, asks, and replaces the binaries in place. `--check` reports and exits
2 — the same "there is work pending" that `plan` and `doctor` use, so a timer
or a CI step can gate on it. `-y` skips the prompt. `bedouin self version`
says what is installed and needs no network at all.

**Not `bedouin upgrade`.** bedouin's entire subject is installing and
upgrading packages, so a bare `upgrade` would read as "bring my machine's
software up to date" — which is a thing bedouin deliberately does not do
(§7.2: `latest` means install if absent, never upgrade). The `self` namespace
is the difference between the tool and its subject.

**It upgrades the sidecar too, but only if you have one.** `bedouin ui` pins
`bedouin-ui` to an exact matching version, so upgrading bedouin and leaving a
stale sidecar behind just means the next `bedouin ui` re-downloads. Anyone who
has never run `bedouin ui` gets no web server pushed onto their machine by an
upgrade; it is still fetched on first use.

**How it finds the newest version.** `/releases/latest` redirects to
`/releases/tag/vX.Y.Z`, so the tag is in the URL curl lands on: one request,
no token, no JSON, and no 60-per-hour GitHub API rate limit shared with
everyone else behind the same NAT. A redirect that is not a release tag — a
sign-in wall, a moved repository — reads as no version rather than as one.

**Replacing a running binary.** Staged in a directory beside the target, then
renamed over it. The rename is atomic and within one filesystem, so it cannot
leave half a binary at the path, and creating that staging directory fails
immediately when the install directory needs root — which is a better error
than downloading nine megabytes first. It never silently escalates; it prints
the `sudo` command and stops.

Versions compare as numbers. As text `0.9.0` sorts above `0.12.1`, which would
have told everyone on 0.9.0 they were current and quietly stranded them there.

One download path, not two: `bedouin ui`'s fetch and this one are the same
code in `release.rs`, so the SHA256 verification cannot drift between them.

Upgrading *to* 0.13.0 still needs `install.sh` — 0.12.1 has no `self` command
to run. After that, `bedouin self upgrade` is the way.

## 0.12.1 — 2026-09-04

**Plan warnings are a banner again, not footer text.** 0.12.0 moved them into
the footer at 0.74rem, which is the wrong size and the wrong end of the page
for "this package was skipped because the machine has no brew". They sit
directly under the band now: a warning is a reason not to trust the verdict
above it, and it belongs next to what it undermines.

## 0.12.0 — 2026-09-04

**The web UI has a face of its own.** Madder is a dye before it is a hex
value, and it is the one bedouin weaving actually uses — so the palette is now
the rest of that dye pot: madder, ochre and olive, on goat-hair black or
undyed wool. The three dyes land where a developer already expects them, red
on remove and green on add: legibility outranks the conceit. Monospace is the
page's voice rather than its code font, because this is a machine describing
itself; the sans is demoted to annotation.

**The verdict moved to the top.** How many things this machine needs is the
only fact most visits are here for, and it used to be a sentence in the
footer. It is now the largest type on the page. When there is nothing to do it
says `camp is pitched`.

**The band.** One thread per item in the plan, dyed by what it does, running
edge to edge under the header — the rule between the verdict and the content
is the plan itself. Where the weave is dense with colour, the machine has work
to do; picking a thread selects its item. With nothing to do it falls back to
the bare warp, because a finished camp is a pattern too, not an empty box.
It is `aria-hidden` and out of the tab order on purpose: it is a pointer
shortcut to the list below, which carries the same items in the same order
with real names, and sixty tab stops in front of the content would be a worse
page for the people it claims to help.

**Two fixes behind the paint.** `action` in `/api/state` was Rust's `Debug`
output — `reinstall { from_method: "apt", to_method: "cargo" }` — where the
TUI has always said `reinstall via apt -> cargo`. `action_label` moved to
`bedouin-core`, so both front ends now spell an action one way. And a failed
`/api/state` showed `500 Internal Server Error` while throwing away the
message bedouin-ui had put in the body; the page shows the real reason now.

Empty sections say what would go there and the command that puts it there.

## 0.11.1 — 2026-09-04

**`bedouin ui --hostname`.** It still binds loopback by default — this serves
a machine's configuration, and that is not a thing to put on an interface by
accident — but `-H 0.0.0.0` is how you say you meant it.

Bind anywhere but loopback and it says so, once, at startup: there is no
authentication, so anyone who can reach the port can read the config, the
machine's facts and the *names* of the environment variables it reads. On a
rented box `0.0.0.0` is the internet, not a LAN.

Loopback is decided by asking the socket, not the string: `localhost` resolves
to `::1` and `127.0.0.2` is loopback too, and neither is spelled `127.0.0.1`.

## 0.11.0 — 2026-09-04

**The web UI has an interface.** Astro, built to a single inlined file and
embedded in the sidecar with `include_str!` — 16 KB, no runtime asset
lookup, because a binary that is *fetched into a directory of its own* cannot
expect to find files beside itself.

The same nine sections as the TUI — plan, packages, files, repos, links,
aliases, languages, doctor, env — with a list, a details pane, the mark's
palette in both light and dark, and `j`/`k` because the TUI has them. The
empty states get the tent.

**One endpoint, `/api/state`.** Nine would each re-probe the machine;
`run::plan` is the expensive call and it already produces everything the page
draws. A test asserts every key the page indexes by name still exists — a
rename there is a blank screen with nothing else to catch it.

The page is read-only for now: applying is still `bedouin apply`, and the
footer says so rather than showing a button that is not wired.

## 0.10.0 — 2026-09-04

**`bedouin ui` serves a web UI, from a separate binary.** The HTTP stack and
the built assets live in `bedouin-ui`, which is released beside `bedouin` and
never inside it. The bootstrap binary grew by **52 KB** — the logic to look
for the sidecar, fetch it, verify it and hand over. It costs that little
because the download is `curl` through the `Host`, exactly as brew, mise and
rustup are bootstrapped: no new dependency reaches the static musl binary.

Missing, it says what it will fetch, from where and into where, and asks.
Present, it `exec`s — replacing the process rather than spawning one, which is
what lets the server own the terminal you started it from. That is the answer
to the privilege problem the TUI dodged: **sudo prompts in your terminal**, and
no password crosses HTTP.

The sidecar's version must match; a plan rendered by a different core is a
plan for a different program. The tarball is checked against the release's
`SHA256SUMS` before anything is executed, and a release without published sums
is one this refuses to install.

Serving now: `/api/plan` and `/api/facts`, both real. The interface itself is
next.

## 0.9.0 — 2026-09-04

**`n` adds an entry.** Packages take a name, a manager and an optional
version; aliases take a name and a value. Both go through the same text
surgery as an edit, and both show the diff of what was written. Sections with
no way to add — files, repos, links, languages — say so and point at `e`
rather than offering a form that cannot deliver.

**The mark, in characters.** The tent from
`assets/icon/bedouin-mark-mono.svg` renders as ASCII: it fills the empty
states, and it goes up a row at a time while the first plan is computed. That
wait is real — planning probes the machine, resolves the config and reads
files — and it used to be spent on a blank terminal, because the plan ran
before the screen existed. Terminal first now, then plan.

## 0.8.0 — 2026-09-04

**The form edits every field, not just `version`.** A package offers `from`,
`version`, `only`, `needs`, `path` and `script`; a language offers
`installer`, `version` and `only` — every key `edit::set_field` can write.
`↑`/`↓` moves between them, `enter` commits the one you are on.

**And it edits what is written, not what was resolved.** This is the reason
the change is not simply "add more fields". `from: { macos: brew, default: apt }`
*resolves* to `apt` on Linux, so a form seeded from the resolved value would
have committed `from: apt` and silently deleted the macOS arm — quietly
breaking the other machine the config exists to serve. Fields are seeded from
the config text, so the condition is what you edit and what survives. There is
a test that commits a conditional back unchanged and asserts the macOS arm is
still there.

An entry written inline (`- { name: jq, from: apt }`) still cannot be
round-tripped by a one-line form, and still says so and points at `e`.

## 0.7.0 — 2026-09-04

**The TUI wears the mark's colours.** Madder — `#A82A24`, and the lift at
`#D4443C` — taken from `assets/icon/bedouin-mark-*.svg` and the names the
docs site already uses. Selection is sand on madder, the pairing the logo
itself uses. Set as RGB rather than one of the sixteen ANSI slots, because
those are whatever the reader's theme says they are, and a brand colour that
becomes someone's "bright red" is not a brand colour.

Additions stay green. That convention is older and louder than any brand, and
a palette where "will install" and "will remove" are the same hue is a palette
that lies. Everything else — changes, removals, drift, the chrome — sits in
the madder family.

**A details pane beside the list.** The selected item opened out: for a
package its managers, version, `needs`, `path`, aliases, completions and the
full text of each `rc:` block; for a plan step its id, action, matched arms
and payload; for drift what changed and what apply would do about it; for an
environment variable what happens if it stays unset. Below 90 columns the pane
is dropped rather than crushed, and the list takes the full width.

## 0.6.0 — 2026-09-04

**The TUI navigates the whole config, not just the plan.** Nine sections —
plan, packages, files, repos, links, aliases, languages, doctor, env — with
`tab` between them and a cursor kept per section, so moving away and back
returns you where you were.

**Editing, two ways.** `enter` opens a form on the fields the text surgery in
`edit.rs` can safely change; `e` opens `$EDITOR` at the item's line and
re-plans on return. Both exist because neither is sufficient: a form cannot
represent a conditional value like `from: { macos: brew, default: apt }`, and
it cannot edit an entry written inline as `- { name: jq, from: apt }` — the
majority spelling in a real config. It now says so and points at `e` rather
than surfacing a YAML parse error.

**`d` diffs three different things**, depending on what is selected: what
apply would write against what is on disk (a rendered template, or the block
inside an rc file), drift for a doctor row, and — after a form edit — the
before and after of the config itself.

Costs about 110 KB gzipped over the previous TUI: 2.10 MB against 1.99.

## 0.5.1 — 2026-09-04

**bedouin installs its own shell completion.** Nobody should have to declare
completions for the tool that is configuring their shell, so every plan now
carries a `completion/bedouin` item generated by re-invoking the running
binary. Works for bash, zsh and fish.

This also fixed the half that would have made it useless: the block that puts
the completions directory on `fpath` was only written when the config wrote
*other* shell files, so a minimal config got a completion in a directory
nothing read. That block is no longer conditional — which does mean bedouin
leaves one marked block in your rc file even for a config that declares
nothing else.

## 0.5.0 — 2026-09-03

**`bedouin tui`.** The plan on screen, `a` to apply it. Applying drops out of
the alternate screen and runs the ordinary apply — same output, same colours —
which is also what lets sudo prompt at all: `sudo -v` inherits stdin, and
inside a raw-mode screen that prompt is invisible and the run just hangs.

Behind a default-on cargo feature, so `--no-default-features` still builds the
minimal binary. Costs about 90 KB gzipped (1.99 MB against 1.90).

**`Line::Section` became `Line::Step` and `Line::StepEnd`.** *Breaking for
library consumers.* The step index used to be baked into a formatted string, so
a progress display had to parse `[3/47]` back out of it — and nothing at all was
emitted when a step ended, which made a step that succeeded, one that failed and
one still running the same silence. There is now exactly one `Step` before each
step and one `StepEnd` after it, with `ok` false when it failed.

**The plan is serializable.** `Plan`, `Item`, `Action`, `Payload`,
`apply::{Report, Failure}` and `doctor::{Report, Drift}` derive `Serialize`,
which is what a UI needs and what `Facts`, `Config`, `State` and `Artifact`
already had.

## 0.4.2 — 2026-09-01

Found by running the smoke test across twelve distros instead of two. Fedora,
Rocky, Alma, Debian 12/13 and Ubuntu 22.04 all worked first time; these are
what did not.

**`Distro::Opensuse` was unreachable on every real openSUSE machine.** No
shipping openSUSE reports `ID=opensuse` — Tumbleweed is `opensuse-tumbleweed`
and Leap is `opensuse-leap` — so an exact match on the ID left the variant
dead, and `only: opensuse` and `match: { distro: opensuse }` were silently
never true. The family arm kept working via `ID_LIKE`, which is why it hid.

**`bedouin facts` needed the config to resolve.** A config with a package that
has no arm for this machine took `facts` down with it, on exactly the
unsupported box where it is the first thing you would reach for. It now runs
on the loaded document and the probe alone, as `env` already did.

**One value had two spellings.** `str_enum!` derived `Serialize` with
`rename_all`, which renames the *variant*, so `ArchLinux` went out as
`arch_linux` while the arm a config writes is `arch`. The JSON is what any UI
consumes, so the two must agree; serialization now goes through `as_str`,
making the divergence unrepresentable rather than merely fixed.

**dnf gained tests.** It had install, remove and `needs_root` recipes and no
test of any kind — unit or container. Fedora is now in the CI smoke matrix,
and the rhel-like family is covered at the fake-host layer including Fedora's
missing `ID_LIKE` and the Rocky/Alma derivatives.

## 0.4.1 — 2026-09-01

**A failed state write no longer discards the apply report.** `apply` flushed
state with `?`, so an I/O error on `state.json` returned `Err` and took the
report with it — at the one moment that knowledge matters most, since the
record of what just ran is exactly what was lost. The flush failure is now the
report's `failure`, with `completed` intact and `not_attempted` naming the
rest. A step that succeeded stays in `completed` even when recording it
failed: saying otherwise would send the reader looking for work already done.

## 0.4.0 — 2026-08-31

**Toolchain bin directories reach your shell.** The generated PATH file was
built only from `path:` entries declared on packages, so nothing a *toolchain*
installed was ever on your PATH. mise would install neovim, node and go; the
run could see them, because the step environment adds those directories; your
shell could not. Every manager and language bin directory now goes into the
file — mise's shims, `~/.cargo/bin`, brew's prefix — and `go` contributes
`~/go/bin`, which is where `go install` puts things and is not where the
toolchain itself lives.

**`script:` installs a thing no manager packages.**

```yaml
- name: tailscale
  only: linux
  script: |
    curl -fsSL https://tailscale.com/install.sh | sh
```

Use it instead of `from:`, never with it. Presence is the binary being on
PATH, so it runs once. Bedouin cannot uninstall what a script installed, so it
does not record itself as the owner: dropping the entry forgets it rather than
pretending it was cleaned up.

## 0.3.1 — 2026-08-31

**`brew` bootstraps on a fresh Linux box.** Homebrew's installer stops at the
first missing prerequisite, and on a fresh machine they are all missing — git
especially, which it needs to clone itself with. Having them in `packages:` did
not help, because the manager phase runs before the package phase. The Linux
bootstrap now installs `build-essential procps curl file git` first, plus
`unzip`, which is not on Homebrew's list but which casks need.

## 0.3.0 — 2026-08-31

**Referencing a manager declares it.** `installer: rustup` or `from: cargo`
now bootstraps that manager whether or not it appears in `package_managers:`.
Forgetting to list it meant a fresh machine ran `rustup toolchain install`
against a rustup nothing had installed. Only bootstrappable managers are
implied: apt and zypper come with the distro, and a package asking for a
missing one already errors by name.

**A language uses its own installer by default.** `rust` resolves to rustup
rather than mise — it is how Rust is meant to arrive, and what
`rustup component add` and toolchain pinning expect. mise remains the default
for languages that ship no first-party installer.

**`apply --skip`.** One failing step no longer strands the rest of a run:

```sh
bedouin apply --skip 1password-cli,caddy
bedouin apply --skip package/jq      # the id a failure prints works too
```

Skipped steps are named in the report, never silently dropped, and a failure
message now suggests the flag.

**Readable output.** A heading per step, dimmed command output, and coloured
sigils in the plan. Colour is decided once from whether stdout is a terminal,
`NO_COLOR`, and `TERM`, so pipes, CI logs and library runs get plain text.

## 0.2.1 — 2026-08-31

**`bedouin env` reports what the config actually reads.** Three defects, all
in one scanner:

- It searched every string for `env.`, so the rc file name `40-direnv.zsh`
  reported a variable called `zsh`. Matching is now confined to `{{ … }}` and
  `{% … %}`, and `{% raw %}` bodies and `{# … #}` comments are skipped.
- It never opened the files a `files:` entry points at, so
  `{{ env.GIT_USER_NAME }}` inside a template was invisible. Because the same
  function decides what the plan artifact freezes, **a plan reviewed with one
  value could apply with another, silently.** Templates are now scanned.
- Guardedness was a substring test for `default`, which called
  `{{ env.CONFIG_DIR ~ '/defaults.toml' }}` safe. It now requires a real
  `| default` filter whose fallback resolves, and accepts `| d(…)` and
  `is defined`.

`env['NAME']` is recognised as the same read as `env.NAME`; a `}}` inside a
string literal no longer truncates the expression; a `src:` that escapes the
config root is no longer read; and `apply -f` no longer plans against the live
config first, which had defeated the frozen environment in exactly the case it
exists for.

## 0.2.0 — 2026-08-31

`bedouin env` and `.env.bedouin`; `bedouin alias` and `bedouin completions`;
`repos:` for configuration that lives in a git repository, and `links:` for
symlinks bedouin owns; shell frameworks (`framework: oh-my-zsh`, with theme
and plugins written above the line that reads them).
