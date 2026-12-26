//! `docker-checks compose`: ask `docker compose config` for the merged model of each combination of files, run the
//! rules on it, and place each finding in a source file.
//!
//! Compose never interpolates here, resolves no `env_file` and gets no project `.env` (it still reads the one of
//! an included project). Nothing it writes is printed: what it says is only looked at to pick a fixed message.
//! It fetches no remote file, and it is killed with its whole process group after a time limit.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use anyhow::bail;
use docker_checks_core::compose::{
    ADVICE, CONFIG, Found, LIMITS, MODEL_RULES, Model, OBSOLETE, Options, Place, Source,
    WHOLE_SERVICE, check,
};
use docker_checks_core::entry;
use docker_checks_core::policy::{Policy, Usage};

use crate::external::Tool;
use crate::findings::{FileResult, Item, Kind};
use crate::fix::Change;

/// Files that Compose takes by itself, the first that is there.
const BASES: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];

/// Files checked together.
pub struct Combination {
    files: Vec<PathBuf>,
    /// The profiles that are on; `None` checks with none and with all.
    profiles: Option<Vec<String>>,
    /// Its position in the config, which names it: so its files are meant to stand together.
    declared: Option<usize>,
}

/// A path as it may be printed: a URL without its user, query and fragment.
fn shown(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let Some((scheme, rest)) = text.split_once("://") else {
        return path.to_owned();
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, tail) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = authority.rsplit('@').next().unwrap_or_default();
    PathBuf::from(format!("{scheme}://{host}{tail}"))
}

impl Combination {
    /// What a message calls it. Nothing from the config or from `--profile` is repeated.
    fn name(&self) -> String {
        if let Some(position) = self.declared {
            return format!("combination {position} of `rules.compose-config`");
        }
        let files = self
            .files
            .iter()
            .map(|f| format!("-f {}", shown(f).display()))
            .collect::<Vec<_>>()
            .join(" ");
        let profiles = if self.profiles.is_some() {
            " with the named profiles"
        } else {
            ""
        };
        format!("`{files}`{profiles}")
    }

    /// The command that shows why it does not parse.
    fn command(&self) -> String {
        if self.declared.is_some() {
            return "`docker compose config --no-interpolate` with its files".to_owned();
        }
        let files = self
            .files
            .iter()
            .map(|f| format!("-f {}", shown(f).display()))
            .collect::<Vec<_>>()
            .join(" ");
        format!("`docker compose {files} config --no-interpolate`")
    }
}

/// `-f a -f b --profile p`, the entry at `position` of the option `combinations`.
fn declared(position: usize, text: &str) -> anyhow::Result<Combination> {
    let (mut files, mut profiles) = (Vec::new(), Vec::new());
    let mut words = text.split_whitespace();
    while let Some(flag) = words.next() {
        match (flag, words.next()) {
            ("-f", Some(file)) => files.push(PathBuf::from(file)),
            ("--profile", Some(profile)) => profiles.push(profile.to_owned()),
            _ => bail!(
                "combination {position} of `rules.compose-config`: write it as `-f FILE... [--profile NAME]...`"
            ),
        }
    }
    if files.is_empty() {
        bail!("combination {position} of `rules.compose-config` names no file");
    }
    Ok(Combination {
        files,
        profiles: Some(profiles),
        declared: Some(position),
    })
}

/// The base file and its override in this directory, as `docker compose` finds them.
fn defaults() -> Vec<PathBuf> {
    let Some(base) = BASES.iter().find(|name| Path::new(name).is_file()) else {
        return Vec::new();
    };
    let stem = base.split('.').next().unwrap_or_default();
    let over = ["yaml", "yml"]
        .iter()
        .map(|extension| format!("{stem}.override.{extension}"))
        .find(|name| Path::new(name).is_file());
    std::iter::once((*base).to_owned())
        .chain(over)
        .map(PathBuf::from)
        .collect()
}

/// The named files as one combination, else the declared ones, else what Compose would take.
pub fn combinations(
    files: Vec<PathBuf>,
    profiles: Vec<String>,
    policy: &Policy,
) -> anyhow::Result<Vec<Combination>> {
    let named = policy.option(CONFIG, "combinations");
    if files.is_empty() && profiles.is_empty() && !named.is_empty() {
        return named
            .iter()
            .enumerate()
            .map(|(index, text)| declared(index + 1, text))
            .collect();
    }
    let files = if files.is_empty() { defaults() } else { files };
    if files.is_empty() {
        bail!("no Compose file in this directory; name one");
    }
    let profiles = (!profiles.is_empty()).then_some(profiles);
    Ok(vec![Combination {
        files,
        profiles,
        declared: None,
    }])
}

/// What Compose said about one combination.
enum Answer {
    Model(Model),
    /// It does not parse.
    Broken,
    /// Compose could not be asked, or could not answer.
    Unavailable(String),
}

/// Runs its arguments, and kills its whole process group once its input closes: on the time limit, and when this
/// process ends in any way.
const GUARD: &str = r#"exec 3<&0
( read -r _ <&3; kill -KILL 0 ) >/dev/null 2>&1 &
"$@" </dev/null 3<&-
status=$?
kill "$!" 2>/dev/null
exit "$status""#;

/// The output of `command`, run as its own process group; `None` when the limit passed.
fn within(mut command: Command, limit: Duration) -> io::Result<Option<Output>> {
    let mut child = command
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let lifeline = child.stdin.take();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(child.wait_with_output()));
    match receive.recv_timeout(limit) {
        Ok(output) => output.map(Some),
        Err(RecvTimeoutError::Timeout) => {
            drop(lifeline);
            // Waits for the group to be gone.
            drop(receive.recv());
            Ok(None)
        }
        Err(RecvTimeoutError::Disconnected) => Err(io::Error::other("the wait for it failed")),
    }
}

/// Why a failed run gave no model. `said` is Compose's own text: it may quote secrets, so it is never passed on.
fn failure(code: Option<i32>, said: &str) -> Answer {
    let unavailable = |why: &str| Answer::Unavailable(why.to_owned());
    let too_old = [
        "unknown flag",
        "unknown shorthand",
        "unknown command",
        "is not a docker command",
    ];
    if code == Some(127) {
        unavailable("docker is not installed")
    } else if said.contains("remote resource is disabled") {
        unavailable("it includes or extends a remote file, which is not fetched")
    } else if said.contains('$') && said.contains("no such file") {
        unavailable("a path with a variable cannot be followed without interpolation")
    } else if said.trim().is_empty() || too_old.iter().any(|sign| said.contains(sign)) {
        unavailable("`docker compose config` is missing or too old")
    } else {
        Answer::Broken
    }
}

fn ask(files: &[PathBuf], limit: Duration) -> Answer {
    let mut command = Command::new("/bin/sh");
    // `/dev/null` keeps the project's `.env` unread.
    command.args([
        "-c",
        GUARD,
        "sh",
        "docker",
        "compose",
        "--env-file",
        "/dev/null",
    ]);
    for file in files {
        command.arg("-f");
        // `-` means standard input.
        if file.as_os_str() == "-" {
            command.arg(Path::new(".").join(file));
        } else {
            command.arg(file);
        }
    }
    command.args([
        "--profile",
        "*",
        "config",
        "--format",
        "json",
        "--no-interpolate",
        "--no-env-resolution",
    ]);
    for variable in ["COMPOSE_FILE", "COMPOSE_PROFILES", "COMPOSE_ENV_FILES"] {
        command.env_remove(variable);
    }
    // No network: a remote `include` or `extends` is refused.
    for variable in [
        "COMPOSE_EXPERIMENTAL_GIT_REMOTE",
        "COMPOSE_EXPERIMENTAL_OCI_REMOTE",
    ] {
        command.env(variable, "false");
    }
    let output = match within(command, limit) {
        Ok(Some(output)) => output,
        Ok(None) => {
            return Answer::Unavailable(format!(
                "`docker compose config` did not answer in {} s",
                limit.as_secs()
            ));
        }
        Err(error) => return Answer::Unavailable(format!("docker could not run: {error}")),
    };
    if output.status.success() {
        return Model::parse(&output.stdout).map_or_else(
            || Answer::Unavailable("`docker compose config` gave no usable output".to_owned()),
            Answer::Model,
        );
    }
    failure(
        output.status.code(),
        &String::from_utf8_lossy(&output.stderr),
    )
}

/// The text of a regular file: reading a pipe would never end.
pub fn regular(path: &Path) -> io::Result<String> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    std::fs::read_to_string(path)
}

const NOT_COMPOSE: &str = "no `services` and no `include`: not read as a Compose file";

/// Whether any of the files looks like a Compose file. One that cannot be read is left to Compose.
fn is_compose(files: &[PathBuf]) -> bool {
    files
        .iter()
        .any(|path| regular(path).map_or(true, |text| Source::read(&text).is_compose()))
}

/// A source file of any combination and what was found in it.
struct File {
    path: PathBuf,
    source: Result<(Source, String), String>,
    items: Vec<Item>,
    unknown: BTreeMap<&'static str, String>,
}

impl File {
    fn read(path: &Path) -> Self {
        let source = regular(path)
            .map(|text| (Source::read(&text), text))
            .map_err(|e| e.to_string());
        Self {
            path: path.to_owned(),
            source,
            items: Vec::new(),
            unknown: BTreeMap::new(),
        }
    }

    fn lines(&self) -> Option<&Source> {
        self.source.as_ref().ok().map(|(source, _)| source)
    }

    fn add(&mut self, rule: &str, line: Option<usize>, detail: String) {
        let same = |i: &Item| i.rule == rule && i.line == line && i.detail == detail;
        if !self.items.iter().any(same) {
            let mut item = Item::own(rule, line, detail);
            item.error = !ADVICE.contains(&rule);
            self.items.push(item);
        }
    }
}

/// The files of one combination, in its order.
struct Members<'a> {
    files: &'a mut Vec<File>,
    at: Vec<usize>,
}

impl Members<'_> {
    /// The file and line of a finding: a service where it is first declared, a key where it is last declared. A
    /// service from an included or extended file has no line and goes to the first file.
    fn place(&mut self, found: &Found) {
        let lines = |index: &usize| self.files.get(*index).and_then(File::lines);
        let attribute = match found.place {
            Place::Attribute(key) => self.at.iter().rev().find_map(|index| {
                let line = lines(index)?.attribute(&found.service, key)?;
                Some((*index, Some(line)))
            }),
            Place::Service => None,
        };
        let service = || {
            self.at.iter().find_map(|index| {
                let line = lines(index)?.service(&found.service)?;
                Some((*index, Some(line)))
            })
        };
        let first = self.at.first().map(|index| (*index, None));
        if let Some((index, line)) = attribute.or_else(service).or(first)
            && let Some(file) = self.files.get_mut(index)
        {
            file.add(found.rule, line, found.detail.clone());
        }
    }

    /// Some file of the combination brings in another one.
    fn merges(&self) -> bool {
        self.at.len() > 1
            || self
                .at
                .iter()
                .filter_map(|index| self.files.get(*index).and_then(File::lines))
                .any(Source::merges)
    }

    fn unknown(&mut self, rules: &[&'static str], why: &str) {
        for index in &self.at {
            if let Some(file) = self.files.get_mut(*index) {
                for rule in rules {
                    file.unknown.insert(rule, why.to_owned());
                }
            }
        }
    }
}

fn judge_model(
    members: &mut Members<'_>,
    combination: &Combination,
    model: &Model,
    policy: &Policy,
) {
    let sets = combination
        .profiles
        .clone()
        .map_or_else(|| vec![Vec::new(), vec!["*".to_owned()]], |one| vec![one]);
    let widest = sets.last().map_or_default(|set| model.active(set));
    // A declared combination is meant to be whole; any other may be a fragment.
    let fragments = if combination.declared.is_some() {
        BTreeSet::new()
    } else {
        widest.fragments()
    };
    let mut said = BTreeSet::new();
    for profiles in &sets {
        for (service, detail) in model.active(profiles).broken_references() {
            if !fragments.contains(&service) && said.insert(detail.clone()) {
                members.place(&Found {
                    rule: CONFIG,
                    service,
                    place: Place::Service,
                    detail: format!("{detail} ({})", combination.name()),
                });
            }
        }
    }
    let chosen = combination.profiles.as_deref().unwrap_or_default();
    let configured = policy.option(LIMITS, "off-profiles");
    let mut off = if configured.is_empty() {
        vec!["never".to_owned()]
    } else {
        configured.to_vec()
    };
    off.retain(|profile| !chosen.contains(profile));
    let options = Options {
        one_shot: policy.option(LIMITS, "one-shot"),
        databases: policy.option("compose-ready", "databases"),
        off_profiles: &off,
        together: !chosen.is_empty(),
    };
    for found in check(&widest, members.merges(), options) {
        if !WHOLE_SERVICE.contains(&found.rule) || !fragments.contains(&found.service) {
            members.place(&found);
        }
    }
    if let Some(service) = fragments.first() {
        let why = format!(
            "`{service}` has neither `image` nor `build`, as in a fragment of another file; declare the \
             combination to judge it"
        );
        members.unknown(&[CONFIG], &why);
        members.unknown(&WHOLE_SERVICE, &why);
    }
}

/// Run the Compose rules over every combination.
pub fn run(
    combinations: &[Combination],
    policy: &Policy,
    usage: &mut Usage,
    limit: Duration,
) -> Vec<FileResult> {
    let mut files: Vec<File> = Vec::new();
    for combination in combinations {
        let at: Vec<usize> = combination
            .files
            .iter()
            .map(|path| {
                files
                    .iter()
                    .position(|f| f.path == *path)
                    .unwrap_or_else(|| {
                        files.push(File::read(path));
                        files.len() - 1
                    })
            })
            .collect();
        let mut members = Members {
            files: &mut files,
            at,
        };
        let unread = |index: &usize| members.files.get(*index).is_some_and(|f| f.source.is_err());
        if members.at.iter().any(unread) {
            let why = "a file of the combination cannot be read";
            members.unknown(&[CONFIG], why);
            members.unknown(&MODEL_RULES, why);
            continue;
        }
        if !is_compose(&combination.files) {
            members.unknown(&[CONFIG, OBSOLETE], NOT_COMPOSE);
            members.unknown(&MODEL_RULES, NOT_COMPOSE);
            continue;
        }
        match ask(&combination.files, limit) {
            Answer::Model(model) => judge_model(&mut members, combination, &model, policy),
            Answer::Broken => {
                if let Some(file) = members
                    .at
                    .last()
                    .and_then(|index| members.files.get_mut(*index))
                {
                    let detail = format!(
                        "{} does not parse; {} says why",
                        combination.name(),
                        combination.command()
                    );
                    file.add(CONFIG, None, detail);
                }
                members.unknown(&MODEL_RULES, "the combination does not parse");
            }
            Answer::Unavailable(why) => {
                members.unknown(&[CONFIG], &why);
                members.unknown(&MODEL_RULES, &why);
            }
        }
    }
    files
        .into_iter()
        .map(|file| finish(file, policy, usage))
        .collect()
}

/// Add what only the file itself shows, and apply the policy.
fn finish(mut file: File, policy: &Policy, usage: &mut Usage) -> FileResult {
    let (source, unread) = match &file.source {
        Ok((source, _)) => (source.clone(), None),
        Err(error) => (Source::default(), Some(error.clone())),
    };
    // Another tool's `version` in such a file says nothing about Compose.
    let versions = if file.unknown.contains_key(OBSOLETE) {
        &[][..]
    } else {
        &source.versions
    };
    for version in versions {
        file.add(
            OBSOLETE,
            Some(version.line),
            "`version` is obsolete: Compose ignores it".to_owned(),
        );
    }
    if source.flow {
        let why = "the file is written as one flow mapping, which is not read".to_owned();
        file.unknown.insert(OBSOLETE, why);
    }
    let name = file.path.to_string_lossy().into_owned();
    let unknown = &file.unknown;
    let ran = |rule: &str| {
        // the tools of a Dockerfile never run here, so a skip of theirs is not judged
        let of_tool = rule
            .split_once('/')
            .is_some_and(|(source, _)| Tool::ALL.iter().any(|tool| tool.name() == source));
        // a name that is no rule counts as judged, so a skip of it is reported as unused
        !of_tool
            && unread.is_none()
            && (entry(rule).is_none() || rule.starts_with("compose-"))
            && !unknown.contains_key(rule)
    };
    let judged = policy.judge(&name, file.items, &source.comments, ran, usage);
    let mut items = judged.kept;
    items.extend(
        judged
            .problems
            .into_iter()
            .map(|p| Item::own(p.rule, p.line, p.detail)),
    );
    items.sort_by_key(|item| item.line);
    let unknown = file
        .unknown
        .into_iter()
        .filter(|(rule, _)| policy.off(rule).is_none() && policy.outside(rule, &name).is_none())
        .collect();
    FileResult {
        path: shown(&file.path),
        unread,
        kind: Kind::Compose,
        items,
        skipped: judged.skipped,
        unknown,
        external: Vec::new(),
    }
}

/// The safe fix of one file: its `version` lines, when the policy keeps their findings.
pub fn fix(path: &Path, policy: &Policy) -> Option<Change> {
    let old = regular(path).ok()?;
    let source = Source::read(&old);
    let found: Vec<Item> = source
        .versions
        .iter()
        .filter(|version| version.removable)
        .map(|version| Item::own(OBSOLETE, Some(version.line), String::new()))
        .collect();
    let judged = policy.judge(
        &path.to_string_lossy(),
        found,
        &source.comments,
        |_| true,
        &mut Usage::default(),
    );
    let removed: Vec<usize> = judged
        .kept
        .iter()
        .filter_map(|item| item.line?.checked_sub(1))
        .collect();
    (!removed.is_empty()).then(|| Change::without(old, removed))
}

/// The files of all Compose combinations, each once: the ones a fix may change.
pub fn files(combinations: &[Combination]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    let compose = combinations.iter().filter(|c| is_compose(&c.files));
    for path in compose.flat_map(|c| &c.files) {
        if !files.contains(path) {
            files.push(path.clone());
        }
    }
    files
}
