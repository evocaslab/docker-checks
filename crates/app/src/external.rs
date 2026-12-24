//! Run `docker buildx build --check` and hadolint, and read their JSON.

use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

use crate::findings::Item;

/// What a tool gave for one file.
pub enum Answer {
    Ran(Vec<Item>),
    Missing,
    Failed(String),
}

/// An external checker.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Buildx,
    Hadolint,
}

impl Tool {
    pub const ALL: [Self; 2] = [Self::Buildx, Self::Hadolint];

    /// The name in output.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Buildx => "buildkit",
            Self::Hadolint => "hadolint",
        }
    }

    /// The command a user would recognise.
    pub const fn command(self) -> &'static str {
        match self {
            Self::Buildx => "docker buildx build --check",
            Self::Hadolint => "hadolint",
        }
    }
}

/// Which external tools to run.
#[derive(Clone, Copy)]
pub struct Tools {
    pub buildx: bool,
    pub hadolint: bool,
}

impl Tools {
    pub const fn runs(self, tool: Tool) -> bool {
        match tool {
            Tool::Buildx => self.buildx,
            Tool::Hadolint => self.hadolint,
        }
    }

    pub fn wanted(self) -> impl Iterator<Item = Tool> {
        Tool::ALL.into_iter().filter(move |tool| self.runs(*tool))
    }
}

fn command(tool: Tool, path: &Path) -> Command {
    // A file named like an option must stay a file.
    let file = if path.as_os_str().to_string_lossy().starts_with('-') {
        Path::new(".").join(path)
    } else {
        path.to_owned()
    };
    match tool {
        Tool::Buildx => {
            let context = file
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let mut command = Command::new("docker");
            command
                .args(["buildx", "build", "--call=check,format=json", "--file"])
                .arg(&file)
                .arg(context);
            command
        }
        Tool::Hadolint => {
            let mut command = Command::new("hadolint");
            command.args(["--format", "json"]).arg(&file);
            command
        }
    }
}

pub fn run(tool: Tool, path: &Path) -> Answer {
    let output = match command(tool, path).output() {
        Ok(output) => output,
        Err(error) if error.kind() == ErrorKind::NotFound => return Answer::Missing,
        Err(error) => return Answer::Failed(error.to_string()),
    };
    let items = serde_json::from_slice::<Value>(&output.stdout)
        .ok()
        .and_then(|json| match tool {
            Tool::Buildx => buildx_items(&json),
            Tool::Hadolint => hadolint_items(&json),
        });
    match items {
        // A non-zero exit without a finding is a failure, never a clean result.
        Some(items) if output.status.success() || !items.is_empty() => Answer::Ran(items),
        _ => Answer::Failed(last_error_line(&output)),
    }
}

fn last_error_line(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map_or_else(
            || format!("no usable output, {}", output.status),
            |line| line.chars().take(200).collect(),
        )
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn line(value: Option<&Value>) -> Option<usize> {
    usize::try_from(value?.as_u64()?).ok()
}

fn start_line(value: &Value) -> Option<usize> {
    line(value.pointer("/location/ranges/0/start/line"))
}

fn buildx_items(json: &Value) -> Option<Vec<Item>> {
    let object = json.as_object()?;
    let warnings = object.get("warnings")?;
    let mut items: Vec<Item> = warnings
        .as_array()
        .into_iter()
        .flatten()
        .map(|warning| Item {
            rule: format!(
                "buildkit/{}",
                text(warning, "ruleName").unwrap_or_else(|| "unnamed".to_owned())
            ),
            line: start_line(warning),
            detail: text(warning, "detail")
                .or_else(|| text(warning, "description"))
                .unwrap_or_default(),
            help: text(warning, "url"),
            error: true,
        })
        .collect();
    if let Some(error) = object.get("buildError").filter(|e| !e.is_null()) {
        items.push(Item {
            rule: "buildkit/build-error".to_owned(),
            line: start_line(error),
            detail: text(error, "message").unwrap_or_default(),
            help: None,
            error: true,
        });
    }
    Some(items)
}

fn hadolint_items(json: &Value) -> Option<Vec<Item>> {
    let items = json
        .as_array()?
        .iter()
        .map(|entry| {
            let code = text(entry, "code").unwrap_or_else(|| "unnamed".to_owned());
            let level = text(entry, "level").unwrap_or_default();
            Item {
                rule: format!("hadolint/{code}"),
                line: line(entry.get("line")),
                detail: text(entry, "message").unwrap_or_default(),
                help: None,
                error: matches!(level.as_str(), "error" | "warning"),
            }
        })
        .collect();
    Some(items)
}
