---
name: docker-checks
description: Check a Dockerfile for runtime image, build cache and pinning problems, with docker build --check and
  hadolint in the same report. Use after writing or changing a Dockerfile.
license: MIT OR Apache-2.0
---

# docker-checks

```bash
docker-checks check path/to/Dockerfile
```

- Each finding is `file:line: rule detail; fix: ...`. Fix the cause.
- Exit 0 is clean, 1 is findings, 2 means a file or a tool was not checked: report that, do not call it clean.
- Accept a finding only with a real reason: `# docker-checks: ignore=<rule-id> <reason>` above the instruction.
- `--json` gives one `check-result/1` record per line (schema_version 1).
- `docker-checks agent-help` prints the commands, exit codes and record fields.
