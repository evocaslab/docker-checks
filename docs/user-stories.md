# User stories: docker-checks

One entry per goal a person or agent reaches with `docker-checks`, with the Given/When/Then lines that confirm it.
The code map is in [ARCHITECTURE.md](../ARCHITECTURE.md); the commands are in the [README](../README.md).

## Index

| Id | Goal | Actor | Status |
| --- | --- | --- | --- |
| US-1 | stop a bad Dockerfile from landing | maintainer | built |
| US-2 | read every checker's findings in one report | developer | built |
| US-3 | accept a finding and say why | developer | built |
| US-4 | get records a score can be computed from | CI job | built |
| US-5 | read why a rule exists and change it for one repository | developer | built |
| US-6 | fix what can be fixed without changing behaviour | developer | built |
| US-7 | see the mistakes that only the merged Compose files show | developer | built |

## US-1: stop a bad Dockerfile from landing

```yaml
schema: 1
id: US-1
actor: maintainer
goal: stop a bad Dockerfile from landing
why: so that a broken rule is seen before it is merged
status: built
accept:
  - gwt: "Given a repository with several Dockerfiles, when I run `docker-checks check` without a name, then every one is checked."
    test: without_a_named_file_every_dockerfile_is_checked
  - gwt: "Given a Dockerfile with an unpinned base, when I run `docker-checks check`, then it names the line and rule and exits 1."
    test: exit_codes_and_text
proof:
  cmd: docker-checks check
```

## US-2: read every checker's findings in one report

```yaml
schema: 1
id: US-2
actor: developer
goal: read every checker's findings in one report
why: so that I do not run and compare three tools
status: built
accept:
  - gwt: "Given hadolint and BuildKit report findings, when I run `docker-checks check`, then both appear in the same line format."
    test: external_findings_share_the_format
  - gwt: "Given one of them is not installed, when I run the same command, then it is named as not run and the exit code is not 0."
    test: a_missing_tool_is_named_and_never_passes
proof:
  cmd: docker-checks check
```

## US-3: accept a finding and say why

```yaml
schema: 1
id: US-3
actor: developer
goal: accept a finding and say why
why: so that an exception stays visible next to the line
status: built
accept:
  - gwt: "Given an ignore comment with a reason above an instruction, when I check the file, then the finding is listed as skipped with that reason."
    test: a_skip_is_counted_and_carried_as_a_suppression
  - gwt: "Given an ignore comment without a reason, when I check the file, then the finding stays."
    test: a_skip_without_a_reason_is_a_finding_and_skips_nothing
proof:
  cmd: docker-checks check
```

## US-4: get records a score can be computed from

```yaml
schema: 1
id: US-4
actor: CI job
goal: get records a score can be computed from
why: so that a tool that did not run never counts as a pass
status: built
accept:
  - gwt: "Given a Dockerfile, when I run `docker-checks check --json`, then every line is a valid check-result/1 record and a wanted tool that is missing is `error`."
    test: json_is_one_valid_check_result_per_line
proof:
  cmd: docker-checks check --json
```

## US-5: read why a rule exists and change it for one repository

```yaml
schema: 1
id: US-5
actor: developer
goal: read why a rule exists and change it for one repository
why: so that the strict default can be bent openly
status: built
accept:
  - gwt: "Given a rule id, when I run `docker-checks explain <id>`, then I see why, both examples, the fix, weight and basis."
    test: rules_and_explain_read_the_catalogue
  - gwt: "Given a config that turns a rule off with a reason, when I check a file, then the rule is listed as off, never as a pass."
    test: a_config_turns_a_rule_off_aloud_and_refuses_unknown_ids
proof:
  cmd: docker-checks rules
```

## US-6: fix what can be fixed without changing behaviour

```yaml
schema: 1
id: US-6
actor: developer
goal: fix what can be fixed without changing behaviour
why: so that the mechanical findings cost no editing and no surprise
status: built
accept:
  - gwt: "Given a cargo target cache without sharing or id, when I run `docker-checks check --fix`, then sharing is added, an id is only proposed, the rest of the file is unchanged and a second run changes nothing."
    test: fix_writes_the_safe_fixes_once_and_checks_the_result
  - gwt: "Given the same file, when I run `docker-checks check --diff`, then the patch is printed and nothing is written."
    test: diff_prints_the_safe_fixes_and_writes_nothing
  - gwt: "Given a shell-form CMD or a skipped finding, when I run `--fix`, then the file stays."
    test: fix_leaves_skipped_and_unsafe_findings
proof:
  cmd: docker-checks check --diff
```

## US-7: see the mistakes that only the merged Compose files show

```yaml
schema: 1
id: US-7
actor: developer
goal: see the mistakes that only the merged Compose files show
why: so that an override or a profile does not break or open a service unnoticed
status: built
accept:
  - gwt: "Given an override that adds a port, when I run `docker-checks compose`, then it names the file and line."
    test: every_compose_rule_has_passing_and_failing_fixtures_that_hold
  - gwt: "Given no Docker Compose, when I run it, then the model rules are unknown and the exit code is 2."
    test: without_docker_the_model_rules_are_unknown
proof:
  cmd: docker-checks compose
```
