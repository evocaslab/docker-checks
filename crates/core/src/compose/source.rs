//! The lines of one Compose file: where each service and key is, the comments that skip rules, and `version:`.
//! The merged model has no lines, and only the file itself shows the keys Compose ignores.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use regex::Regex;

use crate::policy::Comment;

static IGNORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"#\s*docker-checks:\s*ignore=([A-Za-z0-9/_,-]+)(?:[ \t]+added=(\d{4}-\d{2}-\d{2}))?(?:[ \t]+(\S.*))?",
    )
    .ok()
});

/// The obsolete top-level `version` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    /// The 1-based line.
    pub line: usize,
    /// The line can be removed alone: a plain value on it, and no anchor others use.
    pub removable: bool,
}

#[derive(Debug, Clone, Default)]
struct Declared {
    line: usize,
    keys: BTreeMap<String, usize>,
}

/// What the lines of one file say.
#[derive(Debug, Clone, Default)]
pub struct Source {
    /// The comments that skip rules.
    pub comments: Vec<Comment>,
    /// Each top-level `version` key.
    pub versions: Vec<Version>,
    /// The file is written as one flow mapping (JSON), whose keys this reader does not see.
    pub flow: bool,
    include: bool,
    has_services: bool,
    services: BTreeMap<String, Declared>,
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn blank(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with('#')
}

/// The key of a `key: value` line, without quotes, and what follows it.
fn key(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with('-') || line.starts_with('#') {
        return None;
    }
    let (key, value) = match line.split_once(": ") {
        Some(split) => split,
        None => (line.strip_suffix(':')?, ""),
    };
    Some((key.trim_end().trim_matches(['"', '\'']), value.trim()))
}

/// The last line of the block that the line at `from` opens.
fn block_end(lines: &[&str], from: usize) -> usize {
    let Some(first) = lines.get(from) else {
        return from;
    };
    let own = indent(first);
    let item = first.trim_start().starts_with('-');
    let mut end = from;
    for (at, line) in lines.iter().enumerate().skip(from + 1) {
        if blank(line) {
            continue;
        }
        // A sequence may stand at the indent of its key.
        let inside = indent(line) > own
            || (!item && indent(line) == own && line.trim_start().starts_with('-'));
        if !inside {
            break;
        }
        end = at;
    }
    end
}

fn comments(lines: &[&str]) -> Vec<Comment> {
    let mut found = Vec::new();
    for (at, text) in lines.iter().enumerate() {
        let Some(ignore) = IGNORE.as_ref().and_then(|re| re.captures(text)) else {
            continue;
        };
        // Above a key: the comment block ends on the line before it. After a key: on the same line.
        let target = if text.trim_start().starts_with('#') {
            lines
                .iter()
                .enumerate()
                .skip(at + 1)
                .find(|(_, line)| !line.trim_start().starts_with('#'))
                .filter(|(_, line)| !line.trim().is_empty())
                .map(|(to, _)| to)
        } else {
            Some(at)
        };
        let covers = target.map_or(RangeInclusive::new(1, 0), |to| {
            to + 1..=block_end(lines, to) + 1
        });
        let group = |n| ignore.get(n).map(|m| m.as_str().trim().to_owned());
        found.push(Comment {
            line: at + 1,
            covers,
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
    }
    found
}

impl Source {
    /// Read the text of one file. It never fails: whether the file parses is Compose's to say.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
        let mut source = Self {
            comments: comments(&lines),
            flow: lines
                .iter()
                .find(|l| !blank(l) && !l.starts_with("---"))
                .is_some_and(|l| l.trim_start().starts_with('{')),
            ..Self::default()
        };
        let mut in_services = false;
        let mut service: Option<String> = None;
        let (mut at_service, mut at_key) = (None, None);
        for (at, line) in lines.iter().enumerate() {
            if blank(line) {
                continue;
            }
            let depth = indent(line);
            if depth == 0 {
                in_services = key(line).is_some_and(|(name, _)| name == "services");
                source.has_services |= in_services;
                (service, at_service, at_key) = (None, None, None);
                source.include |= key(line).is_some_and(|(name, _)| name == "include");
                if let Some(("version", value)) = key(line) {
                    let alone = block_end(&lines, at) == at;
                    // Only a version number: the diff prints the line it removes.
                    let number = value
                        .split_once(" #")
                        .map_or(value, |(before, _)| before)
                        .trim()
                        .trim_matches(['"', '\'']);
                    let plain = !number.is_empty()
                        && number.chars().all(|c| c.is_ascii_digit() || c == '.');
                    source.versions.push(Version {
                        line: at + 1,
                        removable: alone && plain,
                    });
                }
                continue;
            }
            if !in_services {
                continue;
            }
            let services_depth = *at_service.get_or_insert(depth);
            if depth == services_depth {
                service = key(line).map(|(name, _)| name.to_owned());
                at_key = None;
                if let Some(name) = &service {
                    source.services.entry(name.clone()).or_default().line = at + 1;
                }
            } else if depth > services_depth
                && depth == *at_key.get_or_insert(depth)
                && let (Some(name), Some((attribute, _))) = (&service, key(line))
                && let Some(declared) = source.services.get_mut(name)
            {
                declared.keys.insert(attribute.to_owned(), at + 1);
            }
        }
        source
    }

    /// The file has `services` or `include`, or is a flow mapping whose keys are not seen here.
    #[must_use]
    pub const fn is_compose(&self) -> bool {
        self.has_services || self.include || self.flow
    }

    /// The file brings in other files, so its model is a merge: `include`, or `extends` in a service.
    #[must_use]
    pub fn merges(&self) -> bool {
        self.include
            || self
                .services
                .values()
                .any(|declared| declared.keys.contains_key("extends"))
    }

    /// The line that declares `service`.
    #[must_use]
    pub fn service(&self, service: &str) -> Option<usize> {
        self.services.get(service).map(|declared| declared.line)
    }

    /// The line of one key of `service`.
    #[must_use]
    pub fn attribute(&self, service: &str, key: &str) -> Option<usize> {
        self.services.get(service)?.keys.get(key).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::Source;

    #[test]
    fn services_keys_comments_and_version_have_lines() {
        let text = "version: \"3\"\nservices:\n  # docker-checks: ignore=compose-limits small tool\n  web:\n    \
                    ports:\n    - 80:80\n    environment:\n      ports: x\n  'db':\n    image: a # docker-checks: \
                    ignore=compose-ready local\nvolumes:\n  web:\n";
        let source = Source::read(text);
        assert_eq!(source.versions.len(), 1);
        assert!(source.versions.iter().all(|v| v.removable && v.line == 1));
        assert_eq!(source.service("web"), Some(4));
        assert_eq!(source.attribute("web", "ports"), Some(5));
        assert_eq!(source.service("db"), Some(9));
        let covers: Vec<_> = source.comments.iter().map(|c| c.covers.clone()).collect();
        assert_eq!(covers, [4..=8, 10..=10]);
    }

    #[test]
    fn a_version_with_an_anchor_or_on_more_lines_is_not_removed() {
        for text in [
            "version: &v \"3\"\n",
            "version: >\n  3\n",
            "version:\n  '3'\n",
        ] {
            let source = Source::read(text);
            assert!(source.versions.iter().all(|v| !v.removable), "{text}");
            assert_eq!(source.versions.len(), 1, "{text}");
        }
        assert!(Source::read("{\"version\": \"3\"}\n").flow);
        assert!(Source::read("  {\n    \"services\": {}\n  }\n").is_compose());
        let spaced = Source::read("version : '3'\n");
        assert!(spaced.versions.iter().all(|v| v.removable));
        assert_eq!(spaced.versions.len(), 1);
        assert!(Source::read("include:\n  - a.yaml\n").merges());
        assert!(Source::read("services:\n  a:\n    extends: b\n").merges());
        assert!(!Source::read("services:\n  a:\n    image: b\n").merges());
        assert!(!Source::read("version: hunter2\n").versions[0].removable);
        assert!(!Source::read("rules:\n  - id: a\n").is_compose());
        assert!(Source::read("services: {}\n").is_compose());
        let nested = Source::read("services:\n  version:\n    image: a\n");
        assert_eq!(nested.versions, []);
    }
}
