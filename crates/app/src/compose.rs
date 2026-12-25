//! `docker-checks compose`: ask `docker compose config` for the merged model of each combination of files, run the
//! rules on it, and place each finding in a source file.
//!
//! Compose never interpolates here, reads no `.env` and resolves no `env_file`, so no secret of theirs is in the
//! model; its raw output is never printed, and its errors are redacted.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::bail;
use docker_checks_core::compose::{
    CONFIG, Found, MODEL_RULES, Model, OBSOLETE, Options, Place, Source, check, redact,
};
use docker_checks_core::policy::{Policy, Usage};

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
}

impl Combination {
    /// As it is typed to Compose.
    fn name(&self, profiles: &[String]) -> String {
        let files = self.files.iter().map(|f| format!("-f {}", f.display()));
        let profiles = profiles.iter().map(|p| format!("--profile {p}"));
        files.chain(profiles).collect::<Vec<_>>().join(" ")
    }
}

/// `-f a -f b --profile p`, one entry of the option `combinations`.
fn declared(text: &str) -> anyhow::Result<Combination> {
    let (mut files, mut profiles) = (Vec::new(), Vec::new());
    let mut words = text.split_whitespace();
    while let Some(flag) = words.next() {
        match (flag, words.next()) {
            ("-f", Some(file)) => files.push(PathBuf::from(file)),
            ("--profile", Some(profile)) => profiles.push(profile.to_owned()),
            _ => bail!("combination `{text}`: write it as `-f FILE... [--profile NAME]...`"),
        }
    }
    if files.is_empty() {
        bail!("combination `{text}` names no file");
    }
    Ok(Combination {
        files,
        profiles: Some(profiles),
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
        return named.iter().map(|text| declared(text)).collect();
    }
    let files = if files.is_empty() { defaults() } else { files };
    if files.is_empty() {
        bail!("no Compose file in this directory; name one");
    }
    let profiles = (!profiles.is_empty()).then_some(profiles);
    Ok(vec![Combination { files, profiles }])
}

/// What Compose said about one combination.
enum Answer {
    Model(Model),
    /// It does not parse.
    Broken(String),
    /// Compose could not be asked.
    Unavailable(String),
}

/// One line, safe to print, from all that Compose wrote.
fn message(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    // A message may run over lines; redaction must see its opening quote.
    let whole = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("time="))
        .collect::<Vec<_>>()
        .join(" ");
    let here = std::env::current_dir().map_or_default(|dir| format!("{}/", dir.display()));
    redact(&if here.is_empty() {
        whole
    } else {
        whole.replace(&here, "")
    })
}

fn ask(files: &[PathBuf]) -> Answer {
    let mut command = Command::new("docker");
    // `/dev/null` keeps the project's `.env` unread.
    command.args(["compose", "--env-file", "/dev/null"]);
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
    let output = match command.output() {
        Ok(output) => output,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Answer::Unavailable("docker is not installed".to_owned());
        }
        Err(error) => return Answer::Unavailable(format!("docker could not run: {error}")),
    };
    if output.status.success() {
        return Model::parse(&output.stdout).map_or_else(
            || Answer::Unavailable("`docker compose config` gave no usable output".to_owned()),
            Answer::Model,
        );
    }
    let said = message(&output.stderr);
    let too_old = [
        "unknown flag",
        "unknown shorthand",
        "unknown command",
        "is not a docker command",
    ];
    if said.is_empty() || too_old.iter().any(|sign| said.contains(sign)) {
        Answer::Unavailable(format!(
            "`docker compose config` is missing or too old: {said}"
        ))
    } else {
        Answer::Broken(said)
    }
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
        let source = std::fs::read_to_string(path)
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
            self.items.push(Item::own(rule, line, detail));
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
    let mut said = BTreeSet::new();
    for profiles in &sets {
        for (service, detail) in model.active(profiles).broken_references() {
            if said.insert(detail.clone()) {
                members.place(&Found {
                    rule: CONFIG,
                    service,
                    place: Place::Service,
                    detail: format!("{detail} (`{}`)", combination.name(profiles)),
                });
            }
        }
    }
    let widest = sets.last().map_or_default(|set| model.active(set));
    let options = Options {
        one_shot: policy.option("compose-limits", "one-shot"),
        databases: policy.option("compose-ready", "databases"),
    };
    for found in check(&widest, combination.files.len() > 1, options) {
        members.place(&found);
    }
}

/// Run the Compose rules over every combination.
pub fn run(combinations: &[Combination], policy: &Policy, usage: &mut Usage) -> Vec<FileResult> {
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
        match ask(&combination.files) {
            Answer::Model(model) => judge_model(&mut members, combination, &model, policy),
            Answer::Broken(error) => {
                let profiles = combination.profiles.clone().unwrap_or_default();
                let name = combination.name(&profiles);
                if let Some(file) = members
                    .at
                    .last()
                    .and_then(|index| members.files.get_mut(*index))
                {
                    file.add(CONFIG, None, format!("`{name}` does not parse: {error}"));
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
    for version in &source.versions {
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
        unread.is_none() && rule.starts_with("compose-") && !unknown.contains_key(rule)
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
        path: file.path,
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
    let old = std::fs::read_to_string(path).ok()?;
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

/// The files of all combinations, each once.
pub fn files(combinations: &[Combination]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for path in combinations.iter().flat_map(|c| &c.files) {
        if !files.contains(path) {
            files.push(path.clone());
        }
    }
    files
}
