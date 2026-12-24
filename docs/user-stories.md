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

## US-1: stop a bad Dockerfile from landing

```yaml
schema: 1
id: US-1
actor: maintainer
goal: stop a bad Dockerfile from landing
why: so that a broken rule is seen before it is merged
status: built
accept:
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
  - gwt: "Given an ignore comment with a reason above an instruction, when I check the file, then the finding is listed as ignored with that reason."
    test: an_ignored_finding_keeps_its_reason
  - gwt: "Given an ignore comment without a reason, when I check the file, then the finding stays."
    test: an_ignore_comment_without_a_reason_does_not_count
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
  - gwt: "Given a Dockerfile, when I run `docker-checks check --json`, then every line is a valid check-result/1 record and a missing tool is `unknown`."
    test: json_is_one_valid_check_result_per_line
proof:
  cmd: docker-checks check --json
```
