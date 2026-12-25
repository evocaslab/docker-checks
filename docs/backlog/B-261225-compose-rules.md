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
| `compose-merge-ports` | one host port taken twice, or an override that added to `ports` instead of `!override` |
| `compose-ports-open` | warning: a port published without a host address |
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
tests that need Docker (Compose 5.1.3). An independent review then found leaks, a network call, a hang, false
passes and false findings; each has a test in `crates/app/tests/compose.rs` or the core module.

Known gaps:

- A combination is checked with all its profiles on when none is declared; only services in the `never` profile
  (option `off-profiles`) are left out.
- A file that is only a fragment is `unknown` when checked alone; declare the combination it belongs to.
- Docker still reads the `.env` of an included project.
- Compose is run through `/bin/sh`, which kills its process group, so the tool runs on Unix only.
- Names that are keys (services) and skip reasons are printed; values of a file or of the config are not
  (`no_marked_value_is_printed_by_any_rule`). A `version` that is not a number is reported and not removed.
- Values that variables would give are not checked.
