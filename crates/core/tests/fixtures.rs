//! Each rule has fixtures in `tests/fixtures/<rule id>/`: `fail-*` files raise the rule, `pass-*` files do not.

use std::fs;
use std::path::Path;

use docker_checks_core::{Rule, analyze};

#[test]
fn every_rule_has_passing_and_failing_fixtures_that_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut wrong = Vec::new();
    for rule in Rule::ALL {
        let mut seen = [0, 0];
        for entry in fs::read_dir(root.join(rule.id())).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let fails = name.starts_with("fail-");
            assert!(fails || name.starts_with("pass-"), "{name}");
            seen[usize::from(fails)] += 1;
            let report = analyze(&fs::read_to_string(&path).unwrap()).unwrap();
            if report.findings.iter().any(|f| f.rule == rule) != fails {
                wrong.push(format!("{}/{name}: {:?}", rule.id(), report.findings));
            }
        }
        assert!(seen[0] > 0 && seen[1] > 0, "{} needs both kinds", rule.id());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_ignore_comment_without_a_reason_does_not_count() {
    let text = "# docker-checks: ignore=build-base-pin\nFROM debian\n";
    let report = analyze(text).unwrap();
    let finding = report.findings.iter().find(|f| f.rule == Rule::BasePin);
    assert!(finding.unwrap().detail.contains("needs a reason"));
    for text in [
        "# build-cache:\nFROM debian\n",
        "# build-cache: x\n\nFROM debian\n",
    ] {
        let report = analyze(text).unwrap();
        assert!(
            report.findings.iter().any(|f| f.rule == Rule::BasePin),
            "{text}"
        );
    }
}

#[test]
fn an_ignored_finding_keeps_its_reason() {
    let text = "# docker-checks: ignore=build-base-pin a local image\nFROM local-base\n";
    let report = analyze(text).unwrap();
    let ignored: Vec<_> = report
        .ignored
        .iter()
        .map(|i| (i.rule, i.line, i.reason.as_str()))
        .collect();
    assert_eq!(ignored, [(Rule::BasePin, 2, "a local image")]);
}
