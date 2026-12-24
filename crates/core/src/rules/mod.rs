//! The rules, their findings and the comments that accept one.

mod build;
mod runtime;

use std::sync::LazyLock;

use regex::Regex;

use crate::parse::{Dockerfile, Instruction, ParseError, parse};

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
    /// An external base has a tag and a digest.
    BasePin,
    /// An apt cache mount comes after `docker-clean` is removed.
    AptDockerClean,
}

impl Rule {
    /// Every rule, in report order.
    pub const ALL: [Self; 10] = [
        Self::RuntimeBase,
        Self::RuntimeRoot,
        Self::ShellForm,
        Self::Healthcheck,
        Self::RuntimeInstall,
        Self::AddUrl,
        Self::CacheMount,
        Self::TargetLocked,
        Self::BasePin,
        Self::AptDockerClean,
    ];

    /// The stable id used in output and ignore comments.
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
            Self::BasePin => "build-base-pin",
            Self::AptDockerClean => "build-apt-docker-clean",
        }
    }

    /// Why the rule exists, in one line.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::RuntimeBase => {
                "a full distribution ships a shell and a package manager the app never needs"
            }
            Self::RuntimeRoot => "a process that escapes a root container is root",
            Self::ShellForm => {
                "minimal images have no shell, and in shell form signals miss the app"
            }
            Self::Healthcheck => "minimal images have no shell, curl or wget",
            Self::RuntimeInstall => "packages installed at runtime stay as attack surface",
            Self::AddUrl => "a downloaded file is neither verified nor cached reliably",
            Self::CacheMount => {
                "without a cache mount every lockfile change downloads and compiles all again"
            }
            Self::TargetLocked => "two builds writing one cargo target dir corrupt it",
            Self::BasePin => "a moving tag changes the build without a change in the repository",
            Self::AptDockerClean => {
                "docker-clean deletes the downloaded packages, so the cache stays empty"
            }
        }
    }

    /// What to do, in one line.
    #[must_use]
    pub const fn fix(self) -> &'static str {
        match self {
            Self::RuntimeBase => {
                "use distroless, scratch or Wolfi, or add `# runtime-base: <reason>` above FROM"
            }
            Self::RuntimeRoot => "add `USER <uid>` or use a `:nonroot` tag",
            Self::ShellForm => "use the exec form: [\"/app\", \"arg\"]",
            Self::Healthcheck => "call the app's own health command in exec form",
            Self::RuntimeInstall => "install in a build stage and COPY the result",
            Self::AddUrl => "fetch and verify it in a build stage",
            Self::CacheMount => "add `--mount=type=cache,target=<the tool's cache dir>` to the RUN",
            Self::TargetLocked => "add `sharing=locked` to the target dir mount",
            Self::BasePin => "write `name:tag@sha256:<digest>`",
            Self::AptDockerClean => "first run `rm -f /etc/apt/apt.conf.d/docker-clean`",
        }
    }

    /// The short marker comment accepted besides the general ignore comment.
    const fn marker(self) -> Option<&'static str> {
        match self {
            Self::RuntimeBase => Some("runtime-base"),
            Self::CacheMount | Self::TargetLocked | Self::BasePin | Self::AptDockerClean => {
                Some("build-cache")
            }
            _ => None,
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
}

/// A finding that a comment with a reason accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ignored {
    /// The rule.
    pub rule: Rule,
    /// The 1-based line of the instruction.
    pub line: usize,
    /// The reason the comment gives.
    pub reason: String,
}

/// What [`analyze`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Broken rules, by line.
    pub findings: Vec<Finding>,
    /// Accepted ones, by line.
    pub ignored: Vec<Ignored>,
}

/// A candidate finding before the comments are read: the instruction's index, the rule and the detail.
type Candidate = (usize, Rule, String);

static IGNORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"#\s*docker-checks:\s*ignore=([a-z0-9,-]+)(?:[ \t]+(\S.*))?").ok()
});

/// What the comments say about one rule at one instruction.
enum Acceptance {
    /// No comment names the rule.
    None,
    /// A comment names it and gives no reason.
    NoReason,
    /// A comment accepts it for this reason.
    Reason(String),
}

fn acceptance(file: &Dockerfile, instruction: &Instruction, rule: Rule) -> Acceptance {
    let start = instruction.line.saturating_sub(1);
    let above = file
        .lines
        .get(..start)
        .unwrap_or_default()
        .iter()
        .rev()
        .take_while(|line| line.trim_start().starts_with('#'));
    let own = file
        .lines
        .get(start..instruction.end_line)
        .unwrap_or_default();
    let mut bare = Acceptance::None;
    for line in own.iter().chain(above) {
        let Some(found) = IGNORE.as_ref().and_then(|re| re.captures(line)) else {
            continue;
        };
        if found
            .get(1)
            .is_some_and(|ids| ids.as_str().split(',').any(|id| id == rule.id()))
        {
            match found.get(2) {
                Some(reason) => return Acceptance::Reason(reason.as_str().trim().to_owned()),
                None => bare = Acceptance::NoReason,
            }
        }
    }
    // A marker counts on the instruction's first line or the line directly above it.
    if let Some(marker) = rule.marker() {
        let prefix = format!("{marker}:");
        let near = file
            .lines
            .get(start.saturating_sub(1)..=start)
            .unwrap_or_default();
        for line in near.iter().rev() {
            let reason = line.split('#').skip(1).find_map(|comment| {
                comment
                    .trim_start()
                    .strip_prefix(&prefix)
                    .map(str::trim)
                    .filter(|reason| !reason.is_empty())
            });
            if let Some(reason) = reason {
                return Acceptance::Reason(reason.to_owned());
            }
        }
    }
    bare
}

/// Check the Dockerfile `text` against every rule.
///
/// # Errors
///
/// [`ParseError`] when the text cannot be read as a Dockerfile.
pub fn analyze(text: &str) -> Result<Report, ParseError> {
    let file = parse(text)?;
    let mut candidates = runtime::check(&file);
    candidates.extend(build::check(&file));
    candidates.sort_by_key(|(index, rule, _)| (*index, *rule));
    let mut report = Report::default();
    for (index, rule, detail) in candidates {
        let Some(instruction) = file.instructions.get(index) else {
            continue;
        };
        let line = instruction.line;
        match acceptance(&file, instruction, rule) {
            Acceptance::Reason(reason) => report.ignored.push(Ignored { rule, line, reason }),
            found => {
                let detail = if matches!(found, Acceptance::NoReason) {
                    format!("{detail} (the ignore comment needs a reason)")
                } else {
                    detail
                };
                report.findings.push(Finding { rule, line, detail });
            }
        }
    }
    Ok(report)
}
