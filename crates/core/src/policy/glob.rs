//! Path patterns: `*` matches within one folder, `**` across folders.

fn segment(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => {
            (0..=text.len()).any(|at| segment(rest, text.get(at..).unwrap_or_default()))
        }
        Some((c, rest)) => text
            .split_first()
            .is_some_and(|(t, more)| t == c && segment(rest, more)),
    }
}

fn parts(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => {
            (0..=path.len()).any(|at| parts(rest, path.get(at..).unwrap_or_default()))
        }
        Some((first, rest)) => path.split_first().is_some_and(|(head, tail)| {
            segment(first.as_bytes(), head.as_bytes()) && parts(rest, tail)
        }),
    }
}

/// True when `path` matches `pattern`; a leading `./` is ignored on both.
#[must_use]
pub fn matches(pattern: &str, path: &str) -> bool {
    let split = |text: &str| -> Vec<String> {
        text.trim_start_matches("./")
            .split('/')
            .map(str::to_owned)
            .collect()
    };
    let (pattern, path) = (split(pattern), split(path));
    let pattern: Vec<&str> = pattern.iter().map(String::as_str).collect();
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    parts(&pattern, &path)
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn one_star_stays_in_a_folder_and_two_cross_them() {
        assert!(matches("Dockerfile", "./Dockerfile"));
        assert!(matches("docker/*", "docker/Dockerfile"));
        assert!(!matches("docker/*", "docker/a/Dockerfile"));
        assert!(matches("docker/**", "docker/a/Dockerfile"));
        assert!(matches("**/Dockerfile*", "a/b/Dockerfile.dev"));
        assert!(matches("**/Dockerfile", "Dockerfile"));
        assert!(!matches("*.Dockerfile", "a/x.Dockerfile"));
    }
}
