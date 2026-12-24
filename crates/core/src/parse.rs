//! A small Dockerfile parser: instructions with their line numbers, continuations joined and heredocs collected.
//!
//! It does not validate the instructions (that is `docker build --check`'s job); it only has to find them reliably.
//! Why not a crate: `parse-dockerfile` 0.1.9 rejects a heredoc that is not the first word (`RUN python3 <<EOF`,
//! `RUN cat <<EOF > file`), and `dockerfile-parser` 0.9.0 has no heredocs.

use std::iter::Zip;
use std::ops::RangeFrom;
use std::str::Lines;

use crate::shell;

/// Why a file cannot be read as a Dockerfile.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// A heredoc has no terminator line.
    #[error("line {line}: heredoc {name} is not terminated")]
    Heredoc {
        /// The line of the instruction.
        line: usize,
        /// The heredoc's terminator word.
        name: String,
    },
}

/// The body of one heredoc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heredoc {
    /// The 1-based line of the first body line.
    pub line: usize,
    /// The body lines joined with newlines, without the terminator.
    pub body: String,
}

/// One instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    /// The 1-based line it starts on.
    pub line: usize,
    /// The last line of the instruction itself (heredoc bodies excluded).
    pub end_line: usize,
    /// The keyword in upper case.
    pub keyword: String,
    /// Everything after the keyword, continuation lines joined with a space.
    pub rest: String,
    /// The heredoc bodies, in order.
    pub heredocs: Vec<Heredoc>,
    /// Where the pieces of the logical line sit in the source.
    segments: Vec<Segment>,
    /// Where `rest` starts in the logical line.
    rest_start: usize,
}

/// One piece of a logical line: where it starts there and in the source, and its length, all in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Segment {
    at: usize,
    source: usize,
    len: usize,
}

impl Instruction {
    /// The position in the source of the byte at `at` of `rest`; `None` for a joining space.
    #[must_use]
    pub fn source_at(&self, at: usize) -> Option<usize> {
        let at = at + self.rest_start;
        self.segments
            .iter()
            .find(|s| (s.at..s.at + s.len).contains(&at))
            .map(|s| s.source + (at - s.at))
    }

    /// The leading `--flag` words and the text after them.
    #[must_use]
    pub fn split_flags(&self) -> (Vec<&str>, &str) {
        let mut flags = Vec::new();
        let mut rest = self.rest.trim_start();
        while rest.starts_with("--") {
            let (flag, tail) = rest.split_at(shell::word_end(rest));
            flags.push(flag);
            rest = tail.trim_start();
        }
        (flags, rest)
    }
}

/// A parsed Dockerfile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dockerfile {
    /// The source lines.
    pub lines: Vec<String>,
    /// The instructions in order.
    pub instructions: Vec<Instruction>,
}

/// Source lines with their 1-based numbers.
type Numbered<'a> = Zip<Lines<'a>, RangeFrom<usize>>;

/// The escape character of the `# escape=` parser directive, `\` by default.
fn escape_char(text: &str) -> char {
    for line in text.lines() {
        let Some(comment) = line.trim().strip_prefix('#') else {
            break;
        };
        let Some((key, value)) = comment.split_once('=') else {
            break;
        };
        if key.trim().eq_ignore_ascii_case("escape") {
            return if value.trim() == "`" { '`' } else { '\\' };
        }
    }
    '\\'
}

/// True for an empty line or a comment line.
fn is_skipped(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with('#')
}

/// A logical line, the number of its last source line and where its pieces come from.
struct Logical {
    text: String,
    end_line: usize,
    segments: Vec<Segment>,
}

/// The logical line that starts at `first`; `source` is the whole file, which the lines are slices of.
fn join_continuations(
    source: &str,
    first: &str,
    line: usize,
    escape: char,
    rest: &mut Numbered<'_>,
) -> Logical {
    let mut part = first.trim();
    let mut joined: Vec<&str> = Vec::new();
    let mut end_line = line;
    while let Some(stripped) = part.strip_suffix(escape) {
        joined.push(stripped.trim());
        // Docker drops comment lines and empty lines inside a continuation.
        let Some((next, number)) = rest.find(|(l, _)| !is_skipped(l)) else {
            part = "";
            break;
        };
        part = next.trim();
        end_line = number;
    }
    joined.push(part);
    let whole = joined.join(" ");
    let lead = whole.len() - whole.trim_start().len();
    let mut segments = Vec::new();
    let mut at = 0;
    for piece in joined {
        // An empty piece may not be a slice of the source.
        if let Some(offset) = piece.as_ptr().addr().checked_sub(source.as_ptr().addr())
            && !piece.is_empty()
            && at >= lead
        {
            segments.push(Segment {
                at: at - lead,
                source: offset,
                len: piece.len(),
            });
        }
        at += piece.len() + 1;
    }
    Logical {
        text: whole.trim().to_owned(),
        end_line,
        segments,
    }
}

/// The heredoc terminators that `rest` opens, with whether leading tabs are stripped.
fn heredoc_openers(rest: &str) -> Vec<(String, bool)> {
    shell::raw_words(rest)
        .iter()
        .filter_map(|word| {
            let word = word.trim_start_matches(|c: char| c.is_ascii_digit());
            let name = word.strip_prefix("<<")?;
            let (name, strip_tabs) = name.strip_prefix('-').map_or((name, false), |n| (n, true));
            let name = name.trim_matches(['"', '\'']);
            let valid = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
            valid.then(|| (name.to_owned(), strip_tabs))
        })
        .collect()
}

/// Consume the heredoc bodies of one instruction.
fn read_heredocs(
    keyword: &str,
    rest: &str,
    line: usize,
    lines: &mut Numbered<'_>,
) -> Result<Vec<Heredoc>, ParseError> {
    let body_of = match keyword {
        "RUN" | "COPY" | "ADD" => rest,
        "ONBUILD" => rest
            .split_once(char::is_whitespace)
            .map_or("", |(_, tail)| tail),
        _ => "",
    };
    // The exec form is JSON and opens no heredoc.
    if body_of.trim_start().starts_with('[') {
        return Ok(Vec::new());
    }
    let mut heredocs = Vec::new();
    for (name, strip_tabs) in heredoc_openers(body_of) {
        let mut body = Vec::new();
        let mut body_line = None;
        loop {
            let Some((next, number)) = lines.next() else {
                return Err(ParseError::Heredoc { line, name });
            };
            let next = if strip_tabs {
                next.trim_start_matches('\t')
            } else {
                next
            };
            if next == name {
                break;
            }
            body_line.get_or_insert(number);
            body.push(next);
        }
        heredocs.push(Heredoc {
            line: body_line.unwrap_or(line),
            body: body.join("\n"),
        });
    }
    Ok(heredocs)
}

/// Parse `text`.
///
/// # Errors
///
/// [`ParseError`] for a heredoc without its terminator.
pub fn parse(text: &str) -> Result<Dockerfile, ParseError> {
    let escape = escape_char(text);
    let mut instructions = Vec::new();
    let mut lines = text.lines().zip(1..);
    while let Some((raw, line)) = lines.next() {
        if is_skipped(raw) {
            continue;
        }
        let Logical {
            text: logical,
            end_line,
            segments,
        } = join_continuations(text, raw, line, escape, &mut lines);
        let (keyword, tail) = logical
            .split_once(char::is_whitespace)
            .unwrap_or((&logical, ""));
        let keyword = keyword.to_ascii_uppercase();
        let rest = tail.trim().to_owned();
        let rest_start = logical.len() - tail.trim_start().len();
        let heredocs = read_heredocs(&keyword, &rest, line, &mut lines)?;
        instructions.push(Instruction {
            line,
            end_line,
            keyword,
            rest,
            heredocs,
            segments,
            rest_start,
        });
    }
    Ok(Dockerfile {
        lines: text.lines().map(str::to_owned).collect(),
        instructions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(usize, String, String)> {
        parse(text)
            .unwrap()
            .instructions
            .into_iter()
            .map(|i| (i.line, i.keyword, i.rest))
            .collect()
    }

    #[test]
    fn joins_continuations_and_drops_comments_inside_them() {
        let got = kinds("# c\nRUN a && \\\n  # why\n\n  b\nuser 1\n");
        assert_eq!(
            got,
            [
                (2, "RUN".to_owned(), "a && b".to_owned()),
                (6, "USER".to_owned(), "1".to_owned())
            ]
        );
    }

    #[test]
    fn follows_the_escape_directive() {
        let got = kinds("# escape=`\nRUN a `\n b\n");
        assert_eq!(got, [(2, "RUN".to_owned(), "a b".to_owned())]);
    }

    #[test]
    fn collects_heredocs_wherever_they_start() {
        let file = parse(
            "RUN python3 <<EOF\nprint(1)\nEOF\nRUN cat <<-A > /x && <<\"B\" cat\n\tx\n\tA\ny\nB\nUSER 1\n",
        )
        .unwrap();
        let bodies: Vec<Vec<&str>> = file
            .instructions
            .iter()
            .map(|i| i.heredocs.iter().map(|h| h.body.as_str()).collect())
            .collect();
        assert_eq!(bodies, [vec!["print(1)"], vec!["x", "y"], vec![]]);
        assert_eq!(file.instructions[2].line, 9);
    }

    #[test]
    fn a_shift_or_a_here_string_is_no_heredoc() {
        let got = kinds("RUN echo $((1<<2)) && cat <<< x\nUSER 1\n");
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn refuses_an_unterminated_heredoc() {
        assert_eq!(
            parse("RUN <<EOF\nx\n"),
            Err(ParseError::Heredoc {
                line: 1,
                name: "EOF".to_owned()
            })
        );
    }

    #[test]
    fn splits_the_leading_flags() {
        let file = parse("RUN --mount=type=cache,target=/c --network=none  uv sync\n").unwrap();
        let (flags, args) = file.instructions[0].split_flags();
        assert_eq!(flags, ["--mount=type=cache,target=/c", "--network=none"]);
        assert_eq!(args, "uv sync");
    }
}
