//! Fixtures and catalogue examples: what each rule must find and must leave alone.

use std::fs;
use std::path::Path;

use docker_checks_core::policy::{Config, Policy, RunSkip, Usage};
use docker_checks_core::{CATALOGUE, Rule, broken, entry, markdown, scan};

/// `tests/fixtures/<rule id>/`: `fail-*` files raise the rule, `pass-*` files do not.
#[test]
fn every_rule_has_passing_and_failing_fixtures_that_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut wrong = Vec::new();
    for rule in Rule::ALL {
        let mut seen = [0, 0];
        for found in fs::read_dir(root.join(rule.id())).unwrap() {
            let path = found.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let fails = name.starts_with("fail-");
            assert!(fails || name.starts_with("pass-"), "{name}");
            seen[usize::from(fails)] += 1;
            let ids = broken(&fs::read_to_string(&path).unwrap()).unwrap();
            if ids.contains(&rule.id()) != fails {
                wrong.push(format!("{}/{name}: {ids:?}", rule.id()));
            }
        }
        assert!(seen[0] > 0 && seen[1] > 0, "{} needs both kinds", rule.id());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_catalogue_example_behaves_as_it_says() {
    for rule in Rule::ALL {
        assert_eq!(rule.entry().id, rule.id());
    }
    for item in &CATALOGUE {
        assert_eq!(entry(item.id), Some(item), "ids are unique");
        assert!(item.weight > 0 && item.weight <= 100, "{}", item.id);
        // Compose examples need Compose: `crates/app/tests/compose.rs` runs them.
        if item.id.starts_with("compose-") {
            continue;
        }
        let bad = broken(item.bad).unwrap();
        assert!(
            bad.contains(&item.id),
            "{}: bad example gives {bad:?}",
            item.id
        );
        let good = broken(item.good).unwrap();
        assert!(good.is_empty(), "{}: good example gives {good:?}", item.id);
    }
}

#[test]
fn the_rules_page_is_current() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/rules.md");
    assert_eq!(
        fs::read_to_string(page).unwrap(),
        markdown(),
        "run `cargo run -- rules --markdown > docs/rules.md`"
    );
}

#[test]
fn a_skip_without_a_reason_is_a_finding_and_skips_nothing() {
    for text in [
        "# docker-checks: ignore=build-base-pin\nFROM debian\n",
        "# build-cache:\nFROM debian\n",
    ] {
        let ids = broken(text).unwrap();
        assert!(ids.contains(&"build-base-pin"), "{text}: {ids:?}");
        assert!(ids.contains(&"skip-no-reason"), "{text}: {ids:?}");
    }
}

#[test]
fn a_skip_that_is_not_attached_matches_nothing() {
    let ids = broken("# build-cache: x\n\nFROM debian\n").unwrap();
    assert!(ids.contains(&"build-base-pin"), "{ids:?}");
    assert!(ids.contains(&"skip-unused"), "{ids:?}");
}

#[test]
fn a_config_turns_off_limits_and_skips_only_with_reasons() {
    let text = r#"
        [rules.runtime-base]
        enabled = false
        reason = "base chosen elsewhere"
        [rules.runtime-root]
        enabled = false
        [[skip]]
        rule = "build-base-pin"
        path = "dev/**"
        reason = "local images"
        [[skip]]
        rule = "runtime-add-url"
        path = "**"
        reason = "old"
    "#;
    let config = Config::parse(text, |id| entry(id).map_or(&[], |e| e.options)).unwrap();
    let run = vec![RunSkip {
        rule: "runtime-shell-form".to_owned(),
        reason: Some("just now".to_owned()),
    }];
    let policy = Policy::new(config, run, |id| entry(id).is_some()).unwrap();
    let found = scan("FROM debian\nCMD app\n", &[]).unwrap();
    let mut usage = Usage::default();
    let judged = policy.judge(
        "dev/Dockerfile",
        found.findings,
        &found.comments,
        |_| true,
        &mut usage,
    );
    let kept: Vec<_> = judged.kept.iter().map(|f| f.rule).collect();
    assert_eq!(kept, [Rule::RuntimeRoot]);
    let skipped: Vec<_> = judged
        .skipped
        .iter()
        .map(|(f, s)| (f.rule, s.reason.as_str()))
        .collect();
    assert_eq!(
        skipped,
        [
            (Rule::BasePin, "local images"),
            (Rule::ShellForm, "just now")
        ]
    );
    assert_eq!(policy.off("runtime-base"), Some("base chosen elsewhere"));
    assert_eq!(policy.off("runtime-root"), None);
    let (config_problems, run_problems) = policy.problems(&usage);
    let ids: Vec<_> = config_problems.iter().map(|p| p.rule).collect();
    assert_eq!(ids, ["skip-no-reason", "skip-unused"]);
    assert_eq!(run_problems, []);
}

#[test]
fn a_config_skip_without_a_reason_is_ignored_and_reported() {
    let text = r#"
        [[skip]]
        rule = "build-base-pin"
        path = "**"
        [[skip]]
        rule = "build-base-pin"
        path = "**"
        reason = "   "
    "#;
    let config = Config::parse(text, |id| entry(id).map_or(&[], |e| e.options)).unwrap();
    let policy = Policy::new(config, Vec::new(), |id| entry(id).is_some()).unwrap();
    let found = scan("FROM debian\n", &[]).unwrap();
    let mut usage = Usage::default();
    let judged = policy.judge(
        "Dockerfile",
        found.findings,
        &found.comments,
        |_| true,
        &mut usage,
    );
    assert!(judged.kept.iter().any(|f| f.rule == Rule::BasePin));
    assert_eq!(judged.skipped.len(), 0);
    let (config_problems, _) = policy.problems(&usage);
    let problems: Vec<_> = config_problems
        .iter()
        .map(|p| (p.rule, p.detail.as_str()))
        .collect();
    let expected = (
        "skip-no-reason",
        "skip of build-base-pin for ** gives no reason, so it does not apply",
    );
    assert_eq!(problems, [expected, expected]);
}

#[test]
fn unknown_ids_keys_and_options_are_errors() {
    let options = |id: &str| entry(id).map_or(&[][..], |e| e.options);
    assert!(Config::parse("colour = 1", options).is_err());
    assert!(Config::parse("[rules.runtime-base]\nweight = 1", options).is_err());
    assert!(Config::parse("[rules.runtime-root]\noptions = { x = [] }", options).is_err());
    let config = Config::parse("[rules.no-such]\nenabled = false", options).unwrap();
    assert!(Policy::new(config, Vec::new(), |id| entry(id).is_some()).is_err());
}

#[test]
fn another_minimal_base_is_an_option() {
    let text = "FROM registry.example.com/base/static\nUSER 1\n";
    let with = scan(text, &["registry.example.com/base/".to_owned()]).unwrap();
    assert!(with.findings.iter().all(|f| f.rule != Rule::RuntimeBase));
}

#[test]
fn a_runtime_base_marker_on_an_earlier_stage_is_not_an_unused_skip() {
    let text = "# runtime-base: git is needed\nFROM scratch AS tools\nFROM scratch\nUSER 1\n";
    let ids = broken(text).unwrap();
    assert!(!ids.contains(&"skip-unused"), "{ids:?}");
}

#[test]
fn a_tool_built_twice_around_another_is_reported_once() {
    let text = "FROM scratch\nRUN cargo fetch && npm ci && cargo build --release\n";
    let found = scan(text, &[]).unwrap();
    let cargo = found
        .findings
        .iter()
        .filter(|f| f.rule == Rule::CacheMount && f.detail.starts_with("cargo"))
        .count();
    assert_eq!(cargo, 1, "{:?}", found.findings);
}
