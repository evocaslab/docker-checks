//! The edits that fix findings: byte ranges of the source, so that everything else stays as it was.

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
    /// An id for a cache, only ever suggested; the prefix is `,id=` or empty.
    CacheId(&'static str),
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
    // `None` for a continuation, whose comments an edit would lose.
    let at = instruction.span(0, rest.len())?;
    if !plain {
        return None;
    }
    let array = serde_json::to_string(&words)
        .ok()?
        .replace("\",\"", "\", \"");
    Some(Edit {
        at,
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

impl Scan {
    /// The line that the unsafe fix of `finding` would write, to show; `text` is what the scan read and `name`
    /// names the project in a new cache id.
    #[must_use]
    pub fn suggestion(&self, finding: &Finding, text: &str, name: &str) -> Option<String> {
        if finding.rule.entry().autofix != Autofix::Unsafe {
            return None;
        }
        let edit = finding.edit.as_ref()?;
        let new = match &edit.change {
            Change::Text(new) => new.clone(),
            Change::CacheId(prefix) => {
                let id = format!("{}-target", slug(name));
                // A cache already under that id would be merged with this one.
                if slug(name).is_empty() || self.ids.contains(&id) || text.contains(&id) {
                    return None;
                }
                format!("{prefix}{id}")
            }
        };
        let at = &edit.at;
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

    /// `text`, which this scan read, with the safe fixes for the findings `kept`, and how many findings they fix.
    #[must_use]
    pub fn fixed(&self, text: &str, kept: &[Finding]) -> (String, usize) {
        let mut edits: Vec<(&Range<usize>, &String)> = kept
            .iter()
            .filter(|finding| finding.rule.entry().autofix == Autofix::Safe)
            .filter_map(|finding| finding.edit.as_ref())
            .filter_map(|edit| match &edit.change {
                Change::Text(new) => Some((&edit.at, new)),
                Change::CacheId(_) => None,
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
            out.push_str(new);
            done = at.end;
            count += 1;
        }
        out.push_str(text.get(done..).unwrap_or_default());
        (out, count)
    }
}
