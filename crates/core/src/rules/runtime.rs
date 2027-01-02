//! Rules of the runtime stage, which is the last stage of the file.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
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

/// Who a stage runs as.
#[derive(Debug, Clone, PartialEq, Eq)]
enum User {
    Root,
    Other,
    /// `USER` names an `ARG` that has no value in the file.
    Unset(String),
}

/// What is known at the end of a stage.
#[derive(Debug, Clone, Default)]
struct Stage {
    /// The external image it goes back to.
    image: String,
    user: Option<User>,
    vars: Vars,
    /// The `ARG`s without a value.
    unset: HashSet<String>,
    /// Where this stage's `ADD`s take a URL, as indexes into the file's instructions. The variables are those at the
    /// `ADD`: a later `ENV` or `ARG` does not change what it copied.
    url_adds: Vec<usize>,
}

impl Stage {
    fn set_user(&mut self, written: &str) {
        let text = expand(written, &self.vars);
        let name = text
            .trim_matches(['"', '\''])
            .split(':')
            .next()
            .unwrap_or_default();
        let unset = self
            .unset
            .iter()
            .any(|arg| [format!("${arg}"), format!("${{{arg}}}")].contains(&name.to_owned()));
        self.user = Some(if unset {
            User::Unset(name.to_owned())
        } else if name == "root" || name.chars().all(|c| c == '0') {
            // an empty name keeps the default user, which is root
            User::Root
        } else {
            User::Other
        });
    }
}

/// The last stage, with what it takes over from the stages before it.
fn last_stage(file: &Dockerfile) -> Stage {
    let mut global = Vars::new();
    let mut named: HashMap<String, usize> = HashMap::new();
    let mut stages: Vec<Stage> = Vec::new();
    for (index, instruction) in file.instructions.iter().enumerate() {
        match instruction.keyword.as_str() {
            "ARG" if stages.is_empty() => {
                let known = global.clone();
                set_vars(instruction, &mut global, &known);
            }
            "FROM" => {
                let (_, args) = instruction.split_flags();
                let mut words = args.split_whitespace();
                let image = expand(words.next().unwrap_or_default(), &global);
                let mut stage = named
                    .get(&image.to_ascii_lowercase())
                    .and_then(|&parent| stages.get(parent).cloned())
                    .unwrap_or_else(|| Stage {
                        image,
                        ..Stage::default()
                    });
                // what a parent stage added is not an instruction of this one
                stage.url_adds.clear();
                if words.next().is_some_and(|w| w.eq_ignore_ascii_case("as"))
                    && let Some(name) = words.next()
                {
                    named.insert(name.to_ascii_lowercase(), stages.len());
                }
                stages.push(stage);
            }
            "USER" => {
                if let Some(stage) = stages.last_mut() {
                    stage.set_user(&instruction.rest);
                }
            }
            "ENV" | "ARG" => {
                if let Some(stage) = stages.last_mut() {
                    set_vars(instruction, &mut stage.vars, &global);
                    if instruction.keyword == "ARG" {
                        let words = shell::raw_words(&instruction.rest);
                        stage.unset.extend(words.into_iter().map(str::to_owned));
                    }
                }
            }
            "ADD" => {
                if let Some(stage) = stages.last_mut()
                    && matches(&URL, &expand(&instruction.rest, &stage.vars))
                {
                    stage.url_adds.push(index);
                }
            }
            _ => {}
        }
    }
    stages.pop().unwrap_or_default()
}

/// The command of a `RUN`; the words of an exec form are joined.
fn command_line(instruction: &Instruction) -> Cow<'_, str> {
    let (_, args) = instruction.split_flags();
    serde_json::from_str::<Vec<String>>(args)
        .map_or(Cow::Borrowed(args), |words| Cow::Owned(words.join(" ")))
}

/// What one instruction of the runtime stage breaks.
fn instruction_problem(
    instruction: &Instruction,
    minimal: bool,
    no_shell: bool,
    adds_url: bool,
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
            if matches(&INSTALL, &command_line(instruction))
                || shell_bodies(instruction)
                    .iter()
                    .any(|body| matches(&INSTALL, body)) =>
        {
            Some((
                Rule::RuntimeInstall,
                "package install in the runtime stage".to_owned(),
            ))
        }
        "ADD" if adds_url => Some((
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
    let last = last_stage(file);
    let base = &last.image;
    let minimal = matches(&MINIMAL, base)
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
    let root = match &last.user {
        Some(User::Root) => Some("runtime stage runs as root".to_owned()),
        Some(User::Unset(name)) => Some(format!(
            "runtime stage runs as {name}, which has no value in this file, so it may be root"
        )),
        None if !(minimal && base.contains("nonroot")) => {
            Some("runtime stage runs as root".to_owned())
        }
        Some(User::Other) | None => None,
    };
    if let Some(detail) = root {
        found.push((from_index, Rule::RuntimeRoot, detail, None));
    }
    for (offset, instruction) in stage.iter().enumerate() {
        let adds_url = last.url_adds.contains(&(from_index + 1 + offset));
        if let Some((rule, detail)) =
            instruction_problem(instruction, minimal, has_no_shell(base), adds_url)
        {
            let edit = (rule == Rule::ShellForm)
                .then(|| exec_form(instruction))
                .flatten();
            found.push((from_index + 1 + offset, rule, detail, edit));
        }
    }
    found
}
