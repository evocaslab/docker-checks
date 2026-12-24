//! Which findings count: a catalogue of rules, a config that narrows them, and skips that always need a reason.
//!
//! Nothing here knows what is being checked, so the module can move to a crate shared by other checkers.

mod config;
mod glob;

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

pub use config::{Config, ConfigError, PathSkip, RuleConfig};
pub use glob::matches as path_matches;

/// The rule a skip without a reason raises.
pub const SKIP_NO_REASON: &str = "skip-no-reason";
/// The rule a skip that matches nothing raises.
pub const SKIP_UNUSED: &str = "skip-unused";

/// What a rule rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// A published source.
    Sourced(&'static str),
    /// A measurement.
    Measured(&'static str),
    /// A choice of the authors.
    Judgment,
}

/// Whether a finding of a rule can be fixed by the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autofix {
    /// The result behaves the same: applied on request.
    Safe,
    /// The result may behave differently: only shown.
    Unsafe,
    /// No automatic fix.
    No,
}

impl Autofix {
    /// As the list and the docs name it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Unsafe => "unsafe",
            Self::No => "none",
        }
    }
}

/// The catalogue entry of one rule: what the command line, the records and the docs page show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Stable, never reused.
    pub id: &'static str,
    /// A short name.
    pub name: &'static str,
    /// What it finds.
    pub what: &'static str,
    /// Why that matters.
    pub why: &'static str,
    /// An example that raises it.
    pub bad: &'static str,
    /// An example that does not.
    pub good: &'static str,
    /// How to fix a finding.
    pub fix: &'static str,
    /// Whether the tool can apply it.
    pub autofix: Autofix,
    /// How much it counts, 0 to 100.
    pub weight: u8,
    /// What it rests on.
    pub basis: Basis,
    /// The version that added it.
    pub since: &'static str,
    /// The option keys a config may set.
    pub options: &'static [&'static str],
}

/// A comment that skips rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// Where the comment is.
    pub line: usize,
    /// The lines whose findings it skips; empty when it is attached to nothing.
    pub covers: RangeInclusive<usize>,
    /// The rules it names.
    pub rules: Vec<String>,
    /// True for a short marker that names a group: one match of any rule uses it.
    pub group: bool,
    /// Why, when it says.
    pub reason: Option<String>,
    /// The day it was added (`YYYY-MM-DD`), when it says.
    pub added: Option<String>,
}

/// Who skipped a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// A comment on this line.
    Comment(usize),
    /// The config file.
    Config,
    /// An option of this run.
    CommandLine,
}

/// An accepted finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    /// Why.
    pub reason: String,
    /// Who.
    pub origin: Origin,
    /// The day the skip was added, when it says.
    pub added: Option<String>,
}

/// A skip for one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSkip {
    /// The rule.
    pub rule: String,
    /// Why, when given.
    pub reason: Option<String>,
}

/// A finding the policy itself raises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// [`SKIP_NO_REASON`] or [`SKIP_UNUSED`].
    pub rule: &'static str,
    /// The line of the comment, for a comment.
    pub line: Option<usize>,
    /// What is wrong.
    pub detail: String,
}

/// What a finding tells the policy.
pub trait Located {
    /// The rule id.
    fn rule(&self) -> &str;
    /// The 1-based line, when it has one.
    fn line(&self) -> Option<usize>;
}

/// What the run-wide skips have matched, gathered over all subjects.
#[derive(Debug, Clone, Default)]
pub struct Usage {
    config_used: BTreeSet<usize>,
    config_judged: BTreeSet<usize>,
    run_used: BTreeSet<usize>,
    run_judged: BTreeSet<usize>,
}

/// The findings of one subject after the policy.
#[derive(Debug, Clone)]
pub struct Judged<T> {
    /// The findings that count.
    pub kept: Vec<T>,
    /// The accepted ones.
    pub skipped: Vec<(T, Skip)>,
    /// Bad comments.
    pub problems: Vec<Problem>,
}

/// A config and the skips of this run.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    config: Config,
    run: Vec<RunSkip>,
}

/// Which comment matched which rule; a group comment is recorded once, under the empty rule.
type Used = BTreeSet<(usize, String)>;

fn has_reason(reason: Option<&String>) -> Option<&str> {
    reason.map(|r| r.trim()).filter(|r| !r.is_empty())
}

impl Policy {
    /// Join a config with the skips of this run; `known` says whether a rule id exists and may be skipped.
    ///
    /// # Errors
    ///
    /// [`ConfigError`] for a rule id nobody knows.
    pub fn new(
        config: Config,
        run: Vec<RunSkip>,
        known: impl Fn(&str) -> bool,
    ) -> Result<Self, ConfigError> {
        let named = config
            .rules
            .keys()
            .chain(config.skip.iter().map(|skip| &skip.rule))
            .chain(run.iter().map(|skip| &skip.rule));
        for rule in named {
            if !known(rule) {
                return Err(ConfigError::UnknownRule(rule.clone()));
            }
        }
        Ok(Self { config, run })
    }

    /// The reason `rule` is off for every subject.
    #[must_use]
    pub fn off(&self, rule: &str) -> Option<&str> {
        let config = self.config.rules.get(rule)?;
        if config.enabled == Some(false) {
            has_reason(config.reason.as_ref())
        } else {
            None
        }
    }

    /// The rules that are off for every subject, with their reasons.
    pub fn turned_off(&self) -> impl Iterator<Item = (&str, &str)> {
        self.config
            .rules
            .keys()
            .filter_map(|rule| self.off(rule).map(|reason| (rule.as_str(), reason)))
    }

    /// The reason `rule` does not look at `path`, when the config limits it to other paths.
    #[must_use]
    pub fn outside(&self, rule: &str, path: &str) -> Option<&str> {
        let config = self.config.rules.get(rule)?;
        if config.paths.is_empty() || config.paths.iter().any(|p| glob::matches(p, path)) {
            None
        } else {
            has_reason(config.reason.as_ref())
        }
    }

    /// The values of one option of `rule`.
    #[must_use]
    pub fn option(&self, rule: &str, key: &str) -> &[String] {
        self.config
            .rules
            .get(rule)
            .and_then(|config| config.options.get(key))
            .map_or(&[], Vec::as_slice)
    }

    /// The limits on `rule`, as a person reads them.
    #[must_use]
    pub fn describe(&self, rule: &str) -> String {
        if let Some(reason) = self.off(rule) {
            return format!("off: {reason}");
        }
        match self.config.rules.get(rule) {
            Some(config)
                if !config.paths.is_empty() && has_reason(config.reason.as_ref()).is_some() =>
            {
                format!("on for {}", config.paths.join(", "))
            }
            _ => "on".to_owned(),
        }
    }

    /// Sort the findings of the subject `path` into those that count and those that are accepted.
    ///
    /// `ran` says whether a rule was evaluated here, so that a skip of a rule that could not run is not called unused.
    pub fn judge<T: Located>(
        &self,
        path: &str,
        found: Vec<T>,
        comments: &[Comment],
        ran: impl Fn(&str) -> bool,
        usage: &mut Usage,
    ) -> Judged<T> {
        for (index, skip) in self.config.skip.iter().enumerate() {
            if ran(&skip.rule) && glob::matches(&skip.path, path) {
                usage.config_judged.insert(index);
            }
        }
        for (index, skip) in self.run.iter().enumerate() {
            if ran(&skip.rule) {
                usage.run_judged.insert(index);
            }
        }
        let mut used = Used::new();
        let mut kept = Vec::new();
        let mut skipped = Vec::new();
        for finding in found {
            let rule = finding.rule().to_owned();
            if self.off(&rule).is_some() || self.outside(&rule, path).is_some() {
                continue;
            }
            let by_comment = skip_by_comment(&rule, finding.line(), comments, &mut used);
            let by_config = self.skip_by_config(path, &rule, usage);
            let by_run = self.skip_by_run(&rule, usage);
            match by_comment.or(by_config).or(by_run) {
                Some(skip) => skipped.push((finding, skip)),
                None => kept.push(finding),
            }
        }
        Judged {
            kept,
            skipped,
            problems: comment_problems(comments, &used, ran),
        }
    }

    fn skip_by_config(&self, path: &str, rule: &str, usage: &mut Usage) -> Option<Skip> {
        let mut accepted = None;
        for (index, skip) in self.config.skip.iter().enumerate() {
            let Some(reason) = has_reason(skip.reason.as_ref()) else {
                continue;
            };
            if skip.rule == rule && glob::matches(&skip.path, path) {
                usage.config_used.insert(index);
                accepted.get_or_insert_with(|| Skip {
                    reason: reason.to_owned(),
                    origin: Origin::Config,
                    added: skip.added.clone(),
                });
            }
        }
        accepted
    }

    fn skip_by_run(&self, rule: &str, usage: &mut Usage) -> Option<Skip> {
        let mut accepted = None;
        for (index, skip) in self.run.iter().enumerate() {
            let Some(reason) = has_reason(skip.reason.as_ref()) else {
                continue;
            };
            if skip.rule == rule {
                usage.run_used.insert(index);
                accepted.get_or_insert_with(|| Skip {
                    reason: reason.to_owned(),
                    origin: Origin::CommandLine,
                    added: None,
                });
            }
        }
        accepted
    }

    /// Problems of the config file, then of the options of this run, after every subject was judged.
    #[must_use]
    pub fn problems(&self, usage: &Usage) -> (Vec<Problem>, Vec<Problem>) {
        let mut config = Vec::new();
        for (rule, settings) in &self.config.rules {
            let narrows = settings.enabled == Some(false) || !settings.paths.is_empty();
            if narrows && has_reason(settings.reason.as_ref()).is_none() {
                config.push(no_reason(&format!("[rules.{rule}]")));
            }
        }
        for (index, skip) in self.config.skip.iter().enumerate() {
            let what = format!("skip of {} for {}", skip.rule, skip.path);
            if has_reason(skip.reason.as_ref()).is_none() {
                config.push(no_reason(&what));
            } else if usage.config_judged.contains(&index) && !usage.config_used.contains(&index) {
                config.push(unused(&what));
            }
        }
        let mut run = Vec::new();
        for (index, skip) in self.run.iter().enumerate() {
            let what = format!("--skip {}", skip.rule);
            if has_reason(skip.reason.as_ref()).is_none() {
                run.push(no_reason(&what));
            } else if usage.run_judged.contains(&index) && !usage.run_used.contains(&index) {
                run.push(unused(&what));
            }
        }
        (config, run)
    }
}

fn no_reason(what: &str) -> Problem {
    Problem {
        rule: SKIP_NO_REASON,
        line: None,
        detail: format!("{what} gives no reason, so it does not apply"),
    }
}

fn unused(what: &str) -> Problem {
    Problem {
        rule: SKIP_UNUSED,
        line: None,
        detail: format!("{what} matches no finding; remove it"),
    }
}

/// The comment that accepts a finding. Every comment that matches is marked as used, the first one is returned.
fn skip_by_comment(
    rule: &str,
    line: Option<usize>,
    comments: &[Comment],
    used: &mut Used,
) -> Option<Skip> {
    let mut accepted = None;
    for (index, comment) in comments.iter().enumerate() {
        let names = comment.rules.iter().any(|r| r == rule);
        let covers = line.is_some_and(|line| comment.covers.contains(&line));
        let Some(reason) = has_reason(comment.reason.as_ref()) else {
            continue;
        };
        if names && covers {
            let key = if comment.group { "" } else { rule };
            used.insert((index, key.to_owned()));
            accepted.get_or_insert_with(|| Skip {
                reason: reason.to_owned(),
                origin: Origin::Comment(comment.line),
                added: comment.added.clone(),
            });
        }
    }
    accepted
}

fn comment_problems(comments: &[Comment], used: &Used, ran: impl Fn(&str) -> bool) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (index, comment) in comments.iter().enumerate() {
        let line = Some(comment.line);
        if has_reason(comment.reason.as_ref()).is_none() {
            problems.push(Problem {
                rule: SKIP_NO_REASON,
                line,
                detail: format!("the skip of {} gives no reason", comment.rules.join(", ")),
            });
            continue;
        }
        let matched = |rule: &str| {
            let key = if comment.group { "" } else { rule };
            used.contains(&(index, key.to_owned()))
        };
        // A group marker with a rule that could not run cannot be judged.
        let judged = !comment.group || comment.rules.iter().all(|rule| ran(rule));
        let stale: Vec<&str> = comment
            .rules
            .iter()
            .map(String::as_str)
            .filter(|rule| judged && ran(rule) && !matched(rule))
            .collect();
        if !stale.is_empty() {
            let why = if comment.covers.is_empty() {
                "is attached to nothing; put it directly above what it skips"
            } else {
                "matches no finding here; remove it"
            };
            problems.push(Problem {
                rule: SKIP_UNUSED,
                line,
                detail: format!("the skip of {} {why}", stale.join(", ")),
            });
        }
    }
    problems
}
