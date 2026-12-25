//! Compose's error messages can quote the text they could not read, an env file line included.

/// Words after which a quoted text is the name of a thing, not its content.
const NAMES: [&str; 9] = [
    "service",
    "network",
    "volume",
    "secret",
    "config",
    "profile",
    "properties",
    "property",
    "key",
];
const LONGEST: usize = 200;

/// The part of one error line that is safe to print: quoted text is replaced, and an env file's line is cut off.
#[must_use]
pub fn redact(line: &str) -> String {
    let line = line.trim();
    // `failed to read <env file>: line N: <what, with the line itself>`
    if let Some(rest) = line.strip_prefix("failed to read ") {
        let file = rest.split(": ").next().unwrap_or_default();
        return format!("failed to read {file}");
    }
    let mut out = String::new();
    let mut chars = line.chars();
    let mut before = ' ';
    while let Some(c) = chars.next() {
        let opens = matches!(c, '"' | '`') || (c == '\'' && !before.is_alphanumeric());
        before = c;
        if !opens {
            out.push(c);
            continue;
        }
        let named = out
            .split_whitespace()
            .next_back()
            .is_some_and(|word| NAMES.contains(&word));
        let inside: String = chars.by_ref().take_while(|&next| next != c).collect();
        out.push(c);
        out.push_str(if named { &inside } else { "…" });
        out.push(c);
    }
    // What follows these is the text of an env file.
    for marker in ["unexpected character", "unterminated quoted value"] {
        if let Some(at) = out.find(marker) {
            out.truncate(at + marker.len());
        }
    }
    // `invalid <thing>: <the text>`
    if let Some(at) = out.find("invalid ")
        && let Some(colon) = out.get(at..).and_then(|rest| rest.find(": "))
    {
        out.truncate(at + colon);
    }
    out.chars().take(LONGEST).collect()
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn quoted_text_and_env_lines_do_not_pass() {
        for line in [
            r#"failed to read /p/i.env: line 1: unexpected character "$" in variable name "A $=hunter2""#,
            "yaml: line 5: unknown anchor 'hunter2' referenced",
            "cannot unmarshal !!str `hunter2` into map",
            "invalid containerPort: hunter2",
            r#"unterminated "hunter2"#,
        ] {
            assert!(!redact(line).contains("hunter2"), "{}", redact(line));
        }
    }

    #[test]
    fn names_and_plain_messages_stay() {
        let line = r#"service "web" depends on undefined service "db": invalid compose project"#;
        assert_eq!(redact(line), line);
        assert_eq!(
            redact("services.web.environment must be a mapping"),
            "services.web.environment must be a mapping"
        );
    }
}
