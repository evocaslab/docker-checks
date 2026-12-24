//! Stamps the commit into the binary, for `--version`.

use std::io::Write;
use std::process::Command;

/// The trimmed output of `git`, when it succeeds and says something.
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

fn main() -> std::io::Result<()> {
    let mut out = std::io::stdout();
    // `--exclude` leaves the bare commit, so a tag is not repeated beside the version.
    let commit = git(&["describe", "--always", "--dirty", "--exclude", "*"]);
    let commit = commit.as_deref().unwrap_or("unknown");
    writeln!(out, "cargo:rustc-env=DOCKER_CHECKS_COMMIT={commit}")?;
    for file in ["logs/HEAD", "index"] {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", file]) {
            writeln!(out, "cargo:rerun-if-changed={path}")?;
        }
    }
    Ok(())
}
