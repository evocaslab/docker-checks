//! Text for people, `check-result/1` records for tools.

use std::fmt::Write;

use docker_checks_core::policy::{Origin, SKIP_NO_REASON, SKIP_UNUSED, Skip};
use docker_checks_core::{Rule, compose, entry};
use ommascore_core::is_calendar_date;
use ommascore_core::record::{CheckResult, Outcome, Part, PartKind, Suppression};

use crate::external::Tool;
use crate::findings::{FileResult, Item, Kind, Run, Status};

const CHECKER: &str = concat!("docker-checks ", env!("CARGO_PKG_VERSION"));
/// The weight of a record about a tool as a whole.
const TOOL_WEIGHT: u8 = 50;

/// `writeln!` into a `String`, which cannot fail.
macro_rules! say {
    ($($arg:tt)*) => {
        let _ = writeln!($($arg)*);
    };
}

/// `; fix: …`, or nothing.
fn fix_suffix(item: &Item) -> String {
    item.help
        .as_ref()
        .map_or_else(String::new, |help| format!("; fix: {help}"))
}

fn at(line: Option<usize>) -> String {
    line.map_or_else(String::new, |line| format!(":{line}"))
}

pub fn text(run: &Run) -> String {
    let mut out = String::new();
    let (mut findings, mut skipped, mut unchecked) = (0_usize, 0_usize, 0_usize);
    let mut checked = 0_usize;
    for file in &run.files {
        let path = file.path.display();
        checked += usize::from(file.kind != Kind::Settings);
        if let Some(error) = &file.unread {
            unchecked += 1;
            say!(out, "{path}: not checked: {error}");
        }
        for (item, skip) in &file.skipped {
            skipped += 1;
            say!(
                out,
                "{path}{}: {} skipped: {}",
                at(item.line),
                item.rule,
                skip.reason
            );
        }
        for item in &file.items {
            findings += usize::from(item.error);
            let level = if item.error { "" } else { " (advice)" };
            say!(
                out,
                "{path}{}: {}{level} {}{}",
                at(item.line),
                item.rule,
                // hadolint's parse errors span lines; one finding stays one line.
                item.detail.lines().collect::<Vec<_>>().join(" "),
                fix_suffix(item)
            );
        }
        for (rule, why) in &file.unknown {
            unchecked += 1;
            say!(out, "{path}: {rule} unknown: {why}");
        }
        for (tool, status) in &file.external {
            let why = match status {
                Status::Ran => continue,
                Status::Missing => "not installed".to_owned(),
                Status::Failed(error) => format!("failed: {error}"),
            };
            unchecked += 1;
            say!(out, "{path}: {} not run: {why}", tool.command());
        }
    }
    let mut off = 0_usize;
    for (rule, reason) in run.policy.turned_off() {
        off += 1;
        say!(out, "rule {rule} is off: {reason}");
    }
    for tool in Tool::ALL {
        if !run.tools.runs(tool) {
            say!(out, "{} skipped by option", tool.command());
        }
    }
    say!(
        out,
        "{checked} file(s): {findings} finding(s), {skipped} skipped, {off} rule(s) off, {unchecked} check(s) not run"
    );
    out
}

struct Records<'a> {
    subject: &'a str,
    run: &'a Run,
    out: Vec<CheckResult>,
}

impl Records<'_> {
    fn record(
        &self,
        file: &FileResult,
        check: &str,
        outcome: Outcome,
        weight: u8,
        evidence: Option<String>,
    ) -> CheckResult {
        let not_measured = matches!(outcome, Outcome::Unknown | Outcome::Error);
        CheckResult {
            subject: self.subject.to_owned(),
            check: check.to_owned(),
            checker: Some(CHECKER.to_owned()),
            outcome,
            weight,
            confidence: if not_measured { 0 } else { 100 },
            evidence,
            part: Some(Part {
                kind: PartKind::File,
                id: file.path.to_string_lossy().into_owned(),
                parent: None,
            }),
            suppression: None,
        }
    }

    fn push(
        &mut self,
        file: &FileResult,
        check: &str,
        outcome: Outcome,
        weight: u8,
        evidence: Option<String>,
    ) {
        let record = self.record(file, check, outcome, weight, evidence);
        self.out.push(record);
    }

    fn finding(&self, file: &FileResult, item: &Item) -> CheckResult {
        let outcome = if item.error {
            Outcome::Fail
        } else {
            Outcome::Warn
        };
        let line = item
            .line
            .map_or_else(String::new, |line| format!("line {line}: "));
        let evidence = format!("{line}{}{}", item.detail, fix_suffix(item));
        self.record(file, &item.rule, outcome, item.weight(), Some(evidence))
    }

    /// A skipped finding keeps its outcome; the suppression says why, and only holds with a date.
    fn skipped(&self, file: &FileResult, item: &Item, skip: &Skip) -> CheckResult {
        let path = file.path.to_string_lossy();
        let (who, location) = match skip.origin {
            Origin::Comment(line) => ("inline comment", Some(format!("inline:{path}:{line}"))),
            Origin::Config => (
                "config file",
                self.run
                    .config
                    .as_ref()
                    .map(|config| format!("file:{}", config.display())),
            ),
            Origin::CommandLine => ("command line", None),
        };
        let mut record = self.finding(file, item);
        record.suppression = Some(Suppression {
            who: Some(who.to_owned()),
            why: Some(skip.reason.clone()),
            added: skip.added.clone().filter(|day| is_calendar_date(day)),
            until: None,
            location,
            state: None,
        });
        record
    }

    /// One record per finding of the file, and one `pass` or `info` for each own rule without one.
    fn own_rules(&mut self, file: &FileResult) {
        let found: Vec<CheckResult> = file
            .items
            .iter()
            .map(|item| self.finding(file, item))
            .chain(
                file.skipped
                    .iter()
                    .map(|(item, skip)| self.skipped(file, item, skip)),
            )
            .collect();
        let has = |rule: &str| found.iter().any(|record| record.check == rule);
        if file.kind != Kind::Settings && file.unread.is_none() {
            let path = file.path.to_string_lossy();
            let rules: Vec<&str> = if file.kind == Kind::Compose {
                compose::RULES.to_vec()
            } else {
                Rule::ALL.iter().map(|rule| rule.id()).collect()
            };
            for id in rules.into_iter().chain([SKIP_NO_REASON, SKIP_UNUSED]) {
                let weight = entry(id).map_or(TOOL_WEIGHT, |e| e.weight);
                if let Some((_, why)) = file.unknown.iter().find(|(rule, _)| *rule == id) {
                    self.push(file, id, Outcome::Unknown, weight, Some(why.clone()));
                    continue;
                }
                if has(id) || self.run.policy.off(id).is_some() {
                    continue;
                }
                match self.run.policy.outside(id, &path) {
                    Some(reason) => {
                        let evidence = Some(format!("not applied to this path: {reason}"));
                        self.push(file, id, Outcome::Info, weight, evidence);
                    }
                    None => self.push(file, id, Outcome::Pass, weight, None),
                }
            }
        }
        if let Some(error) = &file.unread {
            let evidence = Some(error.clone());
            let check = if file.kind == Kind::Compose {
                "compose-rules"
            } else {
                "dockerfile-rules"
            };
            self.push(file, check, Outcome::Error, TOOL_WEIGHT, evidence);
        }
        self.out.extend(found);
        if file.kind != Kind::Settings {
            let off: Vec<(String, String)> = self
                .run
                .policy
                .turned_off()
                .filter(|(rule, _)| rule.starts_with("compose-") == (file.kind == Kind::Compose))
                .map(|(rule, reason)| (rule.to_owned(), format!("off: {reason}")))
                .collect();
            for (rule, evidence) in off {
                let weight = entry(&rule).map_or(TOOL_WEIGHT, |e| e.weight);
                self.push(file, &rule, Outcome::Info, weight, Some(evidence));
            }
        }
    }

    fn external_tools(&mut self, file: &FileResult) {
        if file.kind != Kind::Dockerfile {
            return;
        }
        for tool in Tool::ALL {
            if !self.run.tools.runs(tool) {
                let evidence = Some("left out by an option of this run".to_owned());
                self.push(file, tool.name(), Outcome::Info, TOOL_WEIGHT, evidence);
            }
        }
        for (tool, status) in &file.external {
            let name = tool.name();
            let prefix = format!("{name}/");
            match status {
                Status::Ran => {
                    let reported = file
                        .items
                        .iter()
                        .chain(file.skipped.iter().map(|(item, _)| item))
                        .any(|item| item.rule.starts_with(&prefix));
                    if !reported {
                        self.push(file, name, Outcome::Pass, TOOL_WEIGHT, None);
                    }
                }
                Status::Missing => {
                    let evidence = format!("{} is not installed", tool.command());
                    // `error`, not `unknown`: a scoring policy may accept `unknown`, never a
                    // wanted tool that could not run.
                    self.push(file, name, Outcome::Error, TOOL_WEIGHT, Some(evidence));
                }
                Status::Failed(error) => {
                    self.push(file, name, Outcome::Error, TOOL_WEIGHT, Some(error.clone()));
                }
            }
        }
    }
}

/// One record per line.
pub fn json(run: &Run, subject: &str) -> anyhow::Result<String> {
    let mut records = Records {
        subject,
        run,
        out: Vec::new(),
    };
    for file in &run.files {
        records.own_rules(file);
        records.external_tools(file);
    }
    let mut out = String::new();
    for record in records.out {
        record.validate()?;
        out.push_str(&serde_json::to_string(&record)?);
        out.push('\n');
    }
    Ok(out)
}
