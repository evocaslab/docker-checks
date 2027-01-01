# Changelog

## Unreleased

New:

- `compose`: six rules over the merged model of `docker compose config` (`compose-config`, `compose-merge-ports`,
  `compose-ports-open` as a warning, `compose-limits`, `compose-ready`, `compose-obsolete` with a safe fix). Nothing is
  interpolated or fetched, Compose's own text is never printed, and without Docker Compose the model rules are
  `unknown`.
- `compose`: five rules about what a service may do to its host: `compose-privileged`, `compose-engine-socket` (the
  Docker or Podman socket, a folder that holds it, or `use_api_socket`) and `compose-cap-add` fail a run;
  `compose-cap-drop` and `compose-read-only` are warnings.
- A logo, a favicon for the docs page and colour tokens, built from `brand/brand.yaml`.
- **`check` without a file name checks every Dockerfile** in the folder and below that git does not ignore
  (`Dockerfile`, `Dockerfile.*`, `Containerfile`, `*.Dockerfile`), and `--fix` fixes them. It checked `./Dockerfile`
  only and did not say that there were others. Name `Dockerfile` for the old behaviour. Outside a git repository it is
  still `./Dockerfile`, and that is said.

Rules that report more than before:

- **A file without `FROM` is `not checked` and exits 2.** An empty file, or one that is no Dockerfile, passed when the
  other tools were left out.
- `runtime-root` follows `ARG` and `ENV` values in `USER`, sees `USER 00` and `USER :group`, and reports a `USER` from
  an `ARG` that has no value in the file.
- `build-base-pin` reports an image named by `COPY --from=` without a tag and digest.
- `runtime-install` sees the exec form of `RUN`, and `runtime-add-url` a URL held in a variable.
- The build rules find the program behind the options of `sudo`, `env`, `nice`, `exec` and `time` (`sudo -E cargo
  build`, `env -u NAME cargo build`).
- `runtime-install` sees an install with options between the manager and its verb (`apk --no-cache add`).
- `runtime-healthcheck` reports every shell-form `HEALTHCHECK CMD` on `scratch` and distroless without a `debug`
  tag, sees `ash`, `dash`, `busybox` and a program behind `timeout`, and follows a stage name.
- `runtime-base` no longer takes an image that only starts with `scratch` for `scratch`.
- `RUN <<\EOF` is read as a heredoc, so its body is judged.
- `skip-unused` reports a skip comment that names no rule.
- `compose-merge-ports` sees a port without a host port that stays open beside a narrower one.
- The build rules read an exec-form `RUN` of a shell with `-lc` or `-ce`, as they did with `-c` and `-ec`.
- `runtime-healthcheck` finds the program behind `env -u NAME` and `env -C DIR`.
- A `--mount` whose whole value is quoted counts as a cache mount, so `build-cache-mount` no longer reports it.
- A JSON Compose file that starts with spaces is checked, not skipped.
- A port with an address and no host port is shown as `127.0.0.1::80`.

Faster:

- `check` asks `docker build --check` and hadolint about up to 8 files at a time, not one after another. The report is
  the same and in the same order. On a repository with 14 Dockerfiles: from about 6 s to about 2 s.

Other fixes:

- `check` exits 2 for a path that is not a regular file, so `check /dev/stdin` and `check <(...)` do too; they
  passed without the other tools before.
- `runtime-base` and `runtime-root` follow stage names, inherited `USER` and `ARG` defaults in `FROM`.
- `runtime-healthcheck` no longer reads the arguments of an exec form as programs.
- `${VAR:-x}`, `${VAR-x}`, `${VAR:+x}` and `${VAR+x}` are expanded as Docker expands them.
- `compose` does not ask Compose about a file that cannot be read, so it is not reported as broken.
- The address family of `${IP:-127.0.0.1}` is that of its default.
- `build-cache-mount` reports a tool once for one `RUN`.
- A nested reference such as `${A:-${B:-scratch}}` is expanded to its value without a stray `}`.

## 0.1.0 - 2026-12-24

- First version: eleven rules, `docker buildx build --check` and hadolint in the same report, text and `check-result/1`
  output, pre-commit hooks.
- A rule catalogue ([docs/rules.md](docs/rules.md), `rules`, `explain`), a `docker-checks.toml` config, and skips
  that always need a reason and are reported when they match nothing.
- A wanted hadolint or buildx that is not installed is recorded as `error`, so a strict score cannot accept a run
  that skipped it.
- `check --fix` writes the safe fixes and `check --diff` prints them; every rule says whether its fix is safe,
  unsafe or none.
- Continuation lines are joined as Docker joins them, mount option keys are read in any case, and a byte order
  mark no longer hides the findings of a file.
