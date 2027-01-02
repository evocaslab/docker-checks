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
    let mut all = vec!["check"];
    all.extend(args);
    run(text, tools, &all)
}

/// Run a command beside a `Dockerfile` holding `text`.
fn run(text: &str, tools: &[(&str, &str)], args: &[&str]) -> (i32, String) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Dockerfile"), text).unwrap();
    for (name, script) in tools {
        stub(dir.path(), name, script);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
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
fn a_file_that_is_no_dockerfile_is_not_a_pass() {
    for text in ["", "# nothing yet\n", "hello world\n", "ARG A=1\nRUN x\n"] {
        let (code, out) = check(text, &[], &ALONE);
        assert_eq!(code, 2, "{text:?}: {out}");
        assert!(out.contains("Dockerfile: not checked: no FROM"), "{out}");
    }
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
fn other_tools_look_at_several_files_at_once() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.Dockerfile", "b.Dockerfile"] {
        fs::write(dir.path().join(name), GOOD).unwrap();
    }
    // Each call answers only once the call for the other file has started too.
    stub(
        dir.path(),
        "docker",
        r#": > "started.${5##*/}"
tries=0
while [ ! -e started.a.Dockerfile ] || [ ! -e started.b.Dockerfile ]; do
    tries=$((tries + 1))
    [ "$tries" -gt 100 ] && exit 1
    /bin/sleep 0.05
done
echo '{"warnings":[]}'"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .args(["check", "--no-hadolint", "a.Dockerfile", "b.Dockerfile"])
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .output()
        .unwrap();
    let out = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(0), "{out}");
}

/// Run `check` with no file named, where `git ls-files` lists `listed` (`None`: git fails).
fn check_unnamed(files: &[&str], listed: Option<&str>) -> (i32, String, String) {
    let dir = tempfile::tempdir().unwrap();
    for name in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, BAD).unwrap();
    }
    let script = listed.map_or_else(
        || "exit 128".to_owned(),
        |names| format!("printf '{names}'"),
    );
    stub(dir.path(), "git", &script);
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .arg("check")
        .args(ALONE)
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn without_a_named_file_every_dockerfile_is_checked() {
    let files = [
        "Dockerfile",
        "api/Dockerfile.dev",
        "api/Dockerfile.dev.dockerignore",
        "web/app.Dockerfile",
    ];
    // `gone/Dockerfile` is deleted but still in git's index.
    let listed = r"web/app.Dockerfile\0api/Dockerfile.dev\0api/Dockerfile.dev.dockerignore\0gone/Dockerfile\0README.md\0";
    let (code, out, _) = check_unnamed(&files, Some(listed));
    assert_eq!(code, 1, "{out}");
    for name in ["Dockerfile", "api/Dockerfile.dev", "web/app.Dockerfile"] {
        assert!(
            out.lines()
                .any(|line| line.starts_with(&format!("{name}:1: build-base-pin"))),
            "{name}: {out}"
        );
    }
    assert!(!out.contains("dockerignore"), "{out}");
    assert!(!out.contains("gone"), "{out}");
    assert!(out.contains("3 file(s)"), "{out}");
}

#[test]
fn without_git_only_the_dockerfile_here_is_checked_and_that_is_said() {
    let (code, out, err) = check_unnamed(&["Dockerfile", "api/Dockerfile"], None);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("1 file(s)"), "{out}");
    assert!(err.contains("only ./Dockerfile is checked"), "{err}");
    let (code, out, _) = check_unnamed(&[], Some(""));
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("Dockerfile: not checked"), "{out}");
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
fn a_message_of_several_lines_prints_as_one() {
    // hadolint reports a parse error this way.
    // `printf '%s'`, as `echo` in `sh` would turn the JSON escape into a raw newline.
    let hadolint = r#"printf '%s' '[{"code":"DL1000","level":"error","line":1,"message":"unexpected F\nexpecting FROM"}]'; exit 1"#;
    let (code, out) = check(GOOD, &[("hadolint", hadolint)], &["--no-buildx"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("Dockerfile:1: hadolint/DL1000 unexpected F expecting FROM\n"),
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
fn a_tool_that_cannot_be_executed_is_reported_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Dockerfile"), GOOD).unwrap();
    let hadolint = dir.path().join("hadolint");
    fs::write(&hadolint, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&hadolint, fs::Permissions::from_mode(0o644)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .args(["check", "--no-buildx"])
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .output()
        .unwrap();
    let out = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(2), "{out}");
    assert!(out.contains("hadolint not run: failed:"), "{out}");
}

#[test]
fn an_unterminated_heredoc_is_reported_as_not_checked() {
    let (code, out) = check("RUN <<EOF\nx\n", &[], &ALONE);
    assert_eq!(code, 2, "{out}");
    assert!(
        out.contains("Dockerfile: not checked: line 1: heredoc EOF is not terminated"),
        "{out}"
    );
}

#[test]
fn json_is_one_valid_check_result_per_line() {
    let args = ["--json", "--subject", "demo", "--no-buildx"];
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
    assert_eq!(outcome("hadolint"), Outcome::Error);
    assert_eq!(outcome("buildkit"), Outcome::Info);
}

#[test]
fn a_failing_tool_is_recorded_as_error_in_json() {
    let broken = "echo 'daemon is down' >&2; exit 1";
    let silent = "echo '[]'; exit 3";
    let tools = [("docker", broken), ("hadolint", silent)];
    let (code, out) = check(GOOD, &tools, &["--json", "--subject", "demo"]);
    assert_eq!(code, 2, "{out}");
    let records: Vec<CheckResult> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for record in &records {
        record.validate().unwrap();
    }
    for name in ["buildkit", "hadolint"] {
        let record = records.iter().find(|r| r.check == name).unwrap();
        assert_eq!(record.outcome, Outcome::Error, "{out}");
        assert_eq!(record.confidence, 0, "{out}");
        assert!(record.evidence.is_some(), "{out}");
    }
    assert!(out.contains("daemon is down"), "{out}");
}

#[test]
fn a_buildkit_build_error_is_a_finding() {
    let docker = r#"echo '{"warnings":[],"buildError":{"message":"unknown instruction","location":{"ranges":[{"start":{"line":2}}]}}}'; exit 1"#;
    let (code, out) = check(GOOD, &[("docker", docker)], &["--no-hadolint"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("Dockerfile:2: buildkit/build-error unknown instruction"),
        "{out}"
    );
}

#[test]
fn rules_and_explain_read_the_catalogue() {
    let (code, out) = run(GOOD, &[], &["rules"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("build-base-pin"), "{out}");
    let (code, out) = run(GOOD, &[], &["explain", "runtime-root"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Basis: sourced: https://"), "{out}");
    assert_eq!(run(GOOD, &[], &["explain", "no-such"]).0, 2);
}

#[test]
fn a_skip_is_counted_and_carried_as_a_suppression() {
    let text =
        "# docker-checks: ignore=build-base-pin added=2026-12-24 local image\nFROM local\nUSER 1\n";
    let skip = "runtime-base:chosen elsewhere";
    let (code, out) = check(text, &[], &[ALONE[0], ALONE[1], "--skip", skip]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("Dockerfile:2: build-base-pin skipped: local image"),
        "{out}"
    );
    assert!(out.contains("2 skipped"), "{out}");
    let (_, out) = check(text, &[], &[ALONE[0], ALONE[1], "--json", "--skip", skip]);
    let records: Vec<CheckResult> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let pin = records
        .iter()
        .find(|r| r.check == "build-base-pin")
        .unwrap();
    assert_eq!(pin.outcome, Outcome::Fail);
    assert!(pin.suppression.as_ref().unwrap().is_active("2026-12-24"));
}

#[test]
fn a_skip_without_a_reason_or_without_a_match_fails() {
    let (code, out) = check(GOOD, &[], &[ALONE[0], ALONE[1], "--skip", "runtime-root"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("--skip: skip-no-reason"), "{out}");
    let (code, out) = check(GOOD, &[], &[ALONE[0], ALONE[1], "--skip", "runtime-root:x"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("--skip: skip-unused"), "{out}");
}

#[test]
fn a_config_turns_a_rule_off_aloud_and_refuses_unknown_ids() {
    let off = "[rules.build-base-pin]\nenabled = false\nreason = \"mirrored\"\n";
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("c.toml");
    fs::write(&config, off).unwrap();
    let config = config.to_str().unwrap();
    let args = [ALONE[0], ALONE[1], "--config", config];
    let (code, out) = check("FROM scratch\nUSER 1\n", &[], &args);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("rule build-base-pin is off: mirrored"),
        "{out}"
    );
    let (_, out) = check(
        BAD,
        &[],
        &[ALONE[0], ALONE[1], "--json", "--config", config],
    );
    let record: CheckResult = out
        .lines()
        .map(|l| serde_json::from_str::<CheckResult>(l).unwrap())
        .find(|r| r.check == "build-base-pin")
        .unwrap();
    assert_eq!(record.outcome, Outcome::Info);
    fs::write(config, "[rules.no-such]\nenabled = false\n").unwrap();
    assert_eq!(check(GOOD, &[], &args).0, 2);
}

#[test]
fn an_external_finding_can_be_skipped_on_its_line() {
    let hadolint = r#"echo '[{"code":"DL3000","level":"error","line":3,"message":"m"}]'; exit 1"#;
    let text =
        "FROM scratch\n# docker-checks: ignore=hadolint/DL3000 relative on purpose\nUSER 1\n";
    let (code, out) = check(text, &[("hadolint", hadolint)], &["--no-buildx"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("hadolint/DL3000 skipped: relative on purpose"),
        "{out}"
    );
}

#[test]
fn version_names_the_commit() {
    let (code, out) = run(GOOD, &[], &["--version"]);
    assert_eq!(code, 0, "{out}");
    let start = concat!("docker-checks ", env!("CARGO_PKG_VERSION"), " (");
    assert!(
        out.starts_with(start) && out.trim_end().ends_with(')'),
        "{out}"
    );
}

const CACHE: &str = "FROM scratch\r\n# keep me\r\nRUN --mount=type=cache,target=/app/target \\\r\n    cargo build\r\nUSER 1";

/// Run `check` on `text` in a directory, and give the exit code, both outputs and the file after it.
fn check_and_read(text: &str, args: &[&str]) -> (i32, String, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Dockerfile");
    fs::write(&file, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .arg("check")
        .args(ALONE)
        .args(["--subject", "Demo"])
        .args(args)
        .current_dir(dir.path())
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
        fs::read_to_string(file).unwrap(),
    )
}

#[test]
fn diff_prints_the_safe_fixes_and_writes_nothing() {
    let (code, out, err, after) = check_and_read(CACHE, &["--diff"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(after, CACHE);
    assert!(
        out.starts_with("--- Dockerfile\n+++ Dockerfile\n@@ -3,1 +3,1 @@\n-RUN "),
        "{out}"
    );
    assert!(
        out.contains("+RUN --mount=type=cache,target=/app/target,sharing=locked \\\r\n"),
        "{out}"
    );
    assert!(!out.contains("USER"), "no context: {out}");
    assert!(err.contains("build-cargo-target-id"), "{err}");
}

#[test]
fn fix_writes_the_safe_fixes_once_and_checks_the_result() {
    let (code, out, err, after) = check_and_read(CACHE, &["--fix"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.contains("id=demo-target \\`"), "{out}");
    assert!(err.contains("Dockerfile: fixed 1 finding(s)"), "{err}");
    assert_eq!(
        after,
        CACHE.replace("/app/target", "/app/target,sharing=locked")
    );
    let (code, _, err, again) = check_and_read(&after, &["--fix"]);
    assert_eq!((code, again), (1, after), "{err}");
    assert!(!err.contains("fixed"), "{err}");
}

#[test]
fn fix_leaves_skipped_and_unsafe_findings() {
    let text = "FROM scratch\nUSER 1\nCMD app\n";
    let (code, out, _, after) = check_and_read(text, &["--fix"]);
    assert_eq!((code, after.as_str()), (1, text), "{out}");
    assert!(out.contains(r#"not applied: `CMD ["app"]`"#), "{out}");
    let skip = [
        "--fix",
        "--skip",
        "build-cargo-target-locked:one builder",
        "--skip",
        "build-cargo-target-id:one project",
    ];
    let (code, out, _, after) = check_and_read(CACHE, &skip);
    assert_eq!((code, after.as_str()), (0, CACHE), "{out}");
}

#[test]
fn a_file_is_replaced_whole_and_an_unwritable_one_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let mode = |name: &str, mode: u32| {
        fs::set_permissions(path(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    for name in ["real", "locked"] {
        fs::write(path(name), CACHE).unwrap();
    }
    mode("real", 0o640);
    mode("locked", 0o440);
    std::os::unix::fs::symlink("real", path("link")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .arg("check")
        .args(ALONE)
        .args(["--fix", "locked", "link"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    let out = String::from_utf8(output.stdout).unwrap();
    let err = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{out}{err}");
    assert!(err.contains("locked: not fixed, cannot write: "), "{err}");
    assert!(err.contains("link: fixed 1 finding(s)"), "{err}");
    assert!(out.contains("locked:3: build-cargo-target-locked"), "{out}");
    assert_eq!(fs::read_to_string(path("locked")).unwrap(), CACHE);
    assert!(
        fs::read_to_string(path("real"))
            .unwrap()
            .contains("sharing=locked")
    );
    assert!(fs::symlink_metadata(path("link")).unwrap().is_symlink());
    assert_eq!(
        fs::metadata(path("real")).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
}

#[test]
fn a_path_that_is_no_regular_file_never_passes() {
    let (code, out) = run(
        GOOD,
        &[],
        &["check", "--no-buildx", "--no-hadolint", "/dev/null"],
    );
    assert_eq!(code, 2, "{out}");
}

#[test]
fn a_skip_of_a_rule_nobody_knows_is_unused() {
    for name in ["limits", "compse-limits", "hadolnt/DL3008"] {
        let text = format!("# docker-checks: ignore={name} why\n{GOOD}");
        let (_, out) = check(&text, &[], &ALONE);
        assert!(out.contains("skip-unused"), "{name}: {out}");
    }
}

#[test]
fn missing_config_file_fails_with_exit_code_two() {
    let (code, _, err, _) = check_and_read(GOOD, &["--config", "missing.toml"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("missing.toml"), "{err}");
}

#[test]
fn rules_with_a_missing_config_file_fails_with_exit_code_two() {
    let (code, out) = run(GOOD, &[], &["rules", "--config", "missing.toml"]);
    assert_eq!((code, out.as_str()), (2, ""));
}

#[test]
fn fix_on_a_file_that_cannot_be_checked_says_so_and_writes_nothing() {
    for option in ["--fix", "--diff"] {
        let (code, out, err, _) = check_and_read(GOOD, &[option, "Missing"]);
        assert_eq!(code, 2, "{out}{err}");
        assert!(
            format!("{out}{err}").contains("Missing: not checked"),
            "{out}{err}"
        );
        assert!(!err.contains("fixed"), "{err}");

        let broken = "RUN <<EOF\nx\n";
        let (code, out, err, after) = check_and_read(broken, &[option]);
        assert_eq!((code, after.as_str()), (2, broken), "{out}{err}");
        assert!(
            format!("{out}{err}").contains("not checked: line 1: heredoc EOF is not terminated"),
            "{out}{err}"
        );
    }
}

#[test]
fn fix_in_a_read_only_folder_reports_the_file_as_unwritten() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Dockerfile");
    fs::write(&file, CACHE).unwrap();
    let mode = |bits| fs::set_permissions(dir.path(), fs::Permissions::from_mode(bits)).unwrap();
    mode(0o555);
    let output = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .arg("check")
        .args(ALONE)
        .arg("--fix")
        .current_dir(dir.path())
        .output()
        .unwrap();
    mode(0o755);
    let err = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{err}");
    assert!(
        err.contains("Dockerfile: not fixed, cannot write: "),
        "{err}"
    );
    assert_eq!(fs::read_to_string(file).unwrap(), CACHE);
}

#[test]
fn skip_meta_rules_cannot_be_skipped_or_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("c.toml");
    let config_path = config.to_str().unwrap();
    for rule in ["skip-no-reason", "skip-unused"] {
        let skip = format!("{rule}:why");
        let (code, _, err, _) = check_and_read(GOOD, &["--skip", &skip]);
        assert_eq!(code, 2, "{rule}: {err}");
        assert!(err.contains(rule), "{rule}: {err}");
        let text = format!("[rules.{rule}]\nenabled = false\nreason = \"why\"\n");
        fs::write(&config, text).unwrap();
        let (code, _, err, _) = check_and_read(GOOD, &["--config", config_path]);
        assert_eq!(code, 2, "{rule}: {err}");
        assert!(err.contains(rule), "{rule}: {err}");
    }
}
