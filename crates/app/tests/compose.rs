//! `docker-checks compose`: with a stub `docker` on `PATH`, and with the real Compose plugin (`--ignored`, which CI
//! runs: a test that needs Docker is never counted as passed without it).

#![expect(clippy::unwrap_used, reason = "a test helper fails by panicking")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use docker_checks_core::CATALOGUE;
use docker_checks_core::compose::{MODEL_RULES, RULES};
use ommascore_core::record::{CheckResult, Outcome};
use serde_json::Value;

/// A service that breaks no rule.
const WEB: &str = "services:\n  web:\n    image: example.com/web:1\n    mem_limit: 64m\n    pids_limit: 10\n    \
                   logging:\n      driver: local\n";
const SECRET: &str = "s3cr3t-value-never-shown";

struct Ran {
    code: i32,
    out: String,
    err: String,
}

/// Run `compose` in `dir`; `path` replaces `PATH`.
fn compose(dir: &Path, path: Option<&Path>, args: &[&str]) -> Ran {
    let mut command = Command::new(env!("CARGO_BIN_EXE_docker-checks"));
    command.arg("compose").args(args).current_dir(dir);
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let output = command.output().unwrap();
    Ran {
        code: output.status.code().unwrap(),
        out: String::from_utf8(output.stdout).unwrap(),
        err: String::from_utf8(output.stderr).unwrap(),
    }
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn stub(dir: &Path, script: &str) {
    let path = dir.join("docker");
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn records(out: &str) -> Vec<CheckResult> {
    out.lines()
        .map(|line| {
            let record: CheckResult = serde_json::from_str(line).unwrap();
            record.validate().unwrap();
            record
        })
        .collect()
}

#[test]
fn without_docker_the_model_rules_are_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    let ran = compose(dir.path(), Some(dir.path()), &["--json"]);
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    let records = records(&ran.out);
    for rule in MODEL_RULES.into_iter().chain(["compose-config"]) {
        let found = records.iter().find(|r| r.check == rule).unwrap();
        assert_eq!(found.outcome, Outcome::Unknown, "{rule}");
    }
    // It reads the file itself.
    let obsolete = records
        .iter()
        .find(|r| r.check == "compose-obsolete")
        .unwrap();
    assert_eq!(obsolete.outcome, Outcome::Pass);
    let text = compose(dir.path(), Some(dir.path()), &[]);
    assert!(
        text.out
            .contains("compose.yaml: compose-limits unknown: docker is not installed"),
        "{}",
        text.out
    );
}

#[test]
fn a_docker_without_compose_is_unknown_not_a_broken_file() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    stub(dir.path(), "echo 'unknown flag: --env-file' >&2; exit 125");
    let ran = compose(dir.path(), Some(dir.path()), &[]);
    assert_eq!(ran.code, 2, "{}", ran.out);
    assert!(ran.out.contains("compose-config unknown"), "{}", ran.out);
    assert!(!ran.out.contains("does not parse"), "{}", ran.out);
}

#[test]
fn compose_is_asked_without_interpolation_for_each_declared_combination() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[
            ("compose.yaml", WEB),
            ("prod.yaml", "services: {}\n"),
            (
                "docker-checks.toml",
                "[rules.compose-config]\noptions = { combinations = [\"-f compose.yaml\", \
                 \"-f compose.yaml -f prod.yaml --profile jobs\"] }\n",
            ),
        ],
    );
    stub(dir.path(), "echo \"$*\" >> asked; echo '{\"services\":{}}'");
    let ran = compose(dir.path(), Some(dir.path()), &[]);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    let asked = fs::read_to_string(dir.path().join("asked")).unwrap();
    let asked: Vec<&str> = asked.lines().collect();
    assert_eq!(asked.len(), 2, "{asked:?}");
    for line in &asked {
        for flag in [
            "--env-file /dev/null",
            "--no-interpolate",
            "--no-env-resolution",
        ] {
            assert!(line.contains(flag), "{line}");
        }
    }
    assert!(
        asked
            .iter()
            .any(|l| l.contains("-f compose.yaml -f prod.yaml")),
        "{asked:?}"
    );
}

#[test]
fn the_version_key_is_found_skipped_and_shown_as_a_patch() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!("version: \"3.8\"\n{WEB}");
    write(dir.path(), &[("compose.yaml", &text)]);
    stub(dir.path(), "echo '{\"services\":{}}'");
    let ran = compose(dir.path(), Some(dir.path()), &["--diff"]);
    assert_eq!(ran.code, 1, "{}", ran.err);
    assert!(
        ran.out
            .contains("@@ -1,4 +1,3 @@\n-version: \"3.8\"\n services:\n"),
        "{}",
        ran.out
    );
    let skipped = format!("# docker-checks: ignore=compose-obsolete an old tool reads it\n{text}");
    write(dir.path(), &[("compose.yaml", &skipped)]);
    let ran = compose(dir.path(), Some(dir.path()), &["--fix"]);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    assert!(
        ran.out
            .contains("compose.yaml:2: compose-obsolete skipped: an old tool reads it"),
        "{}",
        ran.out
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("compose.yaml")).unwrap(),
        skipped
    );
}

/// The files of one example: one Compose file, or several under `# file: <name>` lines.
fn example(text: &str) -> Vec<(String, String)> {
    if !text.starts_with("# file: ") {
        return vec![("compose.yaml".to_owned(), text.to_owned())];
    }
    text.split("# file: ")
        .filter_map(|part| part.split_once('\n'))
        .map(|(name, body)| (name.to_owned(), body.to_owned()))
        .collect()
}

#[test]
#[ignore = "needs docker compose"]
fn every_catalogue_example_behaves_as_it_says() {
    let mut wrong = Vec::new();
    for entry in CATALOGUE.iter().filter(|e| RULES.contains(&e.id)) {
        for (text, breaks) in [(entry.bad, true), (entry.good, false)] {
            let dir = tempfile::tempdir().unwrap();
            for (name, body) in example(text) {
                write(dir.path(), &[(&name, &body)]);
            }
            let ran = compose(dir.path(), None, &[]);
            let holds = if breaks {
                ran.code == 1 && ran.out.contains(entry.id)
            } else {
                ran.code == 0
            };
            if !holds {
                wrong.push(format!(
                    "{} breaks={breaks}: {}{}",
                    entry.id, ran.out, ran.err
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `crates/core/tests/fixtures/compose-*/`: a `fail-*` directory raises the rule, a `pass-*` one does not.
#[test]
#[ignore = "needs docker compose"]
fn every_compose_rule_has_passing_and_failing_fixtures_that_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures");
    let mut wrong = Vec::new();
    for rule in RULES {
        let mut seen = [0, 0];
        for found in fs::read_dir(root.join(rule)).unwrap() {
            let path = found.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let fails = name.starts_with("fail-");
            assert!(fails || name.starts_with("pass-"), "{name}");
            seen[usize::from(fails)] += 1;
            let ran = compose(&path, None, &["--json"]);
            let failed = records(&ran.out)
                .iter()
                .any(|r| r.check == rule && r.outcome == Outcome::Fail);
            let unknown = records(&ran.out)
                .iter()
                .any(|r| r.check == rule && r.outcome == Outcome::Unknown);
            if failed != fails || unknown {
                wrong.push(format!("{rule}/{name}: {}{}", ran.out, ran.err));
            }
        }
        assert!(seen[0] > 0 && seen[1] > 0, "{rule} needs both kinds");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
#[ignore = "needs docker compose"]
fn a_secret_reaches_no_output() {
    let dir = tempfile::tempdir().unwrap();
    let env = format!("TOKEN={SECRET}\n");
    let text = "version: \"3\"\nservices:\n  web:\n    image: example.com/web:${TOKEN}\n    env_file: [app.env]\n    \
                environment:\n      TOKEN: ${TOKEN}\n    ports: [\"8080:80\", \"127.0.0.1:8080:80\"]\n    \
                depends_on: [gone]\n";
    write(
        dir.path(),
        &[("compose.yaml", text), (".env", &env), ("app.env", &env)],
    );
    for args in [&[][..], &["--json"], &["--diff"]] {
        let ran = compose(dir.path(), None, args);
        assert_eq!(ran.code, 1, "{}{}", ran.out, ran.err);
        let all = format!("{}{}", ran.out, ran.err);
        assert!(all.contains("compose-limits"), "{all}");
        assert!(!all.contains(SECRET), "{all}");
    }
    // Compose quotes a line of an env file that it cannot read.
    write(
        dir.path(),
        &[
            (
                "broken.yaml",
                "include:\n  - path: part/compose.yaml\n    env_file: part/broken.env\n",
            ),
            ("part/compose.yaml", WEB),
            ("part/broken.env", &format!("BAD LINE $={SECRET}\n")),
        ],
    );
    for args in [&["broken.yaml"][..], &["broken.yaml", "--json"]] {
        let ran = compose(dir.path(), None, args);
        let all = format!("{}{}", ran.out, ran.err);
        assert_eq!(ran.code, 1, "{all}");
        assert!(all.contains("does not parse"), "{all}");
        assert!(!all.contains(SECRET), "{all}");
    }
}

/// The model as Compose reads the files here.
fn model(dir: &Path) -> Value {
    let output = Command::new("docker")
        .args([
            "compose",
            "config",
            "--format",
            "json",
            "--no-interpolate",
            "--no-env-resolution",
        ])
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
#[ignore = "needs docker compose"]
fn removing_the_version_key_keeps_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let base = format!("# kept\nversion: '3.8'  # old\n\n{WEB}    ports:\n      - \"8080:80\"\n");
    let over = "version: \"3.8\"\nservices:\n  web:\n    environment:\n      A: b\n";
    write(
        dir.path(),
        &[("compose.yaml", &base), ("compose.override.yaml", over)],
    );
    let before = model(dir.path());
    let ran = compose(dir.path(), None, &["--fix"]);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    assert_eq!(model(dir.path()), before);
    let after = fs::read_to_string(dir.path().join("compose.yaml")).unwrap();
    assert!(
        !after.contains("version") && after.starts_with("# kept\n\n"),
        "{after}"
    );
}
