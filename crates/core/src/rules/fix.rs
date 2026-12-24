//! The edits that fix findings: byte ranges of the source, so that everything else stays as it was.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Finding, Scan};
use crate::parse::Instruction;
use crate::policy::Autofix;

/// One change to the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// The bytes it replaces; empty for an insertion.
    pub(super) at: Range<usize>,
    pub(super) change: Change,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    Text(String),
    /// An id for the cache at `target`; `prefix` is `,id=` or empty.
    CacheId {
        prefix: &'static str,
        target: String,
    },
}

/// Characters that make a shell do more than split words.
const SHELL_SYNTAX: &[char] = &[
    '$', '`', '\\', '"', '\'', '|', '&', ';', '<', '>', '(', ')', '*', '?', '[', ']', '{', '}',
    '~', '#', '=',
];
const BUILTINS: &[&str] = &[
    "exec", "cd", "source", ".", "export", "set", "ulimit", "umask", "trap", "eval",
];

/// The exec form of a plain shell-form `ENTRYPOINT` or `CMD` on one line.
pub(super) fn exec_form(instruction: &Instruction) -> Option<Edit> {
    let rest = &instruction.rest;
    let words: Vec<&str> = rest.split_whitespace().collect();
    let plain = !rest.contains(SHELL_SYNTAX)
        && instruction.heredocs.is_empty()
        && words.first().is_some_and(|w| !BUILTINS.contains(w));
    let start = instruction.source_at(0)?;
    let end = instruction.source_at(rest.len().checked_sub(1)?)? + 1;
    // A longer source range means a continuation, whose comments an edit would lose.
    if !plain || end - start != rest.len() {
        return None;
    }
    let array = serde_json::to_string(&words)
        .ok()?
        .replace("\",\"", "\", \"");
    Some(Edit {
        at: start..end,
        change: Change::Text(array),
    })
}

/// A name usable in a cache id.
fn slug(text: &str) -> String {
    let lower: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_') {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    lower
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

impl Finding {
    /// The line that an unsafe fix would write, to show; `text` is what the scan read.
    #[must_use]
    pub fn suggestion(&self, text: &str) -> Option<String> {
        if self.rule.entry().autofix != Autofix::Unsafe {
            return None;
        }
        let Edit {
            at,
            change: Change::Text(new),
        } = self.edit.as_ref()?
        else {
            return None;
        };
        let start = text.get(..at.start)?.rfind('\n').map_or(0, |i| i + 1);
        let end = text
            .get(at.end..)?
            .find('\n')
            .map_or(text.len(), |i| at.end + i);
        let line = format!(
            "{}{new}{}",
            text.get(start..at.start)?,
            text.get(at.end..end)?
        );
        Some(line.trim().to_owned())
    }
}

impl Scan {
    /// `text`, which this scan read, with the safe fixes for the findings `kept`, and how many findings they fix.
    /// `name` names the project in new cache ids.
    #[must_use]
    pub fn fixed(&self, text: &str, kept: &[Finding], name: &str) -> (String, usize) {
        let name = slug(name);
        let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
        let chosen: Vec<&Edit> = kept
            .iter()
            .filter(|finding| finding.rule.entry().autofix == Autofix::Safe)
            .filter_map(|finding| finding.edit.as_ref())
            .collect();
        for edit in &chosen {
            if let Change::CacheId { target, .. } = &edit.change {
                *ids.entry(target.as_str()).or_default() += 1;
            }
        }
        // Mounts without an id share a cache by their target: all of them get the id, or none does.
        let whole = |target: &str| !name.is_empty() && ids.get(target) == self.unnamed.get(target);
        let mut edits: Vec<(Range<usize>, String)> = chosen
            .into_iter()
            .filter_map(|edit| match &edit.change {
                Change::Text(new) => Some((edit.at.clone(), new.clone())),
                Change::CacheId { prefix, target } => whole(target).then(|| {
                    let middle = if ids.len() > 1 {
                        format!("-{}", slug(target))
                    } else {
                        String::new()
                    };
                    (edit.at.clone(), format!("{prefix}{name}{middle}-target"))
                }),
            })
            .collect();
        edits.sort_by_key(|(at, _)| at.start);
        let mut out = String::with_capacity(text.len());
        let (mut done, mut count) = (0, 0);
        for (at, new) in edits {
            let Some(before) = text.get(done..at.start) else {
                continue;
            };
            out.push_str(before);
            out.push_str(&new);
            done = at.end;
            count += 1;
        }
        out.push_str(text.get(done..).unwrap_or_default());
        (out, count)
    }
}
