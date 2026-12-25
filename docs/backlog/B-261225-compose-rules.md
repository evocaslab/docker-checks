---
id: B-261225-compose-rules
status: in-progress
requested: 2026-12-25
area: rules
size: l
priority: 0
---

# docker-checks reads Compose files

Compose mistakes hide in the combination of files, so the rules look at the merged model that
`docker compose config --format json` gives. Without Docker the answer is "unknown", never a pass. `config` can
expand secrets, so it runs with `--no-interpolate --no-env-resolution --env-file /dev/null`, and only the fields a
rule needs are read.

## Slice 1

Each rule has an id, a reason, a bad and a good example (catalogue and `docs/rules.md`), is configurable and can be
skipped with a reason.

| Rule | Finds |
| --- | --- |
| `compose-config` | a declared combination of files and profiles that does not parse |
| `compose-merge-ports` | an override that added to `ports` where it meant to replace (`!override`) |
| `compose-limits` | a long-running service without memory and process limits or a log size cap |
| `compose-ready` | a service that waits for a database without `service_healthy`, or a database without a health check |
| `compose-obsolete` | the `version:` key; safe fix: remove it |

## Done when

- [x] the five rules run by `docker-checks compose`, with fixtures, and hosted CI passes
- [x] a test with real Compose shows a secret from an env file in no output
- [x] a test with real Compose shows the safe fix keeps the config model
- [x] without Docker every merged-model rule is `unknown` and the exit code is not 0

## Not in scope (later slices)

- `compose-hardening`: privileged, capabilities, `no-new-privileges`, read-only root file system, Docker socket.
- `compose-dev-only`: source mounts, `develop.watch` and debug ports only in a `dev` profile or override.
- `compose-local-override`: the machine's own override file is git-ignored and an example of it is committed.
- Keys other than `version` that a command ignores. Compose documents no other obsolete key; `deploy` settings that
  only Swarm reads stay, as `docker stack deploy` needs them.

## Must hold

- No value of `environment` or of an env file in any output: test `a_secret_reaches_no_output`.
- A combination that was not parsed gives no `pass`: test `without_docker_the_model_rules_are_unknown`.

## Open

none

## Progress

Slice 1 is on branch `claude/compose-rules` (draft PR 5), not merged. Hosted CI passed at `27eaaae`, including the
tests that need Docker (Compose 5.1.3).

Known gaps:

- A combination is checked with all its profiles on when none is declared, so a service that a file turns off
  with a profile (to mean "never") is still held to `compose-limits`. A declared combination avoids it.
- A file that is only a fragment (it gets its images from another file) is reported when checked alone; declare
  the combination it belongs to.
- Values that variables would give are not checked.
