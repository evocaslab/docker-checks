---
name: docker-checks
description: Check a Dockerfile for runtime image, build cache and pinning problems, with docker build --check and
  hadolint in the same report; Compose files as merged. Use after writing or changing a Dockerfile or a Compose file.
license: MIT OR Apache-2.0
---

# docker-checks

```bash
docker-checks check path/to/Dockerfile
docker-checks compose [compose.yaml compose.prod.yaml] [--profile NAME]
```

- Each finding is `file:line: rule detail; fix: ...`. Fix the cause.
- `--diff` shows the safe fixes, `--fix` writes them; fix the other findings yourself.
- Exit 0 is clean, 1 is findings, 2 means a file or a tool was not checked: report that, do not call it clean.
- `docker-checks explain <rule-id>` says why a rule exists and how to fix a finding.
- Skip a finding only with a real reason: `# docker-checks: ignore=<rule-id> added=YYYY-MM-DD <reason>` above
  the instruction. A skip without a reason, or one that matches nothing, is itself a finding. Do not turn rules
  off in `docker-checks.toml` to make a run pass.
- `--json` gives one `check-result/1` record per line (schema_version 1).
- `docker-checks agent-help` prints the commands, exit codes and record fields.
