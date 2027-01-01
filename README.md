# docker-checks

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/generated/wordmark-dark.svg">
  <img alt="docker-checks logo" src="brand/generated/wordmark.svg" height="56">
</picture>

**One report: Dockerfile rules, BuildKit checks and hadolint. Compose rules too.**

<!-- dossier:readme-badges:start -->

[![CI](https://github.com/evocaslab/docker-checks/actions/workflows/ci.yml/badge.svg)](https://github.com/evocaslab/docker-checks/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/tag/evocaslab/docker-checks?sort=semver&label=release)](https://github.com/evocaslab/docker-checks/tags) [![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](https://github.com/evocaslab/docker-checks/blob/HEAD/LICENSE) ![MSRV 1.100](https://img.shields.io/badge/MSRV-1.100-blue)

<!-- dossier:readme-badges:end -->

Status: alpha, first release [v0.1.0](https://github.com/evocaslab/docker-checks/releases/tag/v0.1.0). The name may
still change.

## Install 📦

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

## Use 🚀

Here with its own rules only, on a three-line Dockerfile:

```bash
docker-checks check --no-buildx --no-hadolint Dockerfile
```

```text
Dockerfile:1: runtime-base runtime stage FROM debian:trixie-slim is not a minimal base; fix: Use distroless, scratch or Wolfi, or say why not: `# runtime-base: <reason>` above FROM.
Dockerfile:1: runtime-root runtime stage runs as root; fix: Add `USER <uid>` or use a `:nonroot` tag.
Dockerfile:1: build-base-pin base image debian:trixie-slim is not pinned by tag and digest; fix: Write `name:tag@sha256:<digest>`.
Dockerfile:2: runtime-install package install in the runtime stage; fix: Install in a build stage and COPY the result.
Dockerfile:3: runtime-shell-form CMD in shell form; fix: Use the exec form: `["/app", "arg"]`. Changes behaviour, so not applied: `CMD ["curl", "--version"]`
docker buildx build --check skipped by option
hadolint skipped by option
1 file(s): 5 finding(s), 0 skipped, 0 rule(s) off, 0 check(s) not run
```

## Docs 📚

- [Usage](docs/usage.md): all Dockerfiles at once, exit codes, Compose files, automatic fixes, pre-commit.
- [Rules](docs/rules.md): what each rule finds, why, and an example.
- [Configuration](docs/configuration.md): skip or change a rule.
- [Why this tool](WHY.md): the problem, and how other tools compare.
- [User stories](docs/user-stories.md): what people use it for.
- [Architecture](ARCHITECTURE.md): how it is built.
- [Decisions](docs/decisions/README.md): choices made and their reasons.
- [Changelog](CHANGELOG.md): what changed.
- [Contributing](CONTRIBUTING.md): how to send a change and run the gate.
- [Development flow](docs/dev-flow.md): the path from commit to release.
- [Name and look](docs/brand.md): logo and colours.
- [Security policy](https://github.com/evocaslab/.github/blob/main/SECURITY.md): how to report a vulnerability.

## Compose security checks

See [Compose usage](docs/usage.md#compose-files) for commands and [rules](docs/rules.md) for examples.

| Id | Finds |
| --- | --- |
| `compose-privileged` | a privileged container |
| `compose-engine-socket` | the Docker or Podman socket mounted, also through a parent folder, or `use_api_socket` |
| `compose-cap-add` | an added capability that reaches the host, such as `SYS_ADMIN` |
| `compose-cap-drop` | no `cap_drop` (a warning) |
| `compose-read-only` | a writable root file system (a warning) |

## Use with AI agents 🤖

The skill [`skills/docker-checks/SKILL.md`](skills/docker-checks/SKILL.md) tells a coding agent how to run the tool
and read its output: `npx skills add evocaslab/docker-checks`

## How this is built

Most of this code and documentation is written by AI coding agents (Claude Code and others) under the maintainer's
direction. Changes pass the repository's automated checks before they land: tests, lints and a dependency check. Not
every line is reviewed by a person. The working rules are in [AGENTS.md](AGENTS.md).

## License 📄

Code: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice. Documentation:
[CC BY 4.0](LICENSES/CC-BY-4.0.txt). The name and logo: [TRADEMARKS.md](TRADEMARKS.md).
hadolint (GPL-3.0) and BuildKit are run as separate programs when present; no code or rule text of theirs is in this
repository.
