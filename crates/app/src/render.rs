//! Text for people, `check-result/1` records for tools.

use std::fmt::Write;

use docker_checks_core::Rule;
use ommascore_core::record::{CheckResult, Outcome, Part, PartKind};

use crate::external::Tool;
use crate::findings::{External, FileResult, Item, Run};

/// The weight of a rule that fails the run, and of advice.
const WEIGHT: u8 = 50;
const ADVICE_WEIGHT: u8 = 20;
const CHECKER: &str = concat!("docker-checks ", env!("CARGO_PKG_VERSION"));

/// `; fix: …`, or nothing.
fn fix_suffix(item: &Item) -> String {
    item.help
        .as_ref()
        .map_or_else(String::new, |help| format!("; fix: {help}"))
}

/// `writeln!` into a `String`, which cannot fail.
macro_rules! say {
    ($($arg:tt)*) => {
        let _ = writeln!($($arg)*);
    };
}

pub fn text(run: &Run) -> String {
    let mut out = String::new();
    let (mut findings, mut ignored, mut unchecked) = (0_usize, 0_usize, 0_usize);
    for file in &run.files {
        let path = file.path.display();
        match &file.own {
            Ok(own) => {
                for skip in &own.ignored {
                    ignored += 1;
                    say!(
                        out,
                        "{path}:{}: {} ignored: {}",
                        skip.line,
                        skip.rule.id(),
                        skip.reason
                    );
                }
            }
            Err(error) => {
                unchecked += 1;
                say!(out, "{path}: not checked: {error}");
            }
        }
        for item in file.items() {
            findings += usize::from(item.error);
            let line = item
                .line
                .map_or_else(String::new, |line| format!(":{line}"));
            let level = if item.error { "" } else { " (advice)" };
            say!(
                out,
                "{path}{line}: {}{level} {}{}",
                item.rule,
                item.detail,
                fix_suffix(item)
            );
        }
        for (tool, result) in &file.external {
            let why = match result {
                External::Ran(_) => continue,
                External::Missing => "not installed".to_owned(),
                External::Failed(error) => format!("failed: {error}"),
            };
            unchecked += 1;
            say!(out, "{path}: {} not run: {why}", tool.command());
        }
    }
    for tool in Tool::ALL {
        if !run.tools.runs(tool) {
            say!(out, "{} skipped by option", tool.command());
        }
    }
    say!(
        out,
        "{} file(s): {findings} finding(s), {ignored} ignored, {unchecked} check(s) not run",
        run.files.len()
    );
    out
}

struct Records<'a> {
    subject: &'a str,
    records: Vec<CheckResult>,
}

impl Records<'_> {
    fn push(
        &mut self,
        file: &FileResult,
        check: &str,
        outcome: Outcome,
        weight: u8,
        evidence: Option<String>,
    ) {
        let not_measured = matches!(outcome, Outcome::Unknown | Outcome::Error);
        self.records.push(CheckResult {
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
        });
    }

    fn finding(&mut self, file: &FileResult, item: &Item) {
        let (outcome, weight) = if item.error {
            (Outcome::Fail, WEIGHT)
        } else {
            (Outcome::Warn, ADVICE_WEIGHT)
        };
        let line = item
            .line
            .map_or_else(String::new, |line| format!("line {line}: "));
        let evidence = format!("{line}{}{}", item.detail, fix_suffix(item));
        self.push(file, &item.rule, outcome, weight, Some(evidence));
    }

    fn own_rules(&mut self, file: &FileResult) {
        let own = match &file.own {
            Ok(own) => own,
            Err(error) => {
                let evidence = Some(error.clone());
                self.push(file, "dockerfile-rules", Outcome::Error, WEIGHT, evidence);
                return;
            }
        };
        for rule in Rule::ALL {
            let id = rule.id();
            let mut clean = true;
            for skip in own.ignored.iter().filter(|skip| skip.rule == rule) {
                clean = false;
                let evidence = format!("line {}: ignored: {}", skip.line, skip.reason);
                self.push(file, id, Outcome::Info, WEIGHT, Some(evidence));
            }
            for item in own.items.iter().filter(|item| item.rule == id) {
                clean = false;
                self.finding(file, item);
            }
            if clean {
                self.push(file, id, Outcome::Pass, WEIGHT, None);
            }
        }
    }

    fn external_tools(&mut self, file: &FileResult) {
        for (tool, result) in &file.external {
            let name = tool.name();
            match result {
                External::Ran(items) if items.is_empty() => {
                    self.push(file, name, Outcome::Pass, WEIGHT, None);
                }
                External::Ran(items) => {
                    for item in items {
                        self.finding(file, item);
                    }
                }
                External::Missing => {
                    let evidence = format!("{} is not installed", tool.command());
                    self.push(file, name, Outcome::Unknown, WEIGHT, Some(evidence));
                }
                External::Failed(error) => {
                    self.push(file, name, Outcome::Error, WEIGHT, Some(error.clone()));
                }
            }
        }
    }
}

/// One record per line.
pub fn json(run: &Run, subject: &str) -> anyhow::Result<String> {
    let mut records = Records {
        subject,
        records: Vec::new(),
    };
    for file in &run.files {
        records.own_rules(file);
        records.external_tools(file);
    }
    let mut out = String::new();
    for record in records.records {
        record.validate()?;
        out.push_str(&serde_json::to_string(&record)?);
        out.push('\n');
    }
    Ok(out)
}
