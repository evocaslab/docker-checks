# Configuration

## Skip or change a rule

Every skip needs a reason, and a skipped finding is still listed and counted.

One instruction, in the comment block above it (also for `hadolint/<code>` and `buildkit/<name>`):

```dockerfile
# docker-checks: ignore=runtime-install added=2026-12-24 the tool it needs has no static build
RUN apk add --no-cache git
```

`# runtime-base: <reason>` above `FROM` does the same for `runtime-base`, `# build-cache: <reason>` for the five build
rules.

One run:

```bash
docker-checks check --skip "runtime-root:binds port 80 for this test"
```

A whole repository, in `docker-checks.toml` (read from the current directory, or `--config FILE`):

```toml
[rules.runtime-healthcheck]
enabled = false
reason = "the orchestrator probes the service"

[rules.runtime-base]
options = { also-minimal = ["registry.example.com/base/"] }

[rules.build-base-pin]
paths = ["docker/release/**"]
reason = "only release images must be reproducible"

[[skip]]
rule = "runtime-install"
path = "docker/dev.Dockerfile"
reason = "development image"
added = "2026-12-24"
```

Unknown rule ids and keys are errors. A rule that is off is listed as off with its reason, never as a pass. In the
JSON records a skipped finding keeps its outcome and carries a suppression; OmmaScore honours it only with an `added`
date, and for at most 90 days.
