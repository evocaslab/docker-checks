//! Rules of the build: cache mounts and pinned bases, in every stage.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

use regex::Regex;

use super::fix::{Change, Edit};
use super::runtime::shell_bodies;
use super::{Candidate, Rule};
use crate::parse::{Dockerfile, Instruction};
use crate::shell;
use crate::vars::{Vars, expand};

static DIGEST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^([^@$]+)@sha256:[0-9a-f]{64}$").ok());

/// What a stage hands on to the stages built from it.
#[derive(Debug, Clone, Default)]
struct Stage {
    vars: Vars,
    docker_clean_removed: bool,
}

/// A `--mount=type=cache`.
struct Mount {
    id: String,
    target: String,
    locked: bool,
    /// Where to add `sharing=`, when the mount does not say.
    sharing_at: Option<usize>,
    /// Where to add an id, and the text before it.
    id_at: Option<(usize, &'static str)>,
    /// The target as written holds a variable.
    variable: bool,
}

/// A tool whose dependency builds need a cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Cargo,
    Uv,
    Pnpm,
    Npm,
}

impl Tool {
    const fn name(self) -> &'static str {
        match self {
            Self::Cargo => "cargo",
            Self::Uv => "uv",
            Self::Pnpm => "pnpm",
            Self::Npm => "npm",
        }
    }

    /// The variables and command line flags that name the tool's cache dir.
    const fn cache_settings(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Self::Cargo => (&["CARGO_HOME", "CARGO_TARGET_DIR"], &["--target-dir"]),
            Self::Uv => (&["UV_CACHE_DIR"], &["--cache-dir"]),
            Self::Pnpm => (
                &["PNPM_STORE_DIR", "npm_config_store_dir"],
                &["--store-dir"],
            ),
            Self::Npm => (&["npm_config_cache", "NPM_CONFIG_CACHE"], &["--cache"]),
        }
    }

    /// True when the mount's id or target says it serves the tool, or it is the tool's configured dir.
    fn served_by(self, mount: &Mount, dirs: &[String]) -> bool {
        let text = format!("{} {}", mount.id, mount.target);
        let has_word = || {
            text.split(|c: char| !c.is_ascii_alphabetic())
                .any(|w| w == self.name())
        };
        let named = match self {
            Self::Cargo => text.contains("cargo") || text.contains("target"),
            Self::Pnpm => text.contains("pnpm"),
            Self::Uv | Self::Npm => has_word(),
        };
        named
            || dirs.iter().any(|dir| {
                mount
                    .target
                    .strip_prefix(dir.trim_end_matches('/'))
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
            })
    }
}

/// One program call of a `RUN`, without assignments and wrappers.
struct Call<'a> {
    program: &'a str,
    args: &'a [String],
}

/// Flags of cargo, uv, pnpm and npm that take the next word as their value.
const VALUE_FLAGS: &[&str] = &[
    "-C",
    "-F",
    "-Z",
    "--cache",
    "--cache-dir",
    "--color",
    "--config",
    "--cwd",
    "--dir",
    "--directory",
    "--filter",
    "--manifest-path",
    "--prefix",
    "--project",
    "--python",
    "--store-dir",
    "--target-dir",
];

impl Call<'_> {
    /// The words that are neither flags nor their values.
    fn positionals(&self) -> impl Iterator<Item = &str> {
        let mut skip = false;
        self.args.iter().map(String::as_str).filter(move |word| {
            if std::mem::take(&mut skip) {
                return false;
            }
            skip = VALUE_FLAGS.contains(word);
            !(word.starts_with('-') || word.starts_with('+'))
        })
    }

    /// The tool whose dependency build this call is.
    fn dependency_build(&self) -> Option<Tool> {
        let mut words = self.positionals();
        let verb = words.next()?;
        let global = || self.args.iter().any(|a| a == "-g" || a == "--global");
        match (self.program, verb) {
            ("cargo", "build" | "fetch") => Some(Tool::Cargo),
            ("cargo", "chef") => (words.next() == Some("cook")).then_some(Tool::Cargo),
            ("uv", "sync") => Some(Tool::Uv),
            ("pnpm", "install" | "i" | "fetch") => (!global()).then_some(Tool::Pnpm),
            ("npm", "ci") => Some(Tool::Npm),
            _ => None,
        }
    }

    /// The value of `flag`, as `--flag value` or `--flag=value`.
    fn flag_value(&self, flag: &str) -> Option<&str> {
        let mut words = self.args.iter();
        while let Some(word) = words.next() {
            if word == flag {
                return words.next().map(String::as_str);
            }
            if let Some(value) = word.strip_prefix(flag).and_then(|w| w.strip_prefix('=')) {
                return Some(value);
            }
        }
        None
    }
}

/// `NAME=value`.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then_some((name, value))
}

/// The short and long options of a wrapper that take the next word as their value.
fn wrapper_values(wrapper: &str) -> (&'static str, &'static [&'static str]) {
    match wrapper {
        "env" => ("uC", &["--unset", "--chdir"]),
        "sudo" => (
            "ugphCDRTrtU",
            &[
                "--user",
                "--group",
                "--prompt",
                "--host",
                "--chdir",
                "--chroot",
                "--close-from",
                "--command-timeout",
                "--role",
                "--type",
                "--other-user",
            ],
        ),
        "nice" => ("n", &["--adjustment"]),
        "exec" => ("a", &[]),
        "time" => ("of", &["--output", "--format"]),
        _ => ("", &[]),
    }
}

/// The words of a wrapper after its options.
fn after_options<'a>(wrapper: &str, mut words: &'a [String]) -> &'a [String] {
    let (short, long) = wrapper_values(wrapper);
    while let Some((first, rest)) = words.split_first() {
        if !first.starts_with('-') {
            break;
        }
        words = rest;
        if first == "--" {
            break;
        }
        let takes_next = if first.starts_with("--") {
            long.contains(&first.as_str())
        } else {
            // In a cluster (`-Eu`) the rest of the word is the value, if there is one.
            let mut letters = first.chars().skip(1);
            letters.any(|c| short.contains(c)) && letters.next().is_none()
        };
        if takes_next {
            words = words.get(1..).unwrap_or_default();
        }
    }
    words
}

/// The call of one command; assignments go into `vars`.
fn call<'a>(command: &'a [String], vars: &mut Vars) -> Option<Call<'a>> {
    let mut words = command;
    while let Some((first, rest)) = words.split_first() {
        if let Some((name, value)) = assignment(first) {
            let value = expand(value, vars);
            vars.insert(name.to_owned(), value);
        } else if !matches!(
            first.as_str(),
            "if" | "then"
                | "else"
                | "elif"
                | "while"
                | "until"
                | "do"
                | "!"
                | "env"
                | "exec"
                | "time"
                | "sudo"
                | "nice"
                | "export"
                | "corepack"
        ) {
            return Some(Call {
                program: first.rsplit('/').next().unwrap_or(first),
                args: rest,
            });
        } else {
            words = after_options(first, rest);
            continue;
        }
        words = rest;
    }
    None
}

/// The shell commands a `RUN` runs.
fn run_commands(instruction: &Instruction) -> Vec<Vec<String>> {
    let (_, args) = instruction.split_flags();
    if args.starts_with('[')
        && let Ok(mut words) = serde_json::from_str::<Vec<String>>(args)
    {
        let shell = words.first().is_some_and(|w| w.ends_with("sh"));
        return match words.get(1).map(String::as_str) {
            // `-c`, alone or with other short options (`-ec`, `-lc`, `-ce`).
            Some(flag)
                if shell
                    && words.len() > 2
                    && flag.starts_with('-')
                    && !flag.starts_with("--")
                    && flag.contains('c') =>
            {
                shell::commands(&words.swap_remove(2))
            }
            _ => vec![words],
        };
    }
    let mut commands = shell::commands(args);
    for body in shell_bodies(instruction) {
        commands.extend(shell::commands(body));
    }
    commands
}

fn cache_mounts(instruction: &Instruction, vars: &Vars) -> Vec<Mount> {
    let (flags, _) = instruction.split_flags();
    flags
        .iter()
        .filter_map(|flag| Some((*flag, flag.strip_prefix("--mount=")?)))
        .filter_map(|(flag, spec)| {
            let start = flag
                .as_ptr()
                .addr()
                .checked_sub(instruction.rest.as_ptr().addr())?;
            // Where the flag sits, to add options to it; a quoted value is left alone.
            let span = (!flag.contains(['"', '\'']))
                .then(|| instruction.span(start, flag.len()))
                .flatten();
            // Docker reads option keys in any case.
            let lower = flag.to_ascii_lowercase();
            let empty_id = lower
                .find(",id=,")
                .map(|at| at + 4)
                .or_else(|| lower.ends_with(",id=").then_some(flag.len()));
            let options: HashMap<String, &str> = spec
                // The whole value may be quoted, not only one option of it.
                .trim_matches(['"', '\''])
                .split(',')
                .filter_map(|part| part.split_once('='))
                .map(|(key, value)| (key.to_ascii_lowercase(), value.trim_matches(['"', '\''])))
                .collect();
            let is = |key: &str, want: &str| {
                options
                    .get(key)
                    .is_some_and(|v| v.eq_ignore_ascii_case(want))
            };
            let target = ["target", "dst", "destination"]
                .iter()
                .find_map(|key| options.get(*key))?;
            is("type", "cache").then(|| Mount {
                id: expand(options.get("id").copied().unwrap_or_default(), vars),
                target: expand(target, vars).trim_end_matches('/').to_owned(),
                locked: is("sharing", "locked"),
                sharing_at: span
                    .as_ref()
                    .filter(|_| !options.contains_key("sharing"))
                    .map(|span| span.end),
                id_at: span.as_ref().and_then(|span| match empty_id {
                    Some(at) => Some((span.start + at, "")),
                    None => (!options.contains_key("id")).then_some((span.end, ",id=")),
                }),
                variable: target.contains('$'),
            })
        })
        .collect()
}

/// What one `RUN` breaks; `stage` learns whether it removed `docker-clean`.
fn check_run(
    instruction: &Instruction,
    stage: &mut Stage,
    caches: &mut Caches,
) -> Vec<(Rule, String, Option<Edit>)> {
    let mut vars = stage.vars.clone();
    let commands = run_commands(instruction);
    let calls: Vec<Call<'_>> = commands.iter().filter_map(|c| call(c, &mut vars)).collect();
    let mounts = cache_mounts(instruction, &vars);
    for mount in &mounts {
        if mount.id.is_empty() || mount.id == mount.target {
            *caches.unnamed.entry(mount.target.clone()).or_default() += 1;
        } else {
            caches.ids.insert(mount.id.clone());
        }
    }
    let dirs = |tool: Tool| -> Vec<String> {
        let (names, flags) = tool.cache_settings();
        let from_vars = names.iter().filter_map(|name| vars.get(*name).cloned());
        let from_flags = calls.iter().flat_map(|call| {
            flags
                .iter()
                .filter_map(|flag| call.flag_value(flag))
                .map(|value| expand(value, &vars))
        });
        from_vars
            .chain(from_flags)
            .filter(|dir| dir.starts_with('/') && dir.len() > 1)
            .collect()
    };
    let mut found = Vec::new();
    let mut builds: Vec<Tool> = Vec::new();
    for tool in calls.iter().filter_map(Call::dependency_build) {
        if !builds.contains(&tool) {
            builds.push(tool);
        }
    }
    for tool in builds {
        let dirs = dirs(tool);
        if !mounts.iter().any(|mount| tool.served_by(mount, &dirs)) {
            let name = tool.name();
            found.push((
                Rule::CacheMount,
                format!("{name} dependency build without a {name} cache mount"),
                None,
            ));
        }
    }
    if calls.iter().any(|call| call.program == "cargo") {
        let mut targets: Vec<String> = vars.get("CARGO_TARGET_DIR").cloned().into_iter().collect();
        targets.extend(
            calls
                .iter()
                .filter_map(|call| call.flag_value("--target-dir"))
                .map(|value| expand(value, &vars)),
        );
        for mount in &mounts {
            let is_target = mount.target.rsplit('/').next() == Some("target")
                || mount.id.contains("target")
                || targets
                    .iter()
                    .any(|t| t.trim_end_matches('/') == mount.target);
            if is_target && !mount.locked {
                found.push((
                    Rule::TargetLocked,
                    format!("cargo target cache {} without sharing=locked", mount.target),
                    mount.sharing_at.map(|at| Edit {
                        at: at..at,
                        change: Change::Text(",sharing=locked".to_owned()),
                    }),
                ));
            }
            if is_target && mount.id.is_empty() {
                found.push((
                    Rule::TargetId,
                    format!("cargo target cache {} without an id", mount.target),
                    mount
                        .id_at
                        .filter(|_| !mount.variable)
                        .map(|(at, prefix)| Edit {
                            at: at..at,
                            change: Change::CacheId(prefix),
                        }),
                ));
            }
        }
    }
    stage.docker_clean_removed |= calls.iter().any(|call| {
        matches!(call.program, "rm" | "mv") && call.args.iter().any(|a| a.contains("docker-clean"))
    });
    if !stage.docker_clean_removed
        && mounts
            .iter()
            .any(|m| m.target.starts_with("/var/cache/apt"))
    {
        found.push((
            Rule::AptDockerClean,
            "apt cache mount while docker-clean is in place".to_owned(),
            None,
        ));
    }
    found
}

/// Record the variables of an `ENV` or `ARG` instruction. An `ARG` without a value takes the global default.
pub(super) fn set_vars(instruction: &Instruction, vars: &mut Vars, global: &Vars) {
    let words = shell::raw_words(&instruction.rest);
    let unquote = |value: &str, vars: &Vars| expand(value.trim_matches(['"', '\'']), vars);
    let legacy_env =
        instruction.keyword == "ENV" && words.first().is_some_and(|w| !w.contains('='));
    if legacy_env {
        if let Some((name, value)) = instruction.rest.split_once(char::is_whitespace) {
            let value = unquote(value.trim(), vars);
            vars.insert(name.to_owned(), value);
        }
        return;
    }
    for word in words {
        if let Some((name, value)) = word.split_once('=') {
            let value = unquote(value, vars);
            vars.insert(name.to_owned(), value);
        } else if let Some(value) = global.get(word) {
            vars.insert(word.to_owned(), value.clone());
        }
    }
}

/// The external image a `COPY` takes files from. A plain word that is no stage may be a build context, so it is not one.
fn copied_image<'a>(
    instruction: &'a Instruction,
    stages: &HashMap<String, usize>,
) -> Option<&'a str> {
    let (flags, _) = instruction.split_flags();
    let from = flags.iter().find_map(|flag| flag.strip_prefix("--from="))?;
    let image = from.trim_matches(['"', '\'']);
    (image.contains(['/', ':', '@']) && !stages.contains_key(&image.to_ascii_lowercase()))
        .then_some(image)
}

/// True for `name:tag@sha256:<64 hex>`.
fn is_pinned(image: &str) -> bool {
    DIGEST
        .as_ref()
        .and_then(|re| re.captures(image))
        .and_then(|found| found.get(1))
        .is_some_and(|name| {
            name.as_str()
                .rsplit('/')
                .next()
                .is_some_and(|last| last.contains(':'))
        })
}

/// The cache mounts of a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Caches {
    /// The ids in use.
    pub ids: BTreeSet<String>,
    /// How many mounts of each target have no name of their own.
    unnamed: BTreeMap<String, usize>,
    /// An `ONBUILD` mounts a cache.
    onbuild: bool,
}

/// Drop each proposed id that would not keep the caches as they are used now: an `ONBUILD` cache, several target
/// dirs without a name, or a mount of the same target that would keep the old cache.
fn keep_honest(caches: &Caches, found: &mut [Candidate]) {
    let target = |detail: &str| {
        detail
            .strip_prefix("cargo target cache ")
            .and_then(|d| d.strip_suffix(" without an id"))
            .map(str::to_owned)
    };
    let mut targets: BTreeMap<String, usize> = BTreeMap::new();
    for (_, rule, detail, _) in found.iter() {
        if *rule == Rule::TargetId
            && let Some(target) = target(detail)
        {
            *targets.entry(target).or_default() += 1;
        }
    }
    let honest = !caches.onbuild
        && targets.len() == 1
        && targets
            .iter()
            .all(|(target, count)| caches.unnamed.get(target) == Some(count));
    if !honest {
        for (_, rule, _, edit) in found {
            if *rule == Rule::TargetId {
                *edit = None;
            }
        }
    }
}

pub(super) fn check(file: &Dockerfile, caches: &mut Caches) -> Vec<Candidate> {
    let mut global = Vars::new();
    let mut named: HashMap<String, usize> = HashMap::new();
    let mut stages: Vec<Stage> = Vec::new();
    let mut found = Vec::new();
    for (index, instruction) in file.instructions.iter().enumerate() {
        match instruction.keyword.as_str() {
            "ARG" if stages.is_empty() => {
                let known = global.clone();
                set_vars(instruction, &mut global, &known);
            }
            "FROM" => {
                let (_, args) = instruction.split_flags();
                let mut words = args.split_whitespace();
                let image = expand(words.next().unwrap_or_default(), &global);
                let parent = named.get(&image.to_ascii_lowercase()).copied();
                if parent.is_none() && image != "scratch" && !is_pinned(&image) {
                    found.push((
                        index,
                        Rule::BasePin,
                        format!("base image {image} is not pinned by tag and digest"),
                        None,
                    ));
                }
                let stage = parent
                    .and_then(|i| stages.get(i).cloned())
                    .unwrap_or_default();
                if words.next().is_some_and(|w| w.eq_ignore_ascii_case("as"))
                    && let Some(name) = words.next()
                {
                    named.insert(name.to_ascii_lowercase(), stages.len());
                }
                stages.push(stage);
            }
            "ENV" | "ARG" => {
                if let Some(stage) = stages.last_mut() {
                    set_vars(instruction, &mut stage.vars, &global);
                }
            }
            "RUN" => {
                if let Some(stage) = stages.last_mut() {
                    let broken = check_run(instruction, stage, caches);
                    found.extend(
                        broken
                            .into_iter()
                            .map(|(rule, detail, edit)| (index, rule, detail, edit)),
                    );
                }
            }
            "COPY" => {
                if let Some(image) = copied_image(instruction, &named)
                    && !is_pinned(image)
                {
                    found.push((
                        index,
                        Rule::BasePin,
                        format!("COPY --from={image} is not pinned by tag and digest"),
                        None,
                    ));
                }
            }
            // A later build may mount the same cache; its id cannot be changed from here.
            "ONBUILD" => {
                caches.onbuild |= instruction.rest.to_ascii_lowercase().contains("type=cache");
            }
            _ => {}
        }
    }
    keep_honest(caches, &mut found);
    found
}
