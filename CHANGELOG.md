# Changelog

## 0.1.0 (prepared 2026-12-24, not tagged)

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
- `compose`: six rules over the merged model of `docker compose config` (`compose-config`, `compose-merge-ports`,
  `compose-ports-open` as a warning, `compose-limits`, `compose-ready`, `compose-obsolete` with a safe fix). Nothing is
  interpolated or fetched, Compose's own text is never printed, and without Docker Compose the model rules are
  `unknown`.
- A logo, a favicon for the docs page and colour tokens, built from `brand/brand.yaml`.
