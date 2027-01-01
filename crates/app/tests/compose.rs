//! `docker-checks compose`: with a stub `docker` on `PATH`, and with the real Compose plugin (`--ignored`, which CI
//! runs: a test that needs Docker is never counted as passed without it).

#![expect(clippy::unwrap_used, reason = "a test helper fails by panicking")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use docker_checks_core::CATALOGUE;
use docker_checks_core::compose::{ADVICE, MODEL_RULES, RULES};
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
fn a_silent_compose_failure_is_unknown_not_broken() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    stub(dir.path(), "exit 1");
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
        ran.out.ends_with("@@ -1,1 +0,0 @@\n-version: \"3.8\"\n"),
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
                let code = i32::from(!ADVICE.contains(&entry.id));
                ran.code == code && ran.out.contains(entry.id)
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
                .any(|r| r.check == rule && matches!(r.outcome, Outcome::Fail | Outcome::Warn));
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

/// The text of a run holds no part of `secret`, and `rule` is `unknown` or `fail`.
fn hidden(ran: &Ran, secret: &str) {
    let all = format!("{}{}", ran.out, ran.err);
    assert!(!all.contains(secret), "{all}");
}

/// Gone, or only waiting to be reaped.
fn dead(pid: &str) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |stat| {
        stat.rsplit_once(") ")
            .is_some_and(|(_, rest)| rest.starts_with('Z'))
    })
}

#[test]
fn nothing_compose_writes_is_printed() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    for said in [
        "services.web.environment.PASS=hunter2 must be a string",
        "open https://user:hunter2@example.invalid/x.git: no such file",
        "unknown flag: hunter2",
    ] {
        stub(dir.path(), &format!("echo '{said}' >&2; exit 1"));
        for args in [&[][..], &["--json"]] {
            hidden(&compose(dir.path(), Some(dir.path()), args), "hunter2");
        }
    }
}

#[test]
fn compose_is_told_to_fetch_nothing() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    stub(
        dir.path(),
        "echo \"$COMPOSE_EXPERIMENTAL_GIT_REMOTE $COMPOSE_EXPERIMENTAL_OCI_REMOTE\" > env; echo '{}'",
    );
    compose(dir.path(), Some(dir.path()), &[]);
    let env = fs::read_to_string(dir.path().join("env")).unwrap();
    assert_eq!(env.trim(), "false false");
}

/// A Compose that never answers, with a child of its own; both process ids go to `pids`.
const HANGS: &str = "/bin/sleep 60 & echo $$ $! > pids.new; /bin/mv pids.new pids; wait";

#[test]
fn a_compose_that_hangs_is_unknown_and_leaves_no_process() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    stub(dir.path(), HANGS);
    let started = Instant::now();
    let ran = compose(dir.path(), Some(dir.path()), &["--timeout", "1"]);
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    assert!(ran.out.contains("did not answer in 1 s"), "{}", ran.out);
    let pids = fs::read_to_string(dir.path().join("pids")).unwrap();
    for pid in pids.split_whitespace() {
        assert!(dead(pid), "{pid} still runs");
    }
}

#[test]
fn compose_ends_with_the_checker() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    stub(dir.path(), HANGS);
    let mut checker = Command::new(env!("CARGO_BIN_EXE_docker-checks"))
        .arg("compose")
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(15);
    let pids = loop {
        if let Ok(pids) = fs::read_to_string(dir.path().join("pids")) {
            break pids;
        }
        assert!(Instant::now() < limit, "the stub did not start");
        sleep(Duration::from_millis(20));
    };
    checker.kill().unwrap();
    checker.wait().unwrap();
    for pid in pids.split_whitespace() {
        while !dead(pid) {
            assert!(Instant::now() < limit, "{pid} still runs");
            sleep(Duration::from_millis(20));
        }
    }
}

/// The outcome of one rule in a JSON run.
fn outcomes(ran: &Ran, rule: &str) -> Vec<Outcome> {
    records(&ran.out)
        .iter()
        .filter(|r| r.check == rule)
        .map(|r| r.outcome)
        .collect()
}

/// Run with `files` in a new directory.
fn run_on(files: &[(&str, &str)], args: &[&str]) -> Ran {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), files);
    compose(dir.path(), None, args)
}

#[test]
#[ignore = "needs docker compose"]
fn a_secret_in_a_refused_file_reaches_no_output() {
    for text in [
        "include:\n  - https://user:hunter2@example.invalid/x.git\n",
        "services:\n  web:\n    image: a\n    environment: {\"PASS=hunter2\": {a: 1}}\n",
    ] {
        for args in [&[][..], &["--json"]] {
            hidden(&run_on(&[("compose.yaml", text)], args), "hunter2");
        }
    }
}

#[test]
#[ignore = "needs docker compose"]
#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "Compose's variables, not Rust's"
)]
fn a_remote_file_or_a_variable_path_is_unknown() {
    let part = ("part/compose.yaml", WEB);
    for text in [
        "include:\n  - https://example.invalid/x.git\n",
        "include:\n  - oci://example.invalid/x:1\n",
        "include:\n  - ${F:-part}/compose.yaml\n",
        "services:\n  web:\n    extends:\n      file: ${F:-part}/compose.yaml\n      service: web\n",
    ] {
        let ran = run_on(&[("compose.yaml", text), part], &["--json"]);
        assert_eq!(ran.code, 2, "{text}{}{}", ran.out, ran.err);
        assert_eq!(
            outcomes(&ran, "compose-config"),
            [Outcome::Unknown],
            "{text}"
        );
    }
}

#[test]
#[ignore = "needs docker compose"]
fn a_pipe_that_is_included_ends_at_the_time_limit() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", "include:\n  - pipe.yaml\n")]);
    let made = Command::new("mkfifo")
        .arg(dir.path().join("pipe.yaml"))
        .status()
        .unwrap();
    assert!(made.success());
    let started = Instant::now();
    let ran = compose(dir.path(), None, &["--timeout", "2"]);
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    assert!(ran.out.contains("did not answer"), "{}", ran.out);
}

#[test]
#[ignore = "needs docker compose"]
fn a_fragment_is_unknown_unless_its_combination_is_declared() {
    let fragment = "services:\n  web:\n    environment:\n      A: b\n";
    let ran = run_on(&[("compose.yaml", fragment)], &["--json"]);
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    for rule in ["compose-config", "compose-limits"] {
        assert_eq!(outcomes(&ran, rule), [Outcome::Unknown], "{rule}");
    }
    let config = (
        "docker-checks.toml",
        "[rules.compose-config]\noptions = { combinations = [\"-f compose.yaml\"] }\n",
    );
    let ran = run_on(&[("compose.yaml", fragment), config], &["--json"]);
    assert!(
        outcomes(&ran, "compose-config").contains(&Outcome::Fail),
        "{}",
        ran.out
    );
}

#[test]
#[ignore = "needs docker compose"]
fn a_name_from_a_variable_or_a_never_profile_is_no_finding() {
    let named = format!("{WEB}    networks: [\"${{NET:-front}}\"]\nnetworks:\n  front:\n");
    let ran = run_on(&[("compose.yaml", &named)], &[]);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
    let off = format!("{WEB}  old:\n    image: example.com/old:1\n    profiles: [never]\n");
    let ran = run_on(&[("compose.yaml", &off)], &[]);
    assert_eq!(ran.code, 0, "{}{}", ran.out, ran.err);
}

#[test]
#[ignore = "needs docker compose"]
fn include_and_extends_count_as_a_merge() {
    let part = format!("{WEB}    ports: [\"8080:80\"]\n");
    let over = "services:\n  web:\n    extends:\n      file: part.yaml\n      service: web\n    ports: \
                [\"127.0.0.1:9090:80\"]\n";
    let included = "include:\n  - path: [part.yaml, over.yaml]\n";
    let narrow = "services:\n  web:\n    ports: [\"127.0.0.1:9090:80\"]\n";
    for files in [
        vec![("compose.yaml", over), ("part.yaml", part.as_str())],
        vec![
            ("compose.yaml", included),
            ("part.yaml", part.as_str()),
            ("over.yaml", narrow),
        ],
    ] {
        let ran = run_on(&files, &["--json"]);
        assert!(
            outcomes(&ran, "compose-merge-ports").contains(&Outcome::Fail),
            "{}",
            ran.out
        );
    }
}

/// The value that no output may hold.
const MARK: &str = "hunter2";

/// Compose files with `MARK` in every value position: values, list entries, defaults, URLs, and lines beside a fix.
const MARKED: [&str; 9] = [
    "services:\n  web:\n    image: a\n    depends_on: [db]\n  db:\n    image: postgres:${V:-hunter2}\n    \
     environment: {POSTGRES_PASSWORD: hunter2}\n",
    "version: \"3\"\nx-env: {PASS: hunter2}\nservices:\n  web:\n    image: hunter2/web:${T:-hunter2}\n    \
     command: hunter2\n    environment:\n      PASS: hunter2\n      OTHER: ${O:-hunter2}\n    labels: [a=hunter2]\n    \
     mem_limit: ${M:-hunter2}\n    logging:\n      options: {max-size: \"${S:-hunter2}\"}\n    ports:\n      - \
     \"${P:-hunter2}:80\"\n      - \"${P:-hunter2}:81\"\n      - target: 82\n        published: \"hunter2\"\n    \
     healthcheck:\n      test: [CMD, hunter2]\n",
    "services:\n  web:\n    image: a\n    depends_on: [hunter2]\n    networks: [hunter2]\n    \
     volumes: [\"hunter2:/x\"]\n    secrets: [hunter2]\n    configs: [hunter2]\n",
    "services:\n  web:\n    image: a\n    network_mode: service:hunter2\n    depends_on:\n      db:\n        \
     condition: ${C:-hunter2}\n  db:\n    image: postgres\n",
    "version: hunter2\nservices:\n  web:\n    image: a\n",
    "include:\n  - https://user:hunter2@example.invalid/x.git?t=hunter2\n",
    "include:\n  - ${F:-hunter2}/compose.yaml\n",
    "services:\n  web:\n    extends:\n      file: hunter2.yaml\n      service: hunter2\n",
    "rules:\n  - pattern: hunter2\nversion: hunter2\n",
];

/// Config files with `MARK` in their values.
const MARKED_CONFIGS: [&str; 5] = [
    "[rules.compose-config]\noptions = { combinations = [\"https://u:hunter2@host\"] }\n",
    "[rules.compose-config]\noptions = { combinations = [\"-f compose.yaml --profile hunter2\"] }\n",
    "[rules.compose-config]\noptions = { combinations = [\"-f https://u:hunter2@example.invalid/c.yaml#hunter2\"] }\n",
    "[rules.compose-config]\noptions = { combinations = \"https://u:hunter2@host\" }\n",
    "[rules.compose-limits]\noptions = { one-shot = [\"hunter2\"], off-profiles = [\"hunter2\"] }\n\
     [rules.compose-ready]\noptions = { databases = [\"hunter2\"] }\n",
];

/// Every output of every form of a run.
fn all_outputs(dir: &Path, path: Option<&Path>, args: &[&str]) -> String {
    let mut all = String::new();
    for form in [&[][..], &["--json"], &["--diff"]] {
        let ran = compose(dir, path, &[args, form].concat());
        all.push_str(&ran.out);
        all.push_str(&ran.err);
    }
    all
}

/// Each marked file, config and argument, with `path` as `PATH`.
fn marked(path: Option<&Path>) -> String {
    let mut all = String::new();
    let run = |files: &[(&str, &str)], args: &[&str]| {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), files);
        all_outputs(dir.path(), path, args)
    };
    for text in MARKED {
        all.push_str(&run(&[("compose.yaml", text)], &[]));
    }
    for config in MARKED_CONFIGS {
        all.push_str(&run(
            &[("compose.yaml", WEB), ("docker-checks.toml", config)],
            &[],
        ));
    }
    let url = "https://u:hunter2@example.invalid/c.yaml?token=hunter2";
    all.push_str(&run(&[], &[url]));
    all.push_str(&run(&[("compose.yaml", WEB)], &["--profile", MARK]));
    all
}

#[test]
fn no_marked_value_is_printed_without_compose() {
    let empty = tempfile::tempdir().unwrap();
    let all = marked(Some(empty.path()));
    assert!(all.contains("compose-config"), "{all}");
    assert!(!all.contains(MARK), "{all}");
}

#[test]
#[ignore = "needs docker compose"]
fn no_marked_value_is_printed_by_any_rule() {
    let all = marked(None);
    // The run was not empty: these rules had something to say.
    for said in [
        "names a network under",
        "compose-merge-ports",
        "compose-ports-open",
        "waits for the database",
        "-version: \"3\"",
        "not read as a Compose file",
        "does not parse",
    ] {
        assert!(all.contains(said), "{said}: {all}");
    }
    assert!(!all.contains(MARK), "{all}");
}

#[test]
#[ignore = "needs docker compose"]
fn a_diff_has_no_context_and_git_applies_it() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!("x-a: keep\nversion: \"3\"\n{WEB}");
    write(dir.path(), &[("compose.yaml", &text)]);
    let ran = compose(dir.path(), None, &["--diff"]);
    assert!(!ran.out.contains("keep"), "{}", ran.out);
    write(dir.path(), &[("fix.patch", &ran.out)]);
    let applied = Command::new("git")
        .args(["apply", "--unidiff-zero", "-p0", "fix.patch"])
        .current_dir(dir.path())
        .env("GIT_CEILING_DIRECTORIES", dir.path())
        .status()
        .unwrap();
    assert!(applied.success());
    let after = fs::read_to_string(dir.path().join("compose.yaml")).unwrap();
    assert_eq!(after, format!("x-a: keep\n{WEB}"));
}

#[test]
fn a_file_that_is_no_compose_file_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[("compose.yaml", "version: 1\nrules:\n  - id: a\n")],
    );
    stub(dir.path(), "echo asked > asked; echo '{}'");
    let ran = compose(dir.path(), Some(dir.path()), &["--json"]);
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    for rule in ["compose-config", "compose-obsolete", "compose-limits"] {
        assert_eq!(outcomes(&ran, rule), [Outcome::Unknown], "{rule}");
    }
    assert!(!dir.path().join("asked").exists());
}

#[test]
fn compose_is_not_asked_about_a_file_that_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    stub(
        dir.path(),
        "echo 'open missing.yaml: no such file or directory' >&2; exit 1",
    );
    let ran = compose(dir.path(), Some(dir.path()), &["--json", "missing.yaml"]);
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    let failed: Vec<_> = records(&ran.out)
        .into_iter()
        .filter(|r| r.outcome == Outcome::Fail)
        .map(|r| r.check)
        .collect();
    assert_eq!(failed, Vec::<String>::new(), "{}", ran.out);
}

#[test]
fn a_skip_of_a_dockerfile_tool_is_not_judged_on_compose() {
    let dir = tempfile::tempdir().unwrap();
    let config = "[[skip]]\nrule = \"hadolint/DL3008\"\npath = \"**\"\nreason = \"x\"\n\
                  [[skip]]\nrule = \"buildkit/JSONArgsRecommended\"\npath = \"**\"\nreason = \"x\"\n";
    write(
        dir.path(),
        &[("compose.yaml", WEB), ("docker-checks.toml", config)],
    );
    let ran = compose(dir.path(), Some(dir.path()), &["--json"]);
    let unused = records(&ran.out)
        .into_iter()
        .any(|r| r.check == "skip-unused" && r.outcome == Outcome::Fail);
    assert!(!unused, "{}", ran.out);
}

#[test]
fn a_flow_mapping_compose_file_leaves_obsolete_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[("compose.yaml", "{\"version\":\"3\",\"services\":{}}\n")],
    );
    stub(dir.path(), "echo '{\"services\":{}}'");
    let ran = compose(dir.path(), Some(dir.path()), &["--json"]);
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    assert_eq!(outcomes(&ran, "compose-obsolete"), [Outcome::Unknown]);
    let text = compose(dir.path(), Some(dir.path()), &[]);
    assert!(
        text.out.contains(
            "compose-obsolete unknown: the file is written as one flow mapping, which is not read"
        ),
        "{}",
        text.out
    );
}

#[test]
fn unusable_compose_output_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("compose.yaml", WEB)]);
    stub(dir.path(), "echo 'not json'");
    let ran = compose(dir.path(), Some(dir.path()), &["--json"]);
    assert_eq!(ran.code, 2, "{}{}", ran.out, ran.err);
    let records = records(&ran.out);
    for rule in MODEL_RULES.into_iter().chain(["compose-config"]) {
        let found = records.iter().find(|r| r.check == rule).unwrap();
        assert_eq!(found.outcome, Outcome::Unknown, "{rule}");
    }
    let text = compose(dir.path(), Some(dir.path()), &[]);
    assert_eq!(text.code, 2, "{}", text.out);
    let out = text.out;
    assert!(
        out.contains("`docker compose config` gave no usable output"),
        "{out}"
    );
}

#[test]
fn declared_combination_without_file_fails() {
    let dir = tempfile::tempdir().unwrap();
    let config = "[rules.compose-config]\noptions = { combinations = [\"--profile prod\"] }\n";
    write(
        dir.path(),
        &[("compose.yaml", WEB), ("docker-checks.toml", config)],
    );
    let ran = compose(dir.path(), Some(dir.path()), &[]);
    assert_eq!(ran.code, 2, "{}", ran.err);
    assert!(ran.err.contains("names no file"), "{}", ran.err);
}

#[test]
fn compose_without_files_in_empty_dir_fails() {
    let dir = tempfile::tempdir().unwrap();
    let ran = compose(dir.path(), Some(dir.path()), &[]);
    assert_eq!(ran.code, 2, "{}", ran.err);
    let err = ran.err;
    assert!(
        err.contains("no Compose file in this directory; name one"),
        "{err}"
    );
}
