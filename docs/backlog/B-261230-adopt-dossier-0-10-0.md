---
id: B-261230-adopt-dossier-0-10-0
status: todo
requested: 2026-12-30
area: tooling
priority: 0
size: s
source: adopt-dossier
---

# adopt dossier 0.10.0

evocaslab/dossier released 0.10.0; this repo uses 0.9.0.

## Uses

- `.pre-commit-config.yaml`: `https://github.com/evocaslab/dossier` v0.9.0

## Dependants of this release

evocaslab/anchor, evocaslab/atlas, evocaslab/auth, evocaslab/brandforge, evocaslab/docker-checks,
evocaslab/extension-kit, evocaslab/extension-store, evocaslab/keel, evocaslab/machine-stress,
evocaslab/needs, evocaslab/ommascore, evocaslab/pre-commit-just, evocaslab/public-ready,
evocaslab/routes, evocaslab/rs_lib_i_app_root_folder, evocaslab/rust_crate_to_workspace,
evocaslab/shelfkeeper, evocaslab/svgward, evocaslab/tgferry, evocaslab/tierline, evocaslab/ui,
evocaslab/uv_upgrade (and 2 not named here)

## Public API

API change since v0.9.0: 0 removed or changed, 3 added.

Added or new form:

```text
crates/dossier/src/checks/features.rs: pub id: String
crates/dossier/src/checks/features.rs: pub usecases: Vec<String>
crates/dossier/src/checks/mod.rs: pub fn run_stories_with_results(root: &Path, result_files: &[Pa...
```

## Changelog highlights

```text
**0.10.0**
- **Release:** the macOS wheels are cross-built on Linux with Zig; the release needs no macOS
  runner.
- **Release:** a version tag now publishes the crate `evocaslab-dossier` to crates.io from
  `release.yml` (trusted publishing, no stored token); a version already there is skipped.
- **`dossier check stories --results FILE`:** reads one or more JUnit XML reports (pytest, `cargo
  nextest`, vitest) and proves that every `built` accept line's `test:` ran and passed. Reports `N
  of M lines passed` per story and names uncounted lines (`failed`, `skipped`, `absent`). Fails when
  the story is in `usecases` of a `public: true` feature in `docs/features.yaml`, warns otherwise,
  and exits 2 (`unknown`) on unreadable or non-XML files.
- **`dossier index` and `dossier trace`:** `dossier index [--json]` lists story ids (with status and
  `file:line`), retired ids, and feature ids from `docs/user-stories.md` and `docs/features.yaml`.
  `dossier trace --items FILE [--diff BASE..HEAD]` checks a generic JSON list of items (`id`,
  `affects`, `feature`, `open`) against that index (unknown id fails, retired warns, valid passes;
  `--diff` warns when an affected story block did not change without a `Story-unchanged:` trailer).
- **Strict `stories` YAML parsing:** `dossier check stories` now parses each story's fenced `yaml`
  block strictly (allowed keys `schema`, `id`, `actor`, `goal`, `why`, `status`, `accept` (`gwt`,
  `test`), `proof` (`cmd`, `screen`); `schema` is integer `1`, scalar fields are strings, `accept`
  is a list of mappings, `proof` is a mapping). Unknown keys (`stories.key-unknown`) and wrong types
  (`stories.wrong-type`) now fail and name `docs/user-stories.md:LINE:COL`, which can fail a repo
  that passed before.
```

## Done when

- This repo uses dossier 0.10.0 and its gate passes.
- New features that replace local code are used, and workarounds the release makes needless are removed.
- With nothing to adopt, the bump is the updater's pull request, merged by the PR step
  (`B-261204-open-prs-have-an-owner`).
