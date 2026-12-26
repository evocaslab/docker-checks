//! Which Dockerfiles `check` takes when none is named.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The file `docker build` takes, and the answer when nothing else is known.
const DEFAULT: &str = "Dockerfile";

/// `Dockerfile`, `Containerfile`, either with a suffix, or `name.Dockerfile`; not the ignore file beside one.
fn is_dockerfile(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|name| name.to_string_lossy()) else {
        return false;
    };
    if name.ends_with(".dockerignore") || name.ends_with(".containerignore") {
        return false;
    }
    let suffixed = |base: &str| {
        name.strip_prefix(base)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    suffixed("Dockerfile")
        || suffixed("Containerfile")
        || name.ends_with(".Dockerfile")
        || name.ends_with(".dockerfile")
}

/// The files below this folder that git tracks or would add; `None` without git or outside a repository.
fn listed() -> Option<Vec<PathBuf>> {
    let output = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let names = output.stdout.split(|byte| *byte == 0);
    Some(
        names
            .filter(|name| !name.is_empty())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            // A deleted file is still listed. A name that is not UTF-8 stays, to be reported as not checked.
            .filter(|name| name.contains(char::REPLACEMENT_CHARACTER) || Path::new(name).is_file())
            .map(PathBuf::from)
            .collect(),
    )
}

/// Every Dockerfile here and below, sorted, and whether git could list them. `./Dockerfile` alone when it could
/// not, or when there is none, so that an empty run is never a pass.
pub fn dockerfiles() -> (Vec<PathBuf>, bool) {
    let listed = listed();
    let known = listed.is_some();
    let mut files: Vec<PathBuf> = listed
        .unwrap_or_default()
        .into_iter()
        .filter(|path| is_dockerfile(path))
        .collect();
    // One that git ignores is still the file `docker build` takes here.
    if files.is_empty() || Path::new(DEFAULT).is_file() {
        files.push(PathBuf::from(DEFAULT));
    }
    files.sort();
    files.dedup();
    (files, known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for name in [
            "Dockerfile",
            "a/Dockerfile.dev",
            "Containerfile",
            "a/b/app.Dockerfile",
            "app.dockerfile",
        ] {
            assert!(is_dockerfile(Path::new(name)), "{name}");
        }
        for name in [
            "Dockerfile.dockerignore",
            "Dockerfiles",
            "Dockerfile/readme.md",
            "dockerfile.rs",
        ] {
            assert!(!is_dockerfile(Path::new(name)), "{name}");
        }
    }
}
