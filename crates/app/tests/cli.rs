//! The binary, with stub tools on `PATH`.

#![expect(clippy::unwrap_used, reason = "a test helper fails by panicking")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use ommascore_core::record::{CheckResult, Outcome};

const BAD: &str = "FROM debian\nCMD app\n";
const GOOD: &str = "FROM scratch\nUSER 10001\nENTRYPOINT [\"/app\"]\n";
const ALONE: [&str; 2] = ["--no-buildx", "--no-hadolint"];

fn stub(dir: &Path, name: &str, script: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Run `check` on `text` with only `tools` on `PATH`.
fn check(text: &str, tools: &[(&str, &str)], args: &[&str]) -> (i32, String) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Dockerfile"), text).unwrap();
    for (name, script) in tools {
        stub(dir.path(), name, script);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .arg("check")
        .args(args)
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
    )
}

#[test]
fn exit_codes_and_text() {
    let (code, out) = check(GOOD, &[], &ALONE);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("hadolint skipped by option"), "{out}");
    let (code, out) = check(BAD, &[], &ALONE);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("Dockerfile:1: build-base-pin"), "{out}");
    assert!(out.contains("Dockerfile:2: runtime-shell-form"), "{out}");
    let (code, out) = check(GOOD, &[], &["--no-buildx", "--no-hadolint", "Missing"]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("Missing: not checked"), "{out}");
}

#[test]
fn a_missing_tool_is_named_and_never_passes() {
    let (code, out) = check(GOOD, &[], &[]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("hadolint not run: not installed"), "{out}");
    assert!(
        out.contains("docker buildx build --check not run: not installed"),
        "{out}"
    );
}

#[test]
fn external_findings_share_the_format() {
    let hadolint = r#"echo '[{"code":"DL3000","level":"error","line":2,"message":"use absolute WORKDIR"}]'; exit 1"#;
    let docker = r#"echo '{"warnings":[{"ruleName":"StageNameCasing","detail":"lowercase it","location":{"ranges":[{"start":{"line":1}}]}}]}'; exit 1"#;
    let (code, out) = check(GOOD, &[("hadolint", hadolint), ("docker", docker)], &[]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("Dockerfile:2: hadolint/DL3000 use absolute WORKDIR"),
        "{out}"
    );
    assert!(
        out.contains("Dockerfile:1: buildkit/StageNameCasing lowercase it"),
        "{out}"
    );
}

#[test]
fn a_failing_tool_never_passes() {
    let broken = "echo 'daemon is down' >&2; exit 1";
    let silent = "echo '[]'; exit 3";
    let (code, out) = check(GOOD, &[("docker", broken), ("hadolint", silent)], &[]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("failed: daemon is down"), "{out}");
    assert!(out.contains("hadolint not run: failed"), "{out}");
}

#[test]
fn json_is_one_valid_check_result_per_line() {
    let args = ["--format", "json", "--subject", "demo", "--no-buildx"];
    let (code, out) = check(BAD, &[], &args);
    assert_eq!(code, 1, "{out}");
    let records: Vec<CheckResult> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for record in &records {
        record.validate().unwrap();
        assert_eq!(record.subject, "demo");
    }
    let outcome = |check: &str| records.iter().find(|r| r.check == check).unwrap().outcome;
    assert_eq!(outcome("build-base-pin"), Outcome::Fail);
    assert_eq!(outcome("build-cache-mount"), Outcome::Pass);
    assert_eq!(outcome("hadolint"), Outcome::Unknown);
}
