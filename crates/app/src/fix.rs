//! `check --fix` and `--diff`: the safe fixes of one file.

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::Path;

use docker_checks_core::policy::{Policy, Usage};
use docker_checks_core::scan;

/// Unchanged lines around a change in a diff.
const CONTEXT: usize = 3;

/// The content of a file before and after its safe fixes.
pub struct Change {
    pub old: String,
    pub new: String,
    /// How many findings the fixes are for.
    pub count: usize,
    /// The 0-based lines of `old` that are gone in `new`; other fixes keep the number of lines.
    removed: Vec<usize>,
}

/// The safe fixes for the findings of `path` that the policy keeps. `None` when there is nothing to change,
/// or the file cannot be read; the check reports that.
pub fn of(path: &Path, policy: &Policy) -> Option<Change> {
    let old = std::fs::read_to_string(path).ok()?;
    let found = scan(&old, policy.option("runtime-base", "also-minimal")).ok()?;
    let judged = policy.judge(
        &path.to_string_lossy(),
        found.findings.clone(),
        &found.comments,
        |_| true,
        &mut Usage::default(),
    );
    let (new, count) = found.fixed(&old, &judged.kept);
    (count > 0).then_some(Change {
        old,
        new,
        count,
        removed: Vec::new(),
    })
}

/// The name of the project in new cache ids: the subject, else the directory of the file.
pub fn project(path: &Path, subject: Option<&str>) -> String {
    let directory = || {
        let full = std::fs::canonicalize(path).ok()?;
        Some(full.parent()?.file_name()?.to_string_lossy().into_owned())
    };
    subject
        .map(str::to_owned)
        .or_else(directory)
        .unwrap_or_default()
}

impl Change {
    /// The change that takes the 0-based lines `removed` out of `old`.
    pub fn without(old: String, removed: Vec<usize>) -> Self {
        let new = old
            .split_inclusive('\n')
            .enumerate()
            .filter(|(index, _)| !removed.contains(index))
            .map(|(_, line)| line)
            .collect();
        let count = removed.len();
        Self {
            old,
            new,
            count,
            removed,
        }
    }

    /// Replace the file in one step: a new file beside it, synced, then renamed over it. The mode stays, and a
    /// symlink keeps pointing at the file that is replaced.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let real = std::fs::canonicalize(path)?;
        let permissions = std::fs::metadata(&real)?.permissions();
        if permissions.readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the file is read-only",
            ));
        }
        let folder = real.parent().unwrap_or_else(|| Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(self.new.as_bytes())?;
        file.as_file().set_permissions(permissions)?;
        file.as_file().sync_all()?;
        file.persist(&real).map_err(|e| e.error)?;
        Ok(())
    }

    /// A unified diff. A fix changes lines or removes whole ones, and never adds one.
    pub fn diff(&self, path: &Path) -> String {
        let old: Vec<&str> = self.old.split_inclusive('\n').collect();
        let mut kept = self.new.split_inclusive('\n');
        // The new line for each old one; none for a removed line.
        let new: Vec<Option<&str>> = (0..old.len())
            .map(|i| {
                if self.removed.contains(&i) {
                    None
                } else {
                    kept.next()
                }
            })
            .collect();
        let same = |i: usize| old.get(i).copied() == new.get(i).copied().flatten();
        let changed: Vec<usize> = (0..old.len()).filter(|&i| !same(i)).collect();
        let mut hunks: Vec<(usize, usize)> = Vec::new();
        for &i in &changed {
            let (from, to) = (i.saturating_sub(CONTEXT), (i + CONTEXT + 1).min(old.len()));
            match hunks.last_mut() {
                Some(last) if from <= last.1 => last.1 = to,
                _ => hunks.push((from, to)),
            }
        }
        let name = path.display();
        let mut out = format!("--- {name}\n+++ {name}\n");
        for (from, to) in hunks {
            let size = to - from;
            let gone = |range: std::ops::Range<usize>| {
                self.removed.iter().filter(|&i| range.contains(i)).count()
            };
            // Writing into a `String` cannot fail.
            let _ = writeln!(
                out,
                "@@ -{},{size} +{},{} @@",
                from + 1,
                from + 1 - gone(0..from),
                size - gone(from..to)
            );
            let mut at = from;
            while at < to {
                if same(at) {
                    line(&mut out, ' ', old.get(at));
                    at += 1;
                    continue;
                }
                let end = (at..to).find(|&i| same(i)).unwrap_or(to);
                (at..end).for_each(|i| line(&mut out, '-', old.get(i)));
                (at..end).for_each(|i| line(&mut out, '+', new.get(i).and_then(Option::as_ref)));
                at = end;
            }
        }
        out
    }
}

fn line(out: &mut String, sign: char, text: Option<&&str>) {
    let Some(text) = text else { return };
    out.push(sign);
    out.push_str(text);
    if !text.ends_with('\n') {
        out.push_str("\n\\ No newline at end of file\n");
    }
}
