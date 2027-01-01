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
    found.fixed(text, &judged.kept)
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
        .filter_map(|finding| found.suggestion(finding, text, "My App"))
        .collect()
}

#[test]
fn every_fix_the_catalogue_promises_exists_and_leaves_good_examples_alone() {
    // A compose rule's example is a compose file, and only Dockerfiles have fixes.
    for item in CATALOGUE
        .iter()
        .filter(|item| !item.id.starts_with("compose-"))
    {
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

/// The suggested ids for `text` written after a `FROM` line.
fn ids(text: &str) -> Vec<String> {
    suggestions(&format!("{HEAD}{text}"))
}

#[test]
fn a_cargo_target_mount_gets_sharing_and_only_a_suggested_id() {
    let text = format!("RUN {MOUNT} cargo build\n");
    assert_eq!(
        safe(&text),
        format!("RUN {MOUNT},sharing=locked cargo build\n")
    );
    assert_eq!(
        ids(&text),
        [format!("RUN {MOUNT},id=my-app-target cargo build")]
    );
}

#[test]
fn comments_continuations_heredocs_and_line_ends_stay() {
    let text = format!(
        "\u{feff}# escape=`\r\nFROM a\r\nRUN {MOUNT} `\r\n    # inside\r\n    --network=none <<EOF\r\ncargo build\r\nEOF\r\nUSER 1"
    );
    let want = text.replace(MOUNT, &format!("{MOUNT},sharing=locked"));
    assert_eq!(fix(&text).0, want);
}

#[test]
fn a_mount_that_touches_a_continuation_is_not_edited() {
    for mount in [
        format!("{MOUNT},\\\nid=foo"),
        format!("{MOUNT}\\\n "),
        format!("\\\n{MOUNT}"),
    ] {
        let text = format!("RUN {mount} cargo build\n");
        assert_eq!(safe(&text), text, "{mount:?}");
    }
}

#[test]
fn a_quoted_mount_is_not_edited() {
    let text = "RUN --mount=type=cache,target=\"/src/target\" cargo build\n";
    assert_eq!(safe(text), text);
    assert_eq!(ids(text), Vec::<String>::new());
}

#[test]
fn option_keys_are_read_in_any_case() {
    let text = "RUN --mount=Type=cache,Target=/src/target,Sharing=private,ID=x cargo build\n";
    assert_eq!(safe(text), text);
    assert_eq!(ids(text), Vec::<String>::new());
    let locked = "RUN --mount=type=cache,target=/src/target,Sharing=Locked,Id=x cargo build\n";
    assert!(
        broken(&format!("{HEAD}{locked}"))
            .unwrap()
            .iter()
            .all(|id| !id.contains("target"))
    );
}

#[test]
fn an_empty_id_is_filled_in_the_suggestion_only() {
    let text = format!("RUN {MOUNT},id=,sharing=shared cargo build\n");
    assert_eq!(safe(&text), text);
    assert_eq!(
        ids(&text),
        [format!(
            "RUN {MOUNT},id=my-app-target,sharing=shared cargo build"
        )]
    );
}

#[test]
fn a_byte_order_mark_hides_nothing() {
    let text = format!("\u{feff}FROM a\nRUN {MOUNT} cargo build\n");
    assert!(
        broken(&text)
            .unwrap()
            .contains(&"build-cargo-target-locked")
    );
    assert!(fix(&text).0.starts_with('\u{feff}'));
}

#[test]
fn no_id_is_proposed_when_it_could_change_which_cache_is_used() {
    let run = format!("RUN {MOUNT},sharing=locked cargo build\n");
    let other = "RUN --mount=type=cache,target=/b/target,sharing=locked cargo build\n";
    for text in [
        // Two target dirs.
        format!("{run}{other}"),
        // Another step reads the cache by its path.
        format!("{run}RUN {MOUNT} cp /src/target/app /app\n"),
        // A later build may mount it, whether the ONBUILD comes first or last.
        format!("ONBUILD RUN {MOUNT} true\n{run}"),
        format!("{run}ONBUILD RUN {MOUNT} true\n"),
        // The id is taken.
        format!("{run}RUN --mount=type=cache,target=/x,id=my-app-target true\n"),
        format!("ARG P=my-app\n{run}RUN --mount=type=cache,target=/x,id=${{P}}-target true\n"),
        // The target holds a variable.
        "ARG TARGETARCH\nRUN --mount=type=cache,target=/src/$TARGETARCH/target cargo build\n"
            .to_owned(),
    ] {
        assert!(ids(&text).is_empty(), "{text}");
    }
    assert_eq!(ids(&run.repeat(2)).len(), 2);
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
