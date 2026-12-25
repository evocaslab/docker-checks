//! `$VAR` and `${VAR:-default}` expansion with the `ARG` defaults and `ENV` values of a Dockerfile.

use std::collections::HashMap;

/// Variable name to value.
pub type Vars = HashMap<String, String>;

/// Expand the variables of `text`; an unknown one stays as written.
pub fn expand(text: &str, vars: &Vars) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        let (name, fallback, length) = read_reference(after);
        let value = vars.get(name).map(String::as_str).or(fallback);
        if let Some(value) = value.filter(|_| !name.is_empty()) {
            out.push_str(value);
        } else {
            out.push('$');
            out.push_str(after.get(..length).unwrap_or_default());
        }
        rest = after.get(length..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// The name, the `:-` default and the length of the reference at the start of `text` (after the `$`).
fn read_reference(text: &str) -> (&str, Option<&str>, usize) {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if let Some(inner) = text.strip_prefix('{') {
        let Some((body, _)) = inner.split_once('}') else {
            return ("", None, 0);
        };
        let end = body.find(|c| !is_name(c)).unwrap_or(body.len());
        let (name, tail) = body.split_at(end);
        let fallback = tail.strip_prefix(":-").or_else(|| tail.strip_prefix('-'));
        return (name, fallback, body.len() + 2);
    }
    let end = text.find(|c| !is_name(c)).unwrap_or(text.len());
    (text.split_at(end).0, None, end)
}

#[cfg(test)]
#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "`${VAR}` is the Dockerfile syntax under test"
)]
mod tests {
    use super::*;

    #[test]
    fn the_operators_of_a_reference_are_followed() {
        let vars = Vars::from([
            ("E".to_owned(), String::new()),
            ("S".to_owned(), "r".to_owned()),
        ]);
        assert_eq!(expand("${E:-d}|${E-d}|${U-d}", &vars), "d||d");
        assert_eq!(
            expand("${S:+$S/}x|${E:+y}x|${E+y}|${S+y}", &vars),
            "r/x|x|y|y"
        );
        assert_eq!(expand("${U:+y}|${S%r}", &vars), "${U:+y}|${S%r}");
    }

    #[test]
    fn expands_known_names_and_defaults_and_keeps_the_rest() {
        let vars = Vars::from([("A".to_owned(), "x".to_owned())]);
        assert_eq!(
            expand("$A/${A}/${B:-y}/$B/${B}/$", &vars),
            "x/x/y/$B/${B}/$"
        );
    }
}
