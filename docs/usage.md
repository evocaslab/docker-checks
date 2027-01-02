# Usage

`docker-checks` reads Dockerfiles and reports what would make the image larger, slower to build or less safe. It adds
two kinds of rules of its own (the runtime stage, and build caching and pinning) to the findings of
`docker buildx build --check` and [hadolint](https://github.com/hadolint/hadolint), all in one format. Nothing is
built.

## The default branch

For what is newer than the release, build the default branch:

```bash
cargo install --git https://github.com/evocaslab/docker-checks --locked docker-checks
```

`docker-checks --version` prints the version and the commit it was built from. The `compose` command below is not in
v0.1.0, and there `check` without a file name reads `./Dockerfile` only: build from source to use them.

## Check Dockerfiles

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

What each rule finds: [rules.md](rules.md). Skipping or changing one: [configuration.md](configuration.md).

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
| `compose-privileged` | a privileged container |
| `compose-engine-socket` | the Docker or Podman socket mounted, also through a parent folder, or `use_api_socket` |
| `compose-cap-add` | an added capability that reaches the host, such as `SYS_ADMIN` |
| `compose-cap-drop` | no `cap_drop` (a warning) |
| `compose-read-only` | a writable root file system (a warning) |
| `compose-limits` | a long-running service without memory and process limits or a log size cap |
| `compose-ready` | waiting for a database without `service_healthy`, or a database without a health check |
| `compose-obsolete` | the `version` key (safe fix: `--fix` removes it) |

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
