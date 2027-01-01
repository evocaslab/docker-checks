//! What one run found, from the own rules and the external tools alike, after the policy.

use std::fmt::Write as _;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

use docker_checks_core::policy::{Located, Policy, Problem, Skip, Usage};
use docker_checks_core::{Scan, entry, scan};

use crate::external::{self, Tool, Tools};
use crate::fix;

/// The weight of another tool's finding that fails the run, and of its advice.
const EXTERNAL_WEIGHT: u8 = 50;
const ADVICE_WEIGHT: u8 = 20;
/// How many files the other tools look at together, at most: each call is a client of one Docker daemon.
const MOST_AT_ONCE: usize = 8;

/// A finding from any source.
pub struct Item {
    /// `runtime-base`, `hadolint/DL3008`, `buildkit/StageNameCasing`.
    pub rule: String,
    pub line: Option<usize>,
    pub detail: String,
    /// A fix or a link to the rule's page.
    pub help: Option<String>,
    /// False for advice, which does not fail the run.
    pub error: bool,
}

impl Item {
    /// A finding of the own catalogue.
    pub fn own(rule: &str, line: Option<usize>, detail: String) -> Self {
        Self {
            rule: rule.to_owned(),
            line,
            detail,
            help: entry(rule).map(|entry| entry.fix.to_owned()),
            error: true,
        }
    }

    pub fn weight(&self) -> u8 {
        match entry(&self.rule) {
            Some(entry) => entry.weight,
            None if self.error => EXTERNAL_WEIGHT,
            None => ADVICE_WEIGHT,
        }
    }
}

impl Located for Item {
    fn rule(&self) -> &str {
        &self.rule
    }

    fn line(&self) -> Option<usize> {
        self.line
    }
}

/// Whether an external tool gave an answer for a file.
pub enum Status {
    Ran,
    /// The tool is not installed.
    Missing,
    /// The tool ran and gave no usable answer.
    Failed(String),
}

/// What a result is about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dockerfile,
    Compose,
    /// The config or the options of the run.
    Settings,
}

/// The results for one file, or the findings about the config or the options.
pub struct FileResult {
    pub path: PathBuf,
    /// Why the file could not be checked against the own rules.
    pub unread: Option<String>,
    pub kind: Kind,
    pub items: Vec<Item>,
    pub skipped: Vec<(Item, Skip)>,
    /// Rules that could not be evaluated, with why.
    pub unknown: Vec<(&'static str, String)>,
    pub external: Vec<(Tool, Status)>,
}

/// All results of one run.
pub struct Run {
    pub files: Vec<FileResult>,
    pub tools: Tools,
    pub policy: Policy,
    pub config: Option<PathBuf>,
}

impl Run {
    /// 2 when a file cannot be read, else 1 on findings, else 2 when a wanted tool did not run.
    pub fn exit_code(&self) -> u8 {
        let unread = self.files.iter().any(|file| file.unread.is_some());
        let found = self
            .files
            .iter()
            .any(|file| file.items.iter().any(|item| item.error));
        let unchecked = self.files.iter().any(|file| {
            !file.unknown.is_empty()
                || file
                    .external
                    .iter()
                    .any(|(_, status)| !matches!(status, Status::Ran))
        });
        match (unread, found, unchecked) {
            (false, true, _) => 1,
            (false, false, false) => 0,
            _ => 2,
        }
    }
}

/// The scan of a file and its text.
fn read(path: &Path, policy: &Policy) -> Result<(Scan, String), String> {
    // the other tools are only run on a regular file, so anything else is not checked
    let text = crate::compose::regular(path).map_err(|e| e.to_string())?;
    let also_minimal = policy.option("runtime-base", "also-minimal");
    let found = scan(&text, also_minimal).map_err(|e| e.to_string())?;
    Ok((found, text))
}

fn check_file(
    path: &Path,
    answers: Answers,
    policy: &Policy,
    usage: &mut Usage,
    subject: Option<&str>,
) -> FileResult {
    let (found, text, unread) = match read(path, policy) {
        Ok((found, text)) => (found, text, None),
        Err(error) => (Scan::default(), String::new(), Some(error)),
    };
    let project = fix::project(path, subject);
    let mut items: Vec<Item> = found
        .findings
        .iter()
        .map(|f| {
            let suggestion = found.suggestion(f, &text, &project);
            let mut item = Item::own(f.rule.id(), Some(f.line), f.detail.clone());
            if let (Some(help), Some(line)) = (item.help.as_mut(), suggestion) {
                // Writing into a `String` cannot fail.
                let _ = write!(help, " Changes behaviour, so not applied: `{line}`");
            }
            item
        })
        .collect();
    let mut external = Vec::new();
    for (tool, answer) in answers {
        let status = match answer {
            external::Answer::Ran(found) => {
                items.extend(found);
                Status::Ran
            }
            external::Answer::Missing => Status::Missing,
            external::Answer::Failed(error) => Status::Failed(error),
        };
        external.push((tool, status));
    }
    // a name that is no rule counts as judged, so a skip of it is reported as unused
    let ran = |rule: &str| match rule.split_once('/') {
        Some((source, _))
            if [Tool::Buildx, Tool::Hadolint]
                .iter()
                .any(|t| t.name() == source) =>
        {
            external
                .iter()
                .any(|(tool, status)| tool.name() == source && matches!(status, Status::Ran))
        }
        Some(_) => unread.is_none(),
        None => unread.is_none() && (entry(rule).is_none() || !rule.starts_with("compose-")),
    };
    let name = path.to_string_lossy();
    let judged = policy.judge(&name, items, &found.comments, ran, usage);
    let mut items = judged.kept;
    items.extend(
        judged
            .problems
            .into_iter()
            .map(|p| Item::own(p.rule, p.line, p.detail)),
    );
    items.sort_by_key(|item| item.line);
    FileResult {
        path: path.to_owned(),
        unread,
        kind: Kind::Dockerfile,
        items,
        skipped: judged.skipped,
        unknown: Vec::new(),
        external,
    }
}

/// The findings about the config or the options, under the name of their source.
fn about(source: PathBuf, problems: Vec<Problem>) -> Option<FileResult> {
    (!problems.is_empty()).then(|| FileResult {
        path: source,
        unread: None,
        kind: Kind::Settings,
        items: problems
            .into_iter()
            .map(|p| Item::own(p.rule, p.line, p.detail))
            .collect(),
        skipped: Vec::new(),
        unknown: Vec::new(),
        external: Vec::new(),
    })
}

pub fn run(
    files: &[PathBuf],
    tools: Tools,
    policy: Policy,
    config: Option<PathBuf>,
    subject: Option<&str>,
) -> Run {
    let mut usage = Usage::default();
    let results: Vec<FileResult> = files
        .iter()
        .zip(ask(files, tools))
        .map(|(file, answers)| check_file(file, answers, &policy, &mut usage, subject))
        .collect();
    finish(results, &usage, tools, policy, config)
}

/// What the other tools say about one file.
type Answers = Vec<(Tool, external::Answer)>;

/// Ask the other tools about several files at a time, since each call mostly waits. The answers are in the order of
/// `files`. Only a regular file is given to them.
fn ask(files: &[PathBuf], tools: Tools) -> Vec<Answers> {
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism()
        .map_or(1, NonZero::get)
        .clamp(2, MOST_AT_ONCE)
        .min(files.len());
    let (send, receive) = mpsc::channel();
    let work = |send: mpsc::Sender<(usize, Answers)>| {
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(path) = files.get(index) else {
                return;
            };
            let answers: Answers = if path.is_file() {
                tools
                    .wanted()
                    .map(|tool| (tool, external::run(tool, path)))
                    .collect()
            } else {
                Vec::new()
            };
            if send.send((index, answers)).is_err() {
                return;
            }
        }
    };
    let work = &work;
    // The scope waits for every worker, and passes on a panic of one.
    thread::scope(|scope| {
        for _ in 0..workers {
            let send = send.clone();
            scope.spawn(move || work(send));
        }
    });
    drop(send);
    let mut done: Vec<(usize, Answers)> = receive.into_iter().collect();
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, answers)| answers).collect()
}

/// Add what the policy itself has to say after every file was judged.
pub fn finish(
    mut results: Vec<FileResult>,
    usage: &Usage,
    tools: Tools,
    policy: Policy,
    config: Option<PathBuf>,
) -> Run {
    let (of_config, of_options) = policy.problems(usage);
    let source = config.clone().unwrap_or_else(|| PathBuf::from("config"));
    results.extend(about(source, of_config));
    results.extend(about(PathBuf::from("--skip"), of_options));
    Run {
        files: results,
        tools,
        policy,
        config,
    }
}
