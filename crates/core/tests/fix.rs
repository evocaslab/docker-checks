//! Automatic fixes: what a safe one writes, and what stays untouched.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use docker_checks_core::policy::{Autofix, Policy, Usage};
use docker_checks_core::{CATALOGUE, Rule, broken, scan};

fn fix(text: &str) -> (String, usize) {
    let found = scan(text, &[]).unwrap();
    let judged = Policy::default().judge(
        "Dockerfile",
        found.findings.clone(),
        &found.comments,
        |_| true,
        &mut Usage::default(),
    );
    found.fixed(text, &judged.kept, "My App")
}

const HEAD: &str = "FROM a\n";

/// The safe fixes of `text` written after a `FROM` line, without that line.
fn safe(text: &str) -> String {
    let out = fix(&format!("{HEAD}{text}")).0;
    out.strip_prefix(HEAD).unwrap().to_owned()
}

/// What the unsafe fixes of `text` would write.
fn suggestions(text: &str) -> Vec<String> {
    let found = scan(text, &[]).unwrap();
    found
        .findings
        .iter()
        .filter_map(|finding| finding.suggestion(text))
        .collect()
}

#[test]
fn every_fix_the_catalogue_promises_exists_and_leaves_good_examples_alone() {
    for item in &CATALOGUE {
        assert_eq!(fix(item.good), (item.good.to_owned(), 0), "{}", item.id);
    }
    for rule in Rule::ALL {
        let item = rule.entry();
        match item.autofix {
            Autofix::Safe => {
                let (once, count) = fix(item.bad);
                assert!(count > 0, "{}: no fix for its bad example", item.id);
                assert!(
                    !broken(&once).unwrap().contains(&item.id),
                    "{}: {once}",
                    item.id
                );
                assert_eq!(fix(&once), (once.clone(), 0), "{}", item.id);
            }
            Autofix::Unsafe => assert!(!suggestions(item.bad).is_empty(), "{}", item.id),
            Autofix::No => assert!(suggestions(item.bad).is_empty(), "{}", item.id),
        }
    }
}

const MOUNT: &str = "--mount=type=cache,target=/src/target";

#[test]
fn a_cargo_target_mount_gets_sharing_and_an_id() {
    assert_eq!(
        safe(&format!("RUN {MOUNT} cargo build\n")),
        format!("RUN {MOUNT},sharing=locked,id=my-app-target cargo build\n")
    );
}

#[test]
fn comments_continuations_heredocs_and_line_ends_stay() {
    let text = format!(
        "# escape=`\r\n# why\r\nRUN {MOUNT} `\r\n    # inside\r\n    --network=none <<EOF\r\ncargo build\r\nEOF\r\nUSER 1"
    );
    let text = text.replace("# why\r\n", "# why\r\nFROM a\r\n");
    let want = text.replace(MOUNT, &format!("{MOUNT},sharing=locked,id=my-app-target"));
    assert_eq!(fix(&text).0, want);
}

#[test]
fn an_empty_id_is_filled_and_a_chosen_sharing_is_kept() {
    let text = format!("RUN {MOUNT},id=,sharing=shared cargo build\n");
    assert_eq!(safe(&text), text.replace("id=,", "id=my-app-target,"));
}

#[test]
fn two_target_dirs_get_two_ids() {
    let text = format!(
        "RUN {MOUNT},sharing=locked cargo build\nRUN --mount=type=cache,target=/b/target,sharing=locked cargo build\n"
    );
    let out = safe(&text);
    assert!(out.contains("id=my-app-src-target-target "), "{out}");
    assert!(out.contains("id=my-app-b-target-target "), "{out}");
}

#[test]
fn a_cache_that_another_run_reads_by_its_path_is_not_renamed() {
    let text =
        format!("RUN {MOUNT},sharing=locked cargo build\nRUN {MOUNT} cp /src/target/app /app\n");
    assert_eq!(safe(&text), text);
}

#[test]
fn all_mounts_of_one_cache_get_the_same_id() {
    let run = format!("RUN {MOUNT},sharing=locked cargo build\n");
    let out = safe(&run.repeat(2));
    assert_eq!(out.matches("id=my-app-target").count(), 2, "{out}");
}

#[test]
fn a_skipped_finding_is_not_fixed() {
    let text = format!(
        "# docker-checks: ignore=build-cargo-target-locked,build-cargo-target-id one builder\nRUN {MOUNT} cargo build\n"
    );
    assert_eq!(fix(&format!("FROM a\n{text}")).1, 0);
}

#[test]
fn the_exec_form_is_only_suggested_and_only_for_a_plain_command() {
    let head = "FROM scratch\nUSER 1\n";
    let plain = format!("{head}ENTRYPOINT  /app --port 80\n");
    assert_eq!(fix(&plain), (plain.clone(), 0));
    assert_eq!(
        suggestions(&plain),
        [r#"ENTRYPOINT  ["/app", "--port", "80"]"#]
    );
    for command in [
        "/app $PORT",
        "exec /app",
        "/app && x",
        "A=1 /app",
        "/app \\\n  --x",
    ] {
        let text = format!("{head}CMD {command}\n");
        assert!(suggestions(&text).is_empty(), "{command}");
    }
}
