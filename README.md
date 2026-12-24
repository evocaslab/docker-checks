# docker-checks

**Dockerfile rules, docker build --check and hadolint in one report.**

`docker-checks` reads Dockerfiles and reports what would make the image larger, slower to build or less safe. It adds
two kinds of rules of its own (the runtime stage, and build caching and pinning) to the findings of
`docker buildx build --check` and [hadolint](https://github.com/hadolint/hadolint), all in one format. Nothing is
built.

Status: alpha. The name may still change, and nothing is published or released yet. Why this tool: [WHY.md](WHY.md).
How it is built: [ARCHITECTURE.md](ARCHITECTURE.md). What people use it for: [docs/user-stories.md](docs/user-stories.md).
Name and look: [docs/brand.md](docs/brand.md). Changes: [CHANGELOG.md](CHANGELOG.md).
Decisions: [docs/decisions/](docs/decisions/README.md).

## Quick start

```bash
cargo install --git https://github.com/evocaslab/docker-checks --locked docker-checks
docker-checks check Dockerfile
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
| `build-base-pin` | an external base without tag and digest |
| `build-apt-docker-clean` | an apt cache mount while `docker-clean` is in place |

A finding is accepted with a comment that gives a reason, in the comment block above the instruction:

```dockerfile
# docker-checks: ignore=runtime-install the tool it needs has no static build
RUN apk add --no-cache git
```

`# runtime-base: <reason>` above `FROM` does the same for `runtime-base`.

## pre-commit

With [prek](https://github.com/j178/prek):

```yaml
- repo: https://github.com/evocaslab/docker-checks
  rev: <commit sha>
  hooks:
    - id: docker-checks       # its own rules only
    # - id: docker-checks-all # with docker build --check and hadolint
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
