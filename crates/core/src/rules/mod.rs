//! The Dockerfile rules and their findings.

mod build;
mod catalogue;
mod comments;
mod fix;
mod runtime;

use crate::parse::{ParseError, parse};
use crate::policy::{Comment, Located, Policy, Usage};
use std::collections::BTreeSet;

pub use catalogue::{CATALOGUE, entry, markdown};
pub use fix::Edit;

/// One rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// The runtime stage starts from a minimal base.
    RuntimeBase,
    /// The runtime stage does not run as root.
    RuntimeRoot,
    /// `ENTRYPOINT` and `CMD` use the exec form.
    ShellForm,
    /// `HEALTHCHECK` needs no shell, `curl` or `wget`.
    Healthcheck,
    /// Nothing is installed in the runtime stage.
    RuntimeInstall,
    /// The runtime stage adds nothing from a URL.
    AddUrl,
    /// A project dependency build has a cache mount.
    CacheMount,
    /// A cached cargo target dir is `sharing=locked`.
    TargetLocked,
    /// A cached cargo target dir has an `id`.
    TargetId,
    /// An external base has a tag and a digest.
    BasePin,
    /// An apt cache mount comes after `docker-clean` is removed.
    AptDockerClean,
}

impl Rule {
    /// Every rule, in report order.
    pub const ALL: [Self; 11] = [
        Self::RuntimeBase,
        Self::RuntimeRoot,
        Self::ShellForm,
        Self::Healthcheck,
        Self::RuntimeInstall,
        Self::AddUrl,
        Self::CacheMount,
        Self::TargetLocked,
        Self::TargetId,
        Self::BasePin,
        Self::AptDockerClean,
    ];

    /// The stable id used in output, skips and the config.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::RuntimeBase => "runtime-base",
            Self::RuntimeRoot => "runtime-root",
            Self::ShellForm => "runtime-shell-form",
            Self::Healthcheck => "runtime-healthcheck",
            Self::RuntimeInstall => "runtime-install",
            Self::AddUrl => "runtime-add-url",
            Self::CacheMount => "build-cache-mount",
            Self::TargetLocked => "build-cargo-target-locked",
            Self::TargetId => "build-cargo-target-id",
            Self::BasePin => "build-base-pin",
            Self::AptDockerClean => "build-apt-docker-clean",
        }
    }
}

/// A broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The rule.
    pub rule: Rule,
    /// The 1-based line of the instruction.
    pub line: usize,
    /// What is wrong here.
    pub detail: String,
    /// The change that fixes it, when there is one.
    pub edit: Option<Edit>,
}

impl Located for Finding {
    fn rule(&self) -> &str {
        self.rule.id()
    }

    fn line(&self) -> Option<usize> {
        Some(self.line)
    }
}

/// What a Dockerfile holds, before any skip or config is applied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scan {
    /// Broken rules, by line.
    pub findings: Vec<Finding>,
    /// The comments that skip rules.
    pub comments: Vec<Comment>,
    /// The cache ids in use.
    ids: BTreeSet<String>,
}

/// A candidate finding: the instruction's index, the rule, the detail and the fix.
type Candidate = (usize, Rule, String, Option<Edit>);

/// Run every rule over the Dockerfile `text`; `also_minimal` adds image prefixes that count as a minimal base.
///
/// # Errors
///
/// [`ParseError`] when the text cannot be read as a Dockerfile.
pub fn scan(text: &str, also_minimal: &[String]) -> Result<Scan, ParseError> {
    let file = parse(text)?;
    // no rule can break without a stage, and that is not a pass
    if !file.instructions.iter().any(|i| i.keyword == "FROM") {
        return Err(ParseError::NoStage);
    }
    let mut candidates = runtime::check(&file, also_minimal);
    let mut caches = build::Caches::default();
    candidates.extend(build::check(&file, &mut caches));
    candidates.sort_by_key(|(index, rule, ..)| (*index, *rule));
    let findings = candidates
        .into_iter()
        .filter_map(|(index, rule, detail, edit)| {
            let line = file.instructions.get(index)?.line;
            Some(Finding {
                rule,
                line,
                detail,
                edit,
            })
        })
        .collect();
    Ok(Scan {
        findings,
        comments: comments::skips(&file),
        ids: caches.ids,
    })
}

/// The ids of the rules that break in `text` with the default policy, the rules about skips included.
///
/// # Errors
///
/// [`ParseError`] when the text cannot be read as a Dockerfile.
pub fn broken(text: &str) -> Result<Vec<&'static str>, ParseError> {
    let found = scan(text, &[])?;
    let judged = Policy::default().judge(
        "Dockerfile",
        found.findings,
        &found.comments,
        |_| true,
        &mut Usage::default(),
    );
    let own = judged.kept.iter().map(|finding| finding.rule.id());
    Ok(own.chain(judged.problems.iter().map(|p| p.rule)).collect())
}
