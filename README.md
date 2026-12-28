# docker-checks

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/generated/wordmark-dark.svg">
  <img alt="docker-checks logo" src="brand/generated/wordmark.svg" height="56">
</picture>

**One report: Dockerfile rules, BuildKit checks and hadolint. Compose rules too.**

<!-- dossier:readme-badges:start -->

[![CI](https://github.com/evocaslab/docker-checks/actions/workflows/ci.yml/badge.svg)](https://github.com/evocaslab/docker-checks/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/tag/evocaslab/docker-checks?sort=semver&label=release)](https://github.com/evocaslab/docker-checks/tags) [![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](https://github.com/evocaslab/docker-checks/blob/HEAD/LICENSE) ![MSRV 1.100](https://img.shields.io/badge/MSRV-1.100-blue)

<!-- dossier:readme-badges:end -->

`docker-checks` reads Dockerfiles and reports what would make the image larger, slower to build or less safe. It adds
two kinds of rules of its own (the runtime stage, and build caching and pinning) to the findings of
`docker buildx build --check` and [hadolint](https://github.com/hadolint/hadolint), all in one format. Nothing is
built.

Status: alpha, first release [v0.1.0](https://github.com/evocaslab/docker-checks/releases/tag/v0.1.0). The name may
still change. Why this tool: [WHY.md](WHY.md).
How it is built: [ARCHITECTURE.md](ARCHITECTURE.md). What people use it for: [docs/user-stories.md](docs/user-stories.md).
Name and look: [docs/brand.md](docs/brand.md). Changes: [CHANGELOG.md](CHANGELOG.md).
Decisions: [docs/decisions/](docs/decisions/README.md).

## Install

On Linux x86-64, take the released binary:

```bash
base=https://github.com/evocaslab/docker-checks/releases/download/v0.1.0
curl -fLO "$base/docker-checks-v0.1.0-linux-x86_64.tar.gz"
curl -fLO "$base/SHA256SUMS"
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf docker-checks-v0.1.0-linux-x86_64.tar.gz
install -Dm755 docker-checks ~/.local/bin/docker-checks
```

Elsewhere, build the release with Rust 1.100 or newer (it is not on crates.io):

<!-- dossier:readme-install:start -->

```bash
cargo install --locked --git https://github.com/evocaslab/docker-checks --tag v0.1.0 docker-checks
```

<!-- dossier:readme-install:end -->

For what is newer than the release, build the default branch:

```bash
cargo install --git https://github.com/evocaslab/docker-checks --locked docker-checks
```

`docker-checks --version` prints the version and the commit it was built from. The `compose` command below is not in
v0.1.0, and there `check` without a file name reads `./Dockerfile` only: build from source to use them.

## Quick start

```bash
docker-checks check              # every Dockerfile here and below that git does not ignore
docker-checks check Dockerfile   # only this one
```

`docker` with buildx and `hadolint` are optional to have installed, but never silently skipped: a missing or failing
one is named in the output and the exit code is not 0. `--no-buildx` and `--no-hadolint` leave them out on purpose.

| Exit code | Meaning |
| --- | --- |
| 0 | every wanted check ran and found nothing |
| 1 | findings |
| 2 | a file could not be read, or a wanted tool is missing or failed |

`--json` prints one `check-result/1` record per line, the format of
[OmmaScore](https://github.com/evocaslab/ommascore).

## Compose files

```bash
docker-checks compose                                   # compose.yaml and its override
docker-checks compose compose.yaml compose.prod.yaml --profile worker
```

The rules look at the merged model of `docker compose config`, so the Compose plugin is needed (no daemon). Without it
every rule on the model is `unknown` and the exit code is 2. Compose is run with `--no-interpolate
--no-env-resolution --env-file /dev/null`: neither the project's `.env` nor an `env_file` is read into the model, and
variables stay as written. Docker still reads the `.env` of an included project. Nothing Compose writes is printed: a
combination that does not parse gets a fixed message with the command that shows why. So the check reads the structure;
it does not check the values that variables would give.

No remote file is fetched: a git or OCI `include` or `extends` makes the rules `unknown`, as does a path with a variable
that Compose cannot follow. One `docker compose config` may take 20 s (`--timeout`); then it is killed and the rules
are `unknown`. A service with neither `image` nor `build` is `unknown` too, unless its combination is declared.

Declare the combinations you run, and they are all checked:

```toml
[rules.compose-config]
options = { combinations = ["-f compose.yaml", "-f compose.yaml -f compose.prod.yaml --profile worker"] }
```

Without a declaration and without `--profile`, the files are checked with no profile and with all of them. A skip is a
comment above the service or key: `# docker-checks: ignore=compose-limits <reason>`.

| Id | Finds |
| --- | --- |
| `compose-config` | a combination that does not parse, or names something that is not there |
| `compose-merge-ports` | one host port taken twice, or an override that added to `ports` instead of `!override` |
| `compose-ports-open` | a port published without a host address (a warning: it does not fail the run) |
| `compose-limits` | a long-running service without memory and process limits or a log size cap |
| `compose-ready` | waiting for a database without `service_healthy`, or a database without a health check |
| `compose-obsolete` | the `version` key (safe fix: `--fix` removes it) |

## Rules

| Id | Finds |
| --- | --- |
| `runtime-base` | the last stage starts from a full distribution |
| `runtime-root` | the last stage runs as root |
| `runtime-shell-form` | `ENTRYPOINT` or `CMD` in shell form |
| `runtime-healthcheck` | a `HEALTHCHECK` that needs a shell, `curl` or `wget` in a minimal image |
| `runtime-install` | a package install in the last stage |
| `runtime-add-url` | `ADD` from a URL in the last stage |
| `build-cache-mount` | a cargo, uv, pnpm or npm dependency build without its cache mount |
| `build-cargo-target-locked` | a cached cargo target dir without `sharing=locked` |
| `build-cargo-target-id` | a cached cargo target dir without an `id` |
| `build-base-pin` | an external base without tag and digest |
| `build-apt-docker-clean` | an apt cache mount while `docker-clean` is in place |

Every rule is on by default. Why each exists, an example that raises it and one that does not, its weight and what
it rests on: [docs/rules.md](docs/rules.md), or `docker-checks explain <id>`. `docker-checks rules` lists them with
their state.

Two more rules watch the skips: `skip-no-reason` and `skip-unused` (a skip that matches nothing any more).

## Automatic fixes

```bash
docker-checks check --diff Dockerfile  # show the safe fixes as a patch, write nothing
docker-checks check --fix Dockerfile   # write them, then check the result
```

The patch has no context lines, so that no other line of the file is printed: apply it with
`git apply --unidiff-zero -p0`.

A fix is applied only when the built image behaves the same; `rules` and `explain` show each rule's `fix: safe`,
`unsafe` or `none`. Everything else in the file (comments, continuations, heredocs, line ends) stays byte for byte,
and a skipped finding or a rule that is off is never fixed.

| Rule | Fix |
| --- | --- |
| `build-cargo-target-locked` | safe: adds `sharing=locked`; an explicit `sharing=` is left for you to change |
| `build-cargo-target-id` | unsafe: `id=<project>-target` is proposed, never written (it can merge caches) |
| `runtime-shell-form` | unsafe: the exec form of a plain command is shown, never written (signals and `PID 1` change) |

`<project>` is `--subject`, else the name of the directory that holds the Dockerfile. No id is proposed when the
target holds a variable, the id is already used, the file has several cargo target dirs, another step mounts the
same cache, or an `ONBUILD` mounts one. A mount with quotes, or one that spans or touches a line continuation, is
left alone.

A file is written whole (a new file beside it, then renamed over it) with its mode kept; a symlink stays and its
target is replaced. A read-only or unwritable file is reported and the run exits 2.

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

## pre-commit

With [prek](https://github.com/j178/prek):

```yaml
- repo: https://github.com/evocaslab/docker-checks
  rev: <commit sha>
  hooks:
    - id: docker-checks       # its own rules only
    # - id: docker-checks-all # with docker build --check and hadolint
    # - id: docker-checks-compose # the Compose files; needs docker compose
```

## Use with AI agents

The skill [`skills/docker-checks/SKILL.md`](skills/docker-checks/SKILL.md) tells a coding agent how to run the tool
and read its output:

```bash
npx skills add evocaslab/docker-checks
```

## Develop

```bash
just q-check
```

## How this is built

Most of this code and documentation is written by AI coding agents (Claude Code and others) under the maintainer's
direction. Changes pass the repository's automated checks before they land: tests, lints and a dependency check. Not
every line is reviewed by a person. The working rules are in [AGENTS.md](AGENTS.md).

## Security

See the [security policy](https://github.com/evocaslab/.github/blob/main/SECURITY.md).

## License

Code: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice. Documentation:
[CC BY 4.0](LICENSES/CC-BY-4.0.txt). The name and logo: [TRADEMARKS.md](TRADEMARKS.md). Contributing:
[CONTRIBUTING.md](CONTRIBUTING.md).

hadolint (GPL-3.0) and BuildKit are run as separate programs when present; no code or rule text of theirs is in this
repository.
