//! The comments of a Dockerfile that skip rules.
//!
//! `# docker-checks: ignore=<id>[,<id>] [added=YYYY-MM-DD] <reason>` counts in the comment block above an
//! instruction or inside it. The markers `# runtime-base: <reason>` and `# build-cache: <reason>` count on the
//! instruction's first line or the line directly above. A `# runtime-base:` marker on an earlier stage is left
//! alone.

use std::ops::RangeInclusive;
use std::sync::LazyLock;

use regex::Regex;

use super::Rule;
use crate::parse::Dockerfile;
use crate::policy::Comment;

static IGNORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"#\s*docker-checks:\s*ignore=([A-Za-z0-9/_,-]+)(?:[ \t]+added=(\d{4}-\d{2}-\d{2}))?(?:[ \t]+(\S.*))?",
    )
    .ok()
});
static MARKER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"#\s*(runtime-base|build-cache):[ \t]*(.*)$").ok());

const BUILD: [Rule; 5] = [
    Rule::CacheMount,
    Rule::TargetLocked,
    Rule::TargetId,
    Rule::BasePin,
    Rule::AptDockerClean,
];

/// The lines of the instruction a comment on `line` belongs to; empty when there is none.
fn covered(file: &Dockerfile, line: usize, above: bool) -> RangeInclusive<usize> {
    let attached = |first: usize| {
        if line >= first {
            return true;
        }
        let between = file
            .lines
            .get(line..first.saturating_sub(1))
            .unwrap_or_default();
        if above {
            between.iter().all(|l| l.trim_start().starts_with('#'))
        } else {
            between.is_empty()
        }
    };
    file.instructions
        .iter()
        .find(|i| line <= i.end_line)
        .filter(|i| attached(i.line))
        .map_or(RangeInclusive::new(1, 0), |i| i.line..=i.end_line)
}

/// True for a line of a heredoc body, where `#` is no Dockerfile comment.
fn in_heredoc(file: &Dockerfile, line: usize) -> bool {
    file.instructions.iter().any(|instruction| {
        instruction
            .heredocs
            .iter()
            .any(|doc| (doc.line..doc.line + doc.body.lines().count()).contains(&line))
    })
}

pub(super) fn skips(file: &Dockerfile) -> Vec<Comment> {
    let last_from = file
        .instructions
        .iter()
        .rev()
        .find(|i| i.keyword == "FROM")
        .map(|i| i.line);
    let mut found = Vec::new();
    for (index, text) in file.lines.iter().enumerate() {
        let line = index + 1;
        if in_heredoc(file, line) {
            continue;
        }
        if let Some(ignore) = IGNORE.as_ref().and_then(|re| re.captures(text)) {
            let group = |n| ignore.get(n).map(|m| m.as_str().trim().to_owned());
            found.push(Comment {
                line,
                covers: covered(file, line, true),
                rules: group(1)
                    .unwrap_or_default()
                    .split(',')
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .collect(),
                group: false,
                reason: group(3),
                added: group(2),
            });
        } else if let Some(marker) = MARKER.as_ref().and_then(|re| re.captures(text)) {
            let runtime = marker.get(1).is_some_and(|m| m.as_str() == "runtime-base");
            let rules: &[Rule] = if runtime {
                &[Rule::RuntimeBase]
            } else {
                &BUILD
            };
            let reason = marker.get(2).map(|m| m.as_str().trim().to_owned());
            let covers = covered(file, line, false);
            // Any stage may carry the marker (a build can target it); only the last one is judged.
            let other_stage = runtime
                && !covers.is_empty()
                && !last_from.is_some_and(|from| covers.contains(&from));
            if other_stage {
                continue;
            }
            found.push(Comment {
                line,
                covers,
                rules: rules.iter().map(|rule| rule.id().to_owned()).collect(),
                group: true,
                reason: reason.filter(|r| !r.is_empty()),
                added: None,
            });
        }
    }
    found
}
