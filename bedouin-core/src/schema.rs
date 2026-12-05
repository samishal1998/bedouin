//! `bedouin.yaml` as parsed, and as resolved.
//!
//! Two shapes: [`RawConfig`] is what YAML deserializes into, with every
//! evaluatable leaf still a [`Value`]. [`Config`] is what the planner sees, and
//! it contains no conditionals at all -- that is what keeps arms out of the
//! diff, the DAG, and the state file.
//!
//! [`resolve`] is the bridge, and its internal order is load-bearing:
//! **prune `only:`, then select arms, then render.**

use crate::facts::{Facts, Manager, Shell};
use crate::render::{self, Context, RenderError};
use crate::target::Vocabulary;
use crate::value::{validate_arms, OneOrMany, SelectError, Tmpl, Value, Winner};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ------------------------------------------------------------------- errors

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// `file:line:col` where known.
    pub at: Option<String>,
    /// The item being resolved, e.g. `packages[2] "zellij"`.
    pub item: Option<String>,
    pub message: String,
}

impl ConfigError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            at: None,
            item: None,
            message: message.into(),
        }
    }

    pub fn in_item(mut self, item: impl Into<String>) -> Self {
        self.item = Some(item.into());
        self
    }

    pub fn at(mut self, at: impl Into<String>) -> Self {
        self.at = Some(at.into());
        self
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(at) = &self.at {
            write!(f, "{at}: ")?;
        }
        if let Some(item) = &self.item {
            write!(f, "{item}: ")?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

pub type Result<T> = std::result::Result<T, ConfigError>;

// ---------------------------------------------------------------- raw shapes

type Val = Value<Tmpl>;
type ValList = Value<OneOrMany<Tmpl>>;

/// `bedouin.yaml` as written.
///
/// Unknown keys are refused. A config tool that silently ignores a misspelled
/// key silently does the wrong thing.
//
// ponytail: serde's derived unknown-field error already lists the expected
// keys, which is most of the value. A hand-rolled check would add a
// did-you-mean; do it when the derived message actually grates.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawConfig {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub includes: Vec<String>,
    /// Scripts that run at the run's own edges. Same trust as `script:` --
    /// this is the user's config running on the user's machine.
    #[serde(default)]
    pub hooks: Option<RawHooks>,
    /// The shell being configured. Not evaluatable, and not a fact: on a fresh
    /// box Bedouin is usually installing the shell it configures, so the
    /// detected one is the wrong answer.
    #[serde(default)]
    pub shell: Option<RawShell>,
    #[serde(default)]
    pub vars: BTreeMap<String, Val>,
    /// Shell aliases that belong to no package.
    #[serde(default)]
    pub aliases: BTreeMap<String, Val>,
    #[serde(default)]
    pub targets: Vec<crate::target::Target>,
    #[serde(default)]
    pub package_managers: Option<ValList>,
    #[serde(default)]
    pub languages: Vec<RawLanguage>,
    #[serde(default)]
    pub packages: Vec<RawPackage>,
    #[serde(default)]
    pub files: Vec<RawFile>,
    /// Configuration that lives in a git repository -- a neovim config is a
    /// directory with its own history, and templating it would be absurd.
    #[serde(default)]
    pub repos: Vec<RawRepo>,
    /// Symlinks Bedouin owns. How oh-my-tmux installs, and how a config that
    /// lives in a subdirectory of a repository gets into place.
    #[serde(default)]
    pub links: Vec<RawLink>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawLink {
    /// What the link points at. Need not exist yet -- a link into a repo a
    /// later step clones is normal.
    pub src: Val,
    /// Where the link itself lives. This is the thing Bedouin creates.
    pub dest: Val,
    #[serde(default)]
    pub only: Option<OneOrMany<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawRepo {
    pub url: Val,
    pub dest: Val,
    /// A branch or tag. Defaults to whatever the remote's HEAD is.
    #[serde(default)]
    pub r#ref: Option<Val>,
    /// One directory of the repository, exported to `dest` with its contents
    /// at the root. The clone itself lives in bedouin's store; `dest` holds a
    /// snapshot bedouin owns, refreshed by `sync`.
    #[serde(default)]
    pub subdir: Option<Val>,
    /// A repository you work in, not just read: `bedouin sync` commits what
    /// changed in it and pushes, the way it does the config repository.
    #[serde(default)]
    pub push: bool,
    #[serde(default)]
    pub only: Option<OneOrMany<String>>,
}

/// The run's own edges, scriptable. `before_apply` failing stops the run
/// before the first step; a failing `before_step` or `after_step` stops it
/// there, the same way a failing step does. `on_failure` and `after_apply`
/// only observe.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawHooks {
    #[serde(default)]
    pub before_apply: Option<Val>,
    #[serde(default)]
    pub after_apply: Option<Val>,
    #[serde(default)]
    pub before_step: Option<Val>,
    #[serde(default)]
    pub after_step: Option<Val>,
    #[serde(default)]
    pub on_failure: Option<Val>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hooks {
    pub before_apply: Option<String>,
    pub after_apply: Option<String>,
    pub before_step: Option<String>,
    pub after_step: Option<String>,
    pub on_failure: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawPackage {
    /// Not evaluatable: this is the state-file identity. A name that varies by
    /// machine is an identity that varies by machine, and uninstall stops
    /// working.
    pub name: String,
    /// Optional only because `script:` is the other way to install. Exactly
    /// one of the two.
    #[serde(default)]
    pub from: Option<ValList>,
    /// A shell script that installs this, for a thing no manager packages --
    /// tailscale's installer registers a repository and starts a daemon, and
    /// neither is a `brew install`. Bedouin cannot uninstall what a script
    /// installed, so it never claims to own it.
    #[serde(default)]
    pub script: Option<Val>,
    #[serde(default)]
    pub version: Option<Val>,
    /// Membership, not value. Arms choose *between* values; they cannot make an
    /// item not exist, and without this one config cannot cover Ubuntu and
    /// macOS -- which is the product premise.
    #[serde(default)]
    pub only: Option<OneOrMany<String>>,
    /// Explicit DAG edges for build prerequisites the engine cannot infer.
    /// Nothing in `from: cargo` says the package needs a C toolchain.
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub path: Option<ValList>,
    #[serde(default)]
    pub rc: Vec<RawRcBlock>,
    /// Aliases scoped to this package: they live in its rc block, so dropping
    /// the package removes them through machinery that already converges.
    #[serde(default)]
    pub aliases: BTreeMap<String, Val>,
    #[serde(default)]
    pub completions: Option<RawCompletions>,
}

/// `shell: zsh`, or a block. Hand-written rather than `#[serde(untagged)]`,
/// for the same reason `Value<T>` is: untagged enums say "data did not match
/// any variant", and a config tool's errors are its user interface.
#[derive(Debug, Clone, Default)]
pub struct RawShell {
    pub name: Option<String>,
    pub framework: Option<String>,
    pub theme: Option<String>,
    pub plugins: Vec<String>,
}

impl<'de> serde::Deserialize<'de> for RawShell {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Block {
            name: Option<String>,
            framework: Option<String>,
            theme: Option<String>,
            #[serde(default)]
            plugins: Vec<String>,
        }
        let v = serde_yaml_ng::Value::deserialize(d)?;
        match v {
            serde_yaml_ng::Value::String(name) => Ok(RawShell {
                name: Some(name),
                ..Default::default()
            }),
            serde_yaml_ng::Value::Mapping(_) => {
                let b = Block::deserialize(v).map_err(serde::de::Error::custom)?;
                Ok(RawShell {
                    name: b.name,
                    framework: b.framework,
                    theme: b.theme,
                    plugins: b.plugins,
                })
            }
            _ => Err(serde::de::Error::custom(
                "`shell:` is a shell name, or a block with `name:` and optionally \
                 `framework:`, `theme:` and `plugins:`",
            )),
        }
    }
}

/// What a shell framework asks for, once resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Framework {
    pub kind: String,
    pub theme: Option<String>,
    pub plugins: Vec<String>,
}

/// `completions: { generate: [...] }`, or `completions: false`.
#[derive(Debug, Clone)]
pub enum RawCompletions {
    /// argv, run at apply time after this package is installed. Its stdout is
    /// written to the shell's completions directory and never evaluated.
    Generate(ValList),
    /// Do not look for a generator. Detection asks the tool's `--help`, and a
    /// tool where that is unwelcome, or whose generator is wrong, needs a way
    /// to be left alone.
    Off,
}

impl<'de> serde::Deserialize<'de> for RawCompletions {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Block {
            generate: ValList,
        }
        let v = serde_yaml_ng::Value::deserialize(d)?;
        match v {
            serde_yaml_ng::Value::Bool(false) => Ok(RawCompletions::Off),
            serde_yaml_ng::Value::Mapping(_) => Block::deserialize(v)
                .map(|b| RawCompletions::Generate(b.generate))
                .map_err(serde::de::Error::custom),
            _ => Err(serde::de::Error::custom(
                "`completions:` is `{ generate: [command, ...] }`, or `false` to stop \
                 bedouin looking for a generator. Leave it out to let it look",
            )),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawRcBlock {
    pub file: Val,
    pub content: Val,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawLanguage {
    pub name: String,
    #[serde(default)]
    pub version: Option<Val>,
    #[serde(default)]
    pub installer: Option<Val>,
    /// Other places to download from, tried in order when the default fails.
    #[serde(default)]
    pub mirrors: Option<ValList>,
    #[serde(default)]
    pub only: Option<OneOrMany<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawFile {
    pub src: Val,
    pub dest: Val,
    #[serde(default)]
    pub mode: Option<Val>,
    #[serde(default)]
    pub only: Option<OneOrMany<String>>,
}

// ----------------------------------------------------------- resolved shapes

/// Which arm won for each conditional field. Nearly free to record, and it is
/// what lets `doctor` say "this resolved differently than last apply" -- the
/// failure a conditional config otherwise makes invisible.
pub type Provenance = BTreeMap<String, Winner>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub from: Vec<Manager>,
    /// Set instead of `from`. See `RawPackage::script`.
    pub script: Option<String>,
    pub version: Option<String>,
    pub needs: Vec<String>,
    pub path: Vec<String>,
    pub rc: Vec<RcBlock>,
    pub aliases: BTreeMap<String, String>,
    pub completions: Option<Vec<String>>,
    /// `completions: false`: never detect a generator for this one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub completions_off: bool,
    pub resolved_from: Provenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RcBlock {
    pub file: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Language {
    pub name: String,
    pub version: Option<String>,
    pub installer: Option<Manager>,
    pub mirrors: Vec<String>,
    pub resolved_from: Provenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub src: String,
    pub dest: String,
    pub resolved_from: Provenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    pub url: String,
    pub dest: String,
    pub r#ref: Option<String>,
    pub subdir: Option<String>,
    #[serde(default)]
    pub push: bool,
    pub resolved_from: Provenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSpec {
    pub src: String,
    pub dest: String,
    pub mode: Option<String>,
    pub resolved_from: Provenance,
}

/// The planner's input. Contains no conditionals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub shell: Shell,
    /// Absent in plan artifacts written before hooks existed.
    #[serde(default)]
    pub hooks: Hooks,
    pub framework: Option<Framework>,
    pub vars: BTreeMap<String, String>,
    pub aliases: BTreeMap<String, String>,
    pub package_managers: Vec<Manager>,
    pub languages: Vec<Language>,
    pub packages: Vec<Package>,
    pub files: Vec<FileSpec>,
    pub repos: Vec<Repo>,
    pub links: Vec<Link>,
    /// Items dropped by `only:`, for `plan -v`.
    pub pruned: Vec<String>,
}

// -------------------------------------------------------------------- resolve

struct Resolver<'a> {
    vocab: &'a Vocabulary,
    facts: &'a Facts,
    vars: BTreeMap<String, String>,
}

impl Resolver<'_> {
    fn ctx(&self) -> Context<'_> {
        Context {
            facts: self.facts,
            vars: &self.vars,
        }
    }

    /// Select then render, recording which arm won.
    fn one(&self, v: &Val, field: &str, prov: &mut Provenance) -> Result<String> {
        validate_arms(v, self.vocab).map_err(|e| ConfigError::new(e.to_string()))?;
        let (payload, winner) = v
            .select(self.vocab, self.facts)
            .map_err(|e| self.select_err(e, field))?;
        prov.insert(field.to_string(), winner);
        render::render(payload, &self.ctx()).map_err(Self::render_err)
    }

    fn many(&self, v: &ValList, field: &str, prov: &mut Provenance) -> Result<Vec<String>> {
        validate_arms(v, self.vocab).map_err(|e| ConfigError::new(e.to_string()))?;
        let (payload, winner) = v
            .select(self.vocab, self.facts)
            .map_err(|e| self.select_err(e, field))?;
        prov.insert(field.to_string(), winner);
        payload
            .iter()
            .map(|t| render::render(t, &self.ctx()).map_err(Self::render_err))
            .collect()
    }

    fn select_err(&self, e: SelectError, field: &str) -> ConfigError {
        ConfigError::new(format!("`{field}`: {e}"))
    }

    fn render_err(e: RenderError) -> ConfigError {
        ConfigError::new(e.to_string())
    }

    fn managers(&self, names: &[String], field: &str) -> Result<Vec<Manager>> {
        names
            .iter()
            .map(|n| {
                Manager::parse(n).ok_or_else(|| {
                    let known: Vec<_> = Manager::ALL.iter().map(|m| m.as_str()).collect();
                    ConfigError::new(format!(
                        "`{field}`: unknown package manager `{n}`\n  known: {}",
                        known.join(", ")
                    ))
                })
            })
            .collect()
    }
}

/// Does this item exist on this machine?
///
/// Evaluated first, before any of the item's other fields are touched. Without
/// that ordering the key does not work: `only: [ubuntu, opensuse]` on an entry
/// whose `from:` is `{ubuntu: apt, opensuse: zypper}` would still trip the
/// no-default error on macOS, and nothing would be fixed.
fn keeps(only: &Option<OneOrMany<String>>, vocab: &Vocabulary, facts: &Facts) -> Result<bool> {
    let Some(names) = only else { return Ok(true) };
    if names.is_empty() {
        return Err(ConfigError::new(
            "`only: []` names no machine, so the item would never exist anywhere. \
             Drop the item, or name the arms it applies to",
        ));
    }
    let mut any = false;
    for name in names.iter() {
        if !vocab.is_known(name) {
            let s = crate::arm::suggest(name, vocab.all_names());
            let tail = if s.is_empty() {
                String::new()
            } else {
                format!("\n  did you mean: {}?", s.join(", "))
            };
            return Err(ConfigError::new(format!(
                "`only:` names an unknown arm `{name}`{tail}"
            )));
        }
        any |= vocab.matches(name, facts);
    }
    Ok(any)
}

/// Reduce a parsed config to a concrete one for this machine.
pub fn resolve(raw: &RawConfig, vocab: &Vocabulary, facts: &Facts) -> Result<Config> {
    if raw.version != 0 {
        return Err(ConfigError::new(format!(
            "unsupported `version: {}`; this build understands schema version 0",
            raw.version
        )));
    }

    // Variables first: everything else may reference them, and they may not
    // reference each other.
    let mut vars = BTreeMap::new();
    for (k, v) in &raw.vars {
        let mut prov = Provenance::new();
        validate_arms(v, vocab).map_err(|e| ConfigError::new(e.to_string()))?;
        let (payload, w) = v
            .select(vocab, facts)
            .map_err(|e| ConfigError::new(format!("`vars.{k}`: {e}")))?;
        prov.insert(k.clone(), w);
        vars.insert(
            k.clone(),
            render::render_var(payload, facts).map_err(|e| ConfigError::new(e.to_string()))?,
        );
    }

    // Active targets' vars fold in per key, first-declared winning, and
    // override the base block. Per key rather than wholesale, so a target that
    // sets only `editor` does not drop another target's unrelated `proxy`.
    let mut from_targets: BTreeMap<String, String> = BTreeMap::new();
    for t in vocab.declared() {
        if !t.r#match.matches(facts) {
            continue;
        }
        for (k, v) in &t.vars {
            if from_targets.contains_key(k) {
                continue;
            }
            // Every other evaluatable leaf validates before selecting. Skipping
            // it here made the same arm pair a hard error in the base `vars:`
            // block and a silent fallthrough to `default:` inside a target.
            validate_arms(v, vocab)
                .map_err(|e| ConfigError::new(format!("target `{}` var `{k}`: {e}", t.name)))?;
            let (payload, _) = v
                .select(vocab, facts)
                .map_err(|e| ConfigError::new(format!("target `{}` var `{k}`: {e}", t.name)))?;
            from_targets.insert(
                k.clone(),
                render::render_var(payload, facts).map_err(|e| ConfigError::new(e.to_string()))?,
            );
        }
    }
    vars.extend(from_targets);

    let r = Resolver { vocab, facts, vars };
    let mut pruned = Vec::new();

    let package_managers = match &raw.package_managers {
        None => Vec::new(),
        Some(v) => {
            let mut prov = Provenance::new();
            let names = r.many(v, "package_managers", &mut prov)?;
            let declared = r.managers(&names, "package_managers")?;
            // A manager that cannot exist on this OS is dropped rather than
            // planned. No applicability table is needed beyond `runs_on`: if
            // dropping leaves a package with no viable manager, the planner
            // already errors, naming the package and what it asked for.
            declared
                .into_iter()
                .filter(|m| {
                    let ok = m.runs_on(facts.os);
                    if !ok {
                        pruned.push(format!("manager/{m} (cannot run on {})", facts.os));
                    }
                    ok
                })
                .collect()
        }
    };

    let mut languages = Vec::new();
    for l in &raw.languages {
        if !keeps(&l.only, vocab, facts).map_err(|e| e.in_item(format!("language `{}`", l.name)))? {
            pruned.push(format!("language/{}", l.name));
            continue;
        }
        let item = format!("language `{}`", l.name);
        let mut prov = Provenance::new();
        let version = match &l.version {
            Some(v) => Some(
                r.one(v, "version", &mut prov)
                    .map_err(|e| e.in_item(&item))?,
            ),
            None => None,
        };
        let installer = match &l.installer {
            Some(v) => {
                let name = r
                    .one(v, "installer", &mut prov)
                    .map_err(|e| e.in_item(&item))?;
                let m = r
                    .managers(std::slice::from_ref(&name), "installer")
                    .map_err(|e| e.in_item(&item))?[0];
                // Only these two install toolchains. Accepting any known
                // manager would let `installer: apt` reach an executor path
                // that does not exist, and fail at apply rather than at parse.
                if !m.installs_toolchains() {
                    return Err(ConfigError::new(format!(
                        "`installer: {m}` is not a toolchain installer\n  supported: rustup, mise"
                    ))
                    .in_item(&item));
                }
                Some(m)
            }
            None => None,
        };
        let mirrors = match &l.mirrors {
            Some(v) => r
                .many(v, "mirrors", &mut prov)
                .map_err(|e| e.in_item(&item))?,
            None => Vec::new(),
        };
        // A mirror for a language bedouin cannot redirect would be accepted
        // and then never used, which looks exactly like a mirror that failed.
        if !mirrors.is_empty() {
            let who = installer.unwrap_or_else(|| crate::recipe::default_installer(&l.name));
            if crate::recipe::mirror_env(&l.name, who).is_none() {
                return Err(ConfigError::new(format!(
                    "`mirrors:` does not work for `{}` installed by {who}\n  \
                     bedouin can redirect: go and node (via mise), rust (via rustup)",
                    l.name
                ))
                .in_item(&item));
            }
        }
        languages.push(Language {
            name: l.name.clone(),
            version,
            installer,
            mirrors,
            resolved_from: prov,
        });
    }

    let mut packages = Vec::new();
    for p in &raw.packages {
        if !keeps(&p.only, vocab, facts).map_err(|e| e.in_item(format!("package `{}`", p.name)))? {
            pruned.push(format!("package/{}", p.name));
            continue;
        }
        let item = format!("package `{}`", p.name);
        let mut prov = Provenance::new();
        let script = match &p.script {
            Some(v) => Some(
                r.one(v, "script", &mut prov)
                    .map_err(|e| e.in_item(&item))?,
            ),
            None => None,
        };
        // Exactly one way in. Both would leave it ambiguous which a re-run
        // should use; neither leaves nothing to run.
        if script.is_some() && p.from.is_some() {
            return Err(ConfigError::new(
                "`from:` and `script:` are two ways to install the same thing\n  \
                 Keep whichever one this machine should use",
            )
            .in_item(&item));
        }
        let from = match (&p.from, &script) {
            (Some(f), _) => {
                let names = r.many(f, "from", &mut prov).map_err(|e| e.in_item(&item))?;
                r.managers(&names, "from").map_err(|e| e.in_item(&item))?
            }
            (None, Some(_)) => Vec::new(),
            (None, None) => {
                return Err(ConfigError::new(
                    "no `from:` and no `script:`, so there is nothing to install it with",
                )
                .in_item(&item))
            }
        };
        // rustup installs toolchains, not packages: `from: rustup` would have
        // run `rustup toolchain install`, ignoring the package name entirely
        // and reporting success.
        if let Some(bad) = from.iter().find(|m| !m.installs_packages()) {
            return Err(ConfigError::new(format!(
                "`from: {bad}` installs toolchains, not packages\n  For a Rust toolchain use `languages:`; for a crate use `from: cargo`"
            ))
            .in_item(&item));
        }
        let version = match &p.version {
            Some(v) => Some(
                r.one(v, "version", &mut prov)
                    .map_err(|e| e.in_item(&item))?,
            ),
            None => None,
        };
        // Refused here rather than dropped at install time. A manager that
        // cannot pin would otherwise install the current version and report
        // success, which is the worst way to answer.
        if version.is_some() {
            if let Some(bad) = from.iter().find(|m| !m.pins_versions()) {
                return Err(ConfigError::new(format!(
                    "`{bad}` cannot install a named version: its repositories carry \
                     only the current one\n  Drop `version:`, or install this package \
                     from a manager that pins"
                ))
                .in_item(&item));
            }
        }
        let path = match &p.path {
            Some(v) => r.many(v, "path", &mut prov).map_err(|e| e.in_item(&item))?,
            None => Vec::new(),
        };
        let mut rc = Vec::new();
        for (i, block) in p.rc.iter().enumerate() {
            let file = r
                .one(&block.file, &format!("rc[{i}].file"), &mut prov)
                .map_err(|e| e.in_item(&item))?;
            let content = r
                .one(&block.content, &format!("rc[{i}].content"), &mut prov)
                .map_err(|e| e.in_item(&item))?;
            rc.push(RcBlock { file, content });
        }
        let mut aliases = BTreeMap::new();
        for (k, v) in &p.aliases {
            aliases.insert(
                k.clone(),
                r.one(v, &format!("aliases.{k}"), &mut prov)
                    .map_err(|e| e.in_item(&item))?,
            );
        }
        let completions = match &p.completions {
            Some(RawCompletions::Generate(g)) => Some(
                r.many(g, "completions.generate", &mut prov)
                    .map_err(|e| e.in_item(&item))?,
            ),
            None | Some(RawCompletions::Off) => None,
        };
        if completions.as_ref().is_some_and(Vec::is_empty) {
            return Err(ConfigError::new(
                "`completions.generate` is empty, so there is no command to run",
            )
            .in_item(&item));
        }
        packages.push(Package {
            name: p.name.clone(),
            aliases,
            completions,
            completions_off: matches!(p.completions, Some(RawCompletions::Off)),
            from,
            script,
            version,
            needs: p.needs.clone(),
            path,
            rc,
            resolved_from: prov,
        });
    }

    let mut files = Vec::new();
    for f in &raw.files {
        let mut prov = Provenance::new();
        // `dest` is not known until it renders, so name the item by `src`.
        let item = format!("file `{}`", tmpl_hint(&f.src));
        if !keeps(&f.only, vocab, facts).map_err(|e| e.in_item(&item))? {
            pruned.push(format!("file/{}", tmpl_hint(&f.src)));
            continue;
        }
        let src = r
            .one(&f.src, "src", &mut prov)
            .map_err(|e| e.in_item(&item))?;
        let dest = r
            .one(&f.dest, "dest", &mut prov)
            .map_err(|e| e.in_item(&item))?;
        let mode = match &f.mode {
            Some(v) => Some(r.one(v, "mode", &mut prov).map_err(|e| e.in_item(&item))?),
            None => None,
        };
        files.push(FileSpec {
            src,
            dest,
            mode,
            resolved_from: prov,
        });
    }

    let mut repos = Vec::new();
    for repo in &raw.repos {
        let mut prov = Provenance::new();
        let item = format!("repo `{}`", tmpl_hint(&repo.url));
        if !keeps(&repo.only, vocab, facts).map_err(|e| e.in_item(&item))? {
            pruned.push(format!("repo/{}", tmpl_hint(&repo.url)));
            continue;
        }
        let url = r
            .one(&repo.url, "url", &mut prov)
            .map_err(|e| e.in_item(&item))?;
        let dest = r
            .one(&repo.dest, "dest", &mut prov)
            .map_err(|e| e.in_item(&item))?;
        let reference = match &repo.r#ref {
            Some(v) => Some(r.one(v, "ref", &mut prov).map_err(|e| e.in_item(&item))?),
            None => None,
        };
        let subdir = match &repo.subdir {
            Some(v) => Some(
                r.one(v, "subdir", &mut prov)
                    .map_err(|e| e.in_item(&item))?,
            ),
            None => None,
        };
        // A snapshot is wiped and re-exported on every sync; there is no
        // working tree in it to commit from.
        if repo.push && subdir.is_some() {
            return Err(ConfigError::new(
                "`push: true` and `subdir:` do not mix: a subdir is an exported snapshot with no history to push. Clone the whole repository and `links:` the part you need",
            )
            .in_item(&item));
        }
        repos.push(Repo {
            url,
            dest,
            r#ref: reference,
            subdir,
            push: repo.push,
            resolved_from: prov,
        });
    }

    let declared = raw.shell.as_ref();
    let mut links = Vec::new();
    for l in &raw.links {
        let mut prov = Provenance::new();
        let item = format!("link `{}`", tmpl_hint(&l.dest));
        if !keeps(&l.only, vocab, facts).map_err(|e| e.in_item(&item))? {
            pruned.push(format!("link/{}", tmpl_hint(&l.dest)));
            continue;
        }
        links.push(Link {
            src: r
                .one(&l.src, "src", &mut prov)
                .map_err(|e| e.in_item(&item))?,
            dest: r
                .one(&l.dest, "dest", &mut prov)
                .map_err(|e| e.in_item(&item))?,
            resolved_from: prov,
        });
    }

    let shell = match declared.and_then(|s| s.name.as_ref()) {
        None => facts.shell.name,
        Some(s) => Shell::parse(s).ok_or_else(|| {
            let known: Vec<_> = Shell::ALL
                .iter()
                .filter(|s| **s != Shell::Other)
                .map(|s| s.as_str())
                .collect();
            ConfigError::new(format!(
                "`shell: {s}` is not a shell Bedouin knows\n  known: {}",
                known.join(", ")
            ))
        })?,
    };

    let mut global_aliases = BTreeMap::new();
    for (k, v) in &raw.aliases {
        let mut prov = Provenance::new();
        global_aliases.insert(k.clone(), r.one(v, &format!("aliases.{k}"), &mut prov)?);
    }

    let framework = match declared.and_then(|s| s.framework.as_ref()) {
        None => None,
        Some(f) => {
            // oh-my-zsh on zsh, and nothing else yet. A half-working fish port
            // would be worse than saying so.
            if f != "oh-my-zsh" {
                return Err(ConfigError::new(format!(
                    "`framework: {f}` is not one Bedouin knows\n  supported: oh-my-zsh"
                )));
            }
            if shell != Shell::Zsh {
                return Err(ConfigError::new(format!(
                    "`framework: {f}` needs `shell: zsh`, but this config declares `{shell}`"
                )));
            }
            Some(Framework {
                kind: f.clone(),
                theme: declared.and_then(|s| s.theme.clone()),
                plugins: declared.map(|s| s.plugins.clone()).unwrap_or_default(),
            })
        }
    };
    if framework.is_none() {
        if let Some(s) = declared {
            if s.theme.is_some() || !s.plugins.is_empty() {
                return Err(ConfigError::new(
                    "`theme:` and `plugins:` need a `framework:` to read them",
                ));
            }
        }
    }

    let hooks = match &raw.hooks {
        None => Hooks::default(),
        Some(h) => {
            let mut prov = Provenance::new();
            let mut one = |v: &Option<Val>, key: &str| -> Result<Option<String>> {
                match v {
                    None => Ok(None),
                    Some(v) => Ok(Some(
                        r.one(v, key, &mut prov).map_err(|e| e.in_item("hooks"))?,
                    )),
                }
            };
            Hooks {
                before_apply: one(&h.before_apply, "before_apply")?,
                after_apply: one(&h.after_apply, "after_apply")?,
                before_step: one(&h.before_step, "before_step")?,
                after_step: one(&h.after_step, "after_step")?,
                on_failure: one(&h.on_failure, "on_failure")?,
            }
        }
    };

    Ok(Config {
        shell,
        hooks,
        framework,
        aliases: global_aliases,
        vars: r.vars,
        package_managers,
        languages,
        packages,
        files,
        repos,
        links,
        pruned,
    })
}

/// A readable stand-in for an unresolved value, used only in error text.
fn tmpl_hint(v: &Val) -> String {
    match v {
        Value::Const(t) => t.0.clone(),
        Value::ByTarget { arms, default } => arms
            .first()
            .map(|(_, t)| t.0.clone())
            .or_else(|| default.as_ref().map(|t| t.0.clone()))
            .unwrap_or_else(|| "?".into()),
    }
}
