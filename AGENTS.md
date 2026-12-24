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

## Layout

See [ARCHITECTURE.md](ARCHITECTURE.md).
