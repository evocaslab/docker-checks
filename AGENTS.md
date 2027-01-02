# docker-checks: instructions for AI agents

A Rust command that checks Dockerfiles. Public repository: no private project, client, person or machine names and no
local paths in code, docs, fixtures or commits.

## Rules

- `just q-check` passes before a commit is pushed.
- Test first: a rule change starts with a fixture in `crates/core/tests/fixtures/<rule id>/`.
- A check that did not run is never reported as a pass.
- Rule ids are stable: never rename or reuse one.
- Do not read or copy the source or rule text of GPL or AGPL Dockerfile linters.
- Publishing a crate, a tag or a release is the maintainer's decision.
- A release: the version in `Cargo.toml`, a dated changelog section, then the tag `vX.Y.Z` on main, which the
  release workflow builds.

## Development flow

dev-flow: tool

This repo is a tool: released by a `vX.Y.Z` tag, no environments and no deploy.

- Development flow: [docs/dev-flow.md](docs/dev-flow.md); the tiers are declared in `dev-flow.toml`.
- T0 commit: `git commit`, with the hooks of `.pre-commit-config.yaml`. T1 push: `just q-check`, advisory. T2 landing:
  a pull request whose required check `gate` passed. T3 after merge: the workflow `dev-flow`. T4 nightly: none.
- A refusal at commit or landing is fixed at its cause on the branch, then run again. Never `--no-verify` or `SKIP=`;
  a weakened gate needs a `Gate-change:` line.
- WIP is committed (T0) and pushed. An unlanded or WIP branch merges `origin/main` first, then continues, and lands
  only by the dev flow.

## Layout

See [ARCHITECTURE.md](ARCHITECTURE.md).
