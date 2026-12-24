//! Rules of the runtime stage, which is the last stage of the file.

use std::sync::LazyLock;

use regex::Regex;

use super::fix::exec_form;
use super::{Candidate, Rule};
use crate::parse::{Dockerfile, Instruction};
use crate::shell;

static MINIMAL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(scratch|gcr\.io/distroless/|cgr\.dev/|dhi\.io/)").ok());
static INSTALL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\b(apt-get|apt|apk|dnf|yum)\s+(install|add)\b").ok());
static SHELL_HEALTH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\b(curl|wget|sh|bash)\b").ok());
static URL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"https?://").ok());

fn matches(pattern: &LazyLock<Option<Regex>>, text: &str) -> bool {
    pattern.as_ref().is_some_and(|re| re.is_match(text))
}

/// The heredoc bodies of a `RUN` that a shell runs: those of `RUN <<EOF` (without a foreign shebang) and of
/// `RUN bash <<EOF`.
pub(super) fn shell_bodies(instruction: &Instruction) -> Vec<&str> {
    let (_, args) = instruction.split_flags();
    let first = shell::raw_words(args).first().copied().unwrap_or_default();
    let program = first.rsplit('/').next().unwrap_or_default();
    if !(first.starts_with("<<") || matches!(program, "sh" | "bash" | "dash" | "ash")) {
        return Vec::new();
    }
    instruction
        .heredocs
        .iter()
        .map(|doc| doc.body.as_str())
        .filter(|body| {
            let shebang = body.lines().next().filter(|line| line.starts_with("#!"));
            shebang.is_none_or(|line| line.contains("sh"))
        })
        .collect()
}

/// What one instruction of the runtime stage breaks.
fn instruction_problem(instruction: &Instruction, minimal: bool) -> Option<(Rule, String)> {
    let rest = instruction.rest.as_str();
    match instruction.keyword.as_str() {
        keyword @ ("ENTRYPOINT" | "CMD") if !rest.starts_with('[') => {
            Some((Rule::ShellForm, format!("{keyword} in shell form")))
        }
        "HEALTHCHECK"
            if minimal
                && !rest.to_ascii_uppercase().starts_with("NONE")
                && matches(&SHELL_HEALTH, rest) =>
        {
            Some((
                Rule::Healthcheck,
                "HEALTHCHECK uses a shell or curl/wget".to_owned(),
            ))
        }
        "RUN"
            if matches(&INSTALL, rest)
                || shell_bodies(instruction)
                    .iter()
                    .any(|body| matches(&INSTALL, body)) =>
        {
            Some((
                Rule::RuntimeInstall,
                "package install in the runtime stage".to_owned(),
            ))
        }
        "ADD" if matches(&URL, rest) => Some((
            Rule::AddUrl,
            "ADD from a URL in the runtime stage".to_owned(),
        )),
        _ => None,
    }
}

pub(super) fn check(file: &Dockerfile, also_minimal: &[String]) -> Vec<Candidate> {
    let Some(from_index) = file.instructions.iter().rposition(|i| i.keyword == "FROM") else {
        return Vec::new();
    };
    let Some((from, stage)) = file
        .instructions
        .get(from_index..)
        .and_then(<[Instruction]>::split_first)
    else {
        return Vec::new();
    };
    let image = from
        .rest
        .split_whitespace()
        .find(|word| !word.starts_with("--"))
        .unwrap_or_default();
    let minimal = matches(&MINIMAL, image)
        || also_minimal
            .iter()
            .any(|prefix| image.starts_with(prefix.as_str()));
    let mut found = Vec::new();
    if !minimal {
        found.push((
            from_index,
            Rule::RuntimeBase,
            format!("runtime stage FROM {image} is not a minimal base"),
            None,
        ));
    }
    let user = stage
        .iter()
        .rev()
        .find(|i| i.keyword == "USER")
        .map(|i| i.rest.split(':').next().unwrap_or_default());
    let root = user.map_or_else(
        || !(minimal && image.contains("nonroot")),
        |name| matches!(name, "root" | "0"),
    );
    if root {
        found.push((
            from_index,
            Rule::RuntimeRoot,
            "runtime stage runs as root".to_owned(),
            None,
        ));
    }
    for (offset, instruction) in stage.iter().enumerate() {
        if let Some((rule, detail)) = instruction_problem(instruction, minimal) {
            let edit = (rule == Rule::ShellForm)
                .then(|| exec_form(instruction))
                .flatten();
            found.push((from_index + 1 + offset, rule, detail, edit));
        }
    }
    found
}
