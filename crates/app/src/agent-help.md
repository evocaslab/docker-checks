# docker-checks for agents

    docker-checks check [FILES]... [--json] [--subject NAME] [--no-buildx] [--no-hadolint]
    docker-checks agent-help

Exit codes: 0 clean, 1 findings, 2 a file or a wanted tool was not checked (never call that clean).

`--json` prints one record per line. Record schema: `check-result/1` (schema_version 1): `subject`, `check` (the rule
id), `checker`, `outcome` (`pass`, `fail`, `warn`, `info` for an ignored finding, `unknown` or `error` when not
checked), `weight`, `confidence`, `evidence` (line, detail and fix) and `part` (the file).

Accept a finding only with a reason: `# docker-checks: ignore=<rule-id> <reason>` above the instruction.
