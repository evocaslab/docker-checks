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
        let (name, operator, length) = read_reference(after);
        let value = vars.get(name).map(String::as_str);
        if let Some(value) = resolve(value, operator, vars).filter(|_| !name.is_empty()) {
            out.push_str(&value);
        } else {
            out.push('$');
            out.push_str(after.get(..length).unwrap_or_default());
        }
        rest = after.get(length..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// What a reference stands for; `None` leaves it as written.
fn resolve(value: Option<&str>, operator: &str, vars: &Vars) -> Option<String> {
    let word = |prefix: &str| operator.strip_prefix(prefix).map(|word| expand(word, vars));
    let filled = value.filter(|value| !value.is_empty());
    if let Some(default) = word(":-") {
        return Some(filled.map_or(default, str::to_owned));
    }
    if let Some(default) = word("-") {
        return Some(value.map_or(default, str::to_owned));
    }
    // an unknown variable may still be set at build time, so its alternative is not decided here
    if let Some(other) = word(":+") {
        return value.map(|value| {
            if value.is_empty() {
                String::new()
            } else {
                other
            }
        });
    }
    if let Some(other) = word("+") {
        return value.map(|_| other);
    }
    // trimming and replacing (`#`, `%`, `/`) are not worked out: the plain value stands in
    let plain = operator.is_empty()
        || operator.starts_with(['?', '#', '%', '/'])
        || operator.starts_with(":?");
    value.filter(|_| plain).map(str::to_owned)
}

/// The name, the operator with its word and the length of the reference at the start of `text` (after the `$`).
fn read_reference(text: &str) -> (&str, &str, usize) {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if let Some(inner) = text.strip_prefix('{') {
        // the `}` that closes this reference: a nested `${` needs its own first, a lone `{` is plain text
        let mut depth = 1_usize;
        let mut prev = ' ';
        let Some((close, _)) = inner.char_indices().find(|&(_, c)| {
            if c == '{' && prev == '$' {
                depth = depth.saturating_add(1);
            }
            if c == '}' {
                depth = depth.saturating_sub(1);
            }
            prev = c;
            depth == 0
        }) else {
            return ("", "", 0);
        };
        let (body, _) = inner.split_at(close);
        let end = body.find(|c| !is_name(c)).unwrap_or(body.len());
        let (name, tail) = body.split_at(end);
        return (name, tail, body.len() + 2);
    }
    let end = text.find(|c| !is_name(c)).unwrap_or(text.len());
    (text.split_at(end).0, "", end)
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
        assert_eq!(expand("${U:+y}|${S%r}|${U#v}", &vars), "${U:+y}|r|${U#v}");
    }

    #[test]
    fn a_nested_reference_closes_before_the_outer_one() {
        let unset = Vars::new();
        let set = Vars::from([("A".to_owned(), "x".to_owned())]);
        assert_eq!(expand("${A:-${B:-scratch}}", &set), "x");
        assert_eq!(expand("${A:-${B:-scratch}}", &unset), "scratch");
        // a `{` without `$` opens nothing
        assert_eq!(expand("${A:-{}", &set), "x");
        assert_eq!(expand("${A:-{}", &unset), "{");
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
