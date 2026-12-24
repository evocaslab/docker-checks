# docker-checks for agents

    docker-checks check [FILES]... [--json] [--subject NAME] [--no-buildx] [--no-hadolint]
                        [--config FILE] [--skip ID:REASON]... [--fix | --diff]
    docker-checks rules [--config FILE | --markdown | --json]
    docker-checks explain ID
    docker-checks agent-help

Exit codes: 0 clean, 1 findings, 2 a file or a wanted tool was not checked (never call that clean).

`--diff` prints the safe fixes as a patch on stdout (the report goes to stderr) and writes nothing; `--fix` writes
them and checks the result. Unsafe fixes are only named in a finding's help text.

`--json` prints one record per line. Record schema: `check-result/1` (schema_version 1): `subject`, `check` (the rule
id), `checker`, `outcome` (`pass`, `fail`, `warn`, `info` for a rule that is off or a tool left out, `unknown` or
`error` when not checked), `weight`, `confidence`, `evidence` (line, detail and fix), `part` (the file) and
`suppression` on a skipped finding.

`rules --json` prints the whole catalogue as one `rules-export/1` document (`docs/rules-export-1.schema.json`).

Skip a finding only with a real reason: `# docker-checks: ignore=<rule-id> added=YYYY-MM-DD <reason>` above the
instruction. A skip without a reason, or one that matches nothing, is itself a finding.
