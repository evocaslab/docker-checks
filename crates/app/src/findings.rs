//! What one run found, from the own rules and the external tools alike.

use std::path::{Path, PathBuf};

use docker_checks_core::{Ignored, analyze};

use crate::external::{self, Tool, Tools};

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

/// What an external tool gave for one file.
pub enum External {
    Ran(Vec<Item>),
    /// The tool is not installed.
    Missing,
    /// The tool ran and gave no usable answer.
    Failed(String),
}

/// The results for one file.
pub struct FileResult {
    pub path: PathBuf,
    /// The own rules, or why the file could not be read.
    pub own: Result<Own, String>,
    pub external: Vec<(Tool, External)>,
}

pub struct Own {
    pub items: Vec<Item>,
    pub ignored: Vec<Ignored>,
}

/// All results of one run.
pub struct Run {
    pub files: Vec<FileResult>,
    pub tools: Tools,
}

impl FileResult {
    /// Every finding, own and external, by line.
    pub fn items(&self) -> Vec<&Item> {
        let own = self.own.iter().flat_map(|own| &own.items);
        let external = self.external.iter().flat_map(|(_, result)| match result {
            External::Ran(items) => items.as_slice(),
            External::Missing | External::Failed(_) => &[],
        });
        let mut items: Vec<&Item> = own.chain(external).collect();
        items.sort_by_key(|item| item.line);
        items
    }
}

impl Run {
    /// 2 when a file cannot be read, else 1 on findings, else 2 when a wanted tool did not run.
    pub fn exit_code(&self) -> u8 {
        let unread = self.files.iter().any(|file| file.own.is_err());
        let found = self
            .files
            .iter()
            .any(|file| file.items().iter().any(|item| item.error));
        let unchecked = self.files.iter().any(|file| {
            file.external
                .iter()
                .any(|(_, result)| !matches!(result, External::Ran(_)))
        });
        match (unread, found, unchecked) {
            (false, true, _) => 1,
            (false, false, false) => 0,
            _ => 2,
        }
    }
}

fn own(path: &Path) -> Result<Own, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let report = analyze(&text).map_err(|e| e.to_string())?;
    let items = report
        .findings
        .into_iter()
        .map(|finding| Item {
            rule: finding.rule.id().to_owned(),
            line: Some(finding.line),
            detail: finding.detail,
            help: Some(finding.rule.fix().to_owned()),
            error: true,
        })
        .collect();
    Ok(Own {
        items,
        ignored: report.ignored,
    })
}

pub fn check_file(path: &Path, tools: Tools) -> FileResult {
    let own = own(path);
    let external = if path.is_file() {
        tools
            .wanted()
            .map(|tool| (tool, external::run(tool, path)))
            .collect()
    } else {
        Vec::new()
    };
    FileResult {
        path: path.to_owned(),
        own,
        external,
    }
}
