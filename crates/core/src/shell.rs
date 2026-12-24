//! Just enough shell word splitting to find which program a `RUN` starts.

/// The end (byte offset) of the first word of `text`, quotes respected.
pub fn word_end(text: &str) -> usize {
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' && quote != Some('\'') {
            escaped = true;
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c.is_whitespace() {
            return i;
        }
    }
    text.len()
}

/// The words of `text` with their quotes kept.
pub fn raw_words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let (word, tail) = rest.split_at(word_end(rest));
        words.push(word);
        rest = tail.trim_start();
    }
    words
}

/// The words being collected while a script is split.
#[derive(Default)]
struct Splitter {
    commands: Vec<Vec<String>>,
    words: Vec<String>,
    word: Option<String>,
}

impl Splitter {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_default().push(c);
    }

    fn end_word(&mut self) {
        self.words.extend(self.word.take());
    }

    fn end_command(&mut self) {
        self.end_word();
        if !self.words.is_empty() {
            self.commands.push(std::mem::take(&mut self.words));
        }
    }

    /// An unquoted separator character; `${VAR}` and `2>&1` are not separators.
    fn separator(&mut self, c: char) {
        let in_word = self.word.as_deref().is_some_and(|w| {
            (c == '{' && w.ends_with('$'))
                || (c == '}' && w.contains("${"))
                || (c == '&' && w.ends_with('>'))
        });
        if in_word {
            self.push(c);
        } else {
            self.end_command();
        }
    }
}

/// The simple commands of a shell script: split at `&&`, `||`, `;`, `|`, `&`, newlines and grouping characters,
/// quotes removed, comments skipped.
pub fn commands(script: &str) -> Vec<Vec<String>> {
    let mut split = Splitter::default();
    let mut quote = None;
    let mut chars = script.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' {
                split.word.get_or_insert_default().extend(chars.next());
            } else {
                split.push(c);
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                split.word.get_or_insert_default();
            }
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(next) => split.push(next),
            },
            '#' if split.word.is_none() => while chars.next_if(|&n| n != '\n').is_some() {},
            ' ' | '\t' | '\r' => split.end_word(),
            '&' | '|' | ';' | '\n' | '(' | ')' | '{' | '}' => split.separator(c),
            _ => split.push(c),
        }
    }
    split.end_command();
    split.commands
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_at_the_operators_and_keeps_quoted_text_together() {
        let got = commands("A=1 cargo build && echo 'uv sync; x' | cat # npm ci\nls ${X} 2>&1");
        assert_eq!(
            got,
            [
                vec!["A=1", "cargo", "build"],
                vec!["echo", "uv sync; x"],
                vec!["cat"],
                vec!["ls", "${X}", "2>&1"],
            ]
        );
    }
}
