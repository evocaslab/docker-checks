# docker-checks for agents

    docker-checks check [FILES]... [--json] [--subject NAME] [--no-buildx] [--no-hadolint]
                        [--config FILE] [--skip ID:REASON]... [--fix | --diff]
    docker-checks compose [FILES]... [--profile NAME]... [--json] [--config FILE] [--skip ID:REASON]...
                          [--fix | --diff]
    docker-checks rules [--config FILE]
    docker-checks explain ID
    docker-checks agent-help

`check` without FILES takes every Dockerfile here and below that git does not ignore (`--fix` too); outside a git
repository only ./Dockerfile, said on stderr.

Exit codes: 0 clean, 1 findings, 2 a file or a wanted tool was not checked (never call that clean).

`compose` checks the merged model of `docker compose config` (FILES are one combination; without any, the declared
`rules.compose-config` combinations, else compose.yaml and its override). Without Docker Compose the model rules are
`unknown`. It never interpolates, so variables are not checked by value. It fetches no remote file, and one Compose
call may take `--timeout` seconds (20); both end as `unknown`.

`--diff` prints the safe fixes as a patch on stdout (the report goes to stderr) and writes nothing; `--fix` writes
them and checks the result. Unsafe fixes are only named in a finding's help text. The patch has no context
(`git apply --unidiff-zero -p0`).

`--json` prints one record per line. Record schema: `check-result/1` (schema_version 1): `subject`, `check` (the rule
id), `checker`, `outcome` (`pass`, `fail`, `warn`, `info` for a rule that is off or a tool left out, `unknown` or
`error` when not checked), `weight`, `confidence`, `evidence` (line, detail and fix), `part` (the file) and
`suppression` on a skipped finding.

Skip a finding only with a real reason: `# docker-checks: ignore=<rule-id> added=YYYY-MM-DD <reason>` above the
instruction. A skip without a reason, or one that matches nothing, is itself a finding.
