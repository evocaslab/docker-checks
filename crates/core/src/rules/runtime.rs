//! Rules of the runtime stage, which is the last stage of the file.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use super::build::set_vars;
use super::fix::exec_form;
use super::{Candidate, Rule};
use crate::parse::{Dockerfile, Instruction};
use crate::shell;
use crate::vars::{Vars, expand};

static MINIMAL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(scratch$|gcr\.io/distroless/|cgr\.dev/|dhi\.io/)").ok());
static INSTALL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    // options may stand between the manager and its verb, some with a value of their own
    Regex::new(
        r"\b(apt-get|apt|apk|dnf|yum)([ \t]+((-[otX]|--(repository|root|installroot|releasever))[ \t]+\S+|-[^\s;&|]*))*[ \t]+(install|add)\b",
    )
    .ok()
});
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

/// True for an image that has no shell: `scratch`, and distroless unless its tag says `debug`.
fn has_no_shell(image: &str) -> bool {
    let name = image.split('@').next().unwrap_or_default();
    let tag = name
        .rsplit_once(':')
        .map(|(_, tag)| tag)
        .filter(|tag| !tag.contains('/'));
    image == "scratch"
        || (image.starts_with("gcr.io/distroless/") && !tag.is_some_and(|t| t.contains("debug")))
}

/// The program an exec form runs, behind `env` and `timeout`.
fn program(words: &[String]) -> Option<&str> {
    let mut words = words.iter().map(String::as_str);
    let mut word = words.next();
    loop {
        match word?.rsplit('/').next()? {
            "env" => {
                word = loop {
                    match words.next() {
                        // These options take the next word as their value.
                        Some("-u" | "-C" | "--unset" | "--chdir") => {
                            let _ = words.next();
                        }
                        Some(w) if w.starts_with('-') || w.contains('=') => {}
                        other => break other,
                    }
                };
            }
            "timeout" => {
                let mut next = words.next()?;
                while next.starts_with('-') {
                    if matches!(next, "-s" | "-k" | "--signal" | "--kill-after") {
                        let _ = words.next();
                    }
                    next = words.next()?;
                }
                // `next` is the duration
                word = words.next();
            }
            name => return Some(name),
        }
    }
}

/// True for a `HEALTHCHECK` that needs a shell, curl or wget. Without a shell, every shell form does.
fn health_needs_tools(instruction: &Instruction, no_shell: bool) -> bool {
    let (_, args) = instruction.split_flags();
    let Some((kind, command)) = args.trim().split_once(char::is_whitespace) else {
        return false;
    };
    if !kind.eq_ignore_ascii_case("CMD") {
        return false;
    }
    let Ok(words) = serde_json::from_str::<Vec<String>>(command.trim()) else {
        return no_shell || matches(&SHELL_HEALTH, command);
    };
    program(&words).is_some_and(|name| {
        matches!(
            name,
            "sh" | "bash" | "ash" | "dash" | "busybox" | "curl" | "wget"
        )
    })
}

/// The image the runtime stage is built from, and the user it takes over from the stages before it.
fn base_of(file: &Dockerfile, last: usize) -> (String, Option<String>) {
    let mut global = Vars::new();
    let mut named: HashMap<String, usize> = HashMap::new();
    let mut stages: Vec<(String, Option<String>)> = Vec::new();
    for instruction in file.instructions.iter().take(last + 1) {
        match instruction.keyword.as_str() {
            "ARG" if stages.is_empty() => {
                let known = global.clone();
                set_vars(instruction, &mut global, &known);
            }
            "FROM" => {
                let (_, args) = instruction.split_flags();
                let mut words = args.split_whitespace();
                let image = expand(words.next().unwrap_or_default(), &global);
                let stage = named
                    .get(&image.to_ascii_lowercase())
                    .and_then(|&parent| stages.get(parent).cloned())
                    .unwrap_or((image, None));
                if words.next().is_some_and(|w| w.eq_ignore_ascii_case("as"))
                    && let Some(name) = words.next()
                {
                    named.insert(name.to_ascii_lowercase(), stages.len());
                }
                stages.push(stage);
            }
            "USER" => {
                if let Some((_, user)) = stages.last_mut() {
                    *user = Some(instruction.rest.clone());
                }
            }
            _ => {}
        }
    }
    stages.pop().unwrap_or_default()
}

/// What one instruction of the runtime stage breaks.
fn instruction_problem(
    instruction: &Instruction,
    minimal: bool,
    no_shell: bool,
) -> Option<(Rule, String)> {
    let rest = instruction.rest.as_str();
    match instruction.keyword.as_str() {
        keyword @ ("ENTRYPOINT" | "CMD") if !rest.starts_with('[') => {
            Some((Rule::ShellForm, format!("{keyword} in shell form")))
        }
        "HEALTHCHECK" if minimal && health_needs_tools(instruction, no_shell) => Some((
            Rule::Healthcheck,
            "HEALTHCHECK uses a shell or curl/wget".to_owned(),
        )),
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
    let (base, inherited) = base_of(file, from_index);
    let minimal = matches(&MINIMAL, &base)
        || also_minimal
            .iter()
            .any(|prefix| base.starts_with(prefix.as_str()));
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
        .map(|i| i.rest.as_str())
        .or(inherited.as_deref())
        .map(|user| user.split(':').next().unwrap_or_default());
    let root = user.map_or_else(
        || !(minimal && base.contains("nonroot")),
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
        if let Some((rule, detail)) = instruction_problem(instruction, minimal, has_no_shell(&base))
        {
            let edit = (rule == Rule::ShellForm)
                .then(|| exec_form(instruction))
                .flatten();
            found.push((from_index + 1 + offset, rule, detail, edit));
        }
    }
    found
}
