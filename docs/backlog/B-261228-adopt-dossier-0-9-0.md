---
id: B-261228-adopt-dossier-0-9-0
status: todo
requested: 2026-12-28
area: tooling
priority: 0
size: s
source: adopt-dossier
---

# adopt dossier 0.9.0

evocaslab/dossier released 0.9.0; this repo uses 0.8.2.

## Uses

- `.pre-commit-config.yaml`: `https://github.com/evocaslab/dossier` v0.8.2

## Dependants of this release

evocaslab/anchor, evocaslab/atlas, evocaslab/auth, evocaslab/brandforge, evocaslab/docker-checks,
evocaslab/extension-kit, evocaslab/extension-store, evocaslab/keel, evocaslab/needs,
evocaslab/ommascore, evocaslab/pre-commit-just, evocaslab/public-ready, evocaslab/routes,
evocaslab/rs_lib_i_app_root_folder, evocaslab/rust_crate_to_workspace, evocaslab/shelfkeeper,
evocaslab/svgward, evocaslab/tgferry, evocaslab/tierline, evocaslab/ui, evocaslab/uv_upgrade (and 2
not named here)

## Public API

API change since v0.8.2: 122 removed or changed, 202 added.

Removed or changed:

```text
src/dossier/agents.py: def agent_files(root: Path) -> list[Path]
src/dossier/agents.py: def check(root: Path) -> Result
src/dossier/boundaries.py: def check(root: Path) -> Result
src/dossier/boundaries.py: def command(root: Path) -> tuple[str, ...] | None
src/dossier/checks.py: def dossier(root: Path) -> Result
src/dossier/checks.py: def links(root: Path) -> Result
src/dossier/checks.py: def run(name: str, root: Path) -> Result
src/dossier/cli.py: class CheckFormat(StrEnum)
src/dossier/cli.py: def agent_help( *, commands: Annotated[ bool, typer.Option("--commands", help...
src/dossier/cli.py: def check( # noqa: PLR0913 (one keyword per CLI option) name: Annotated[ str ...
src/dossier/cli.py: def main( *, version: Annotated[ bool, typer.Option( "--version", callback=_v...
src/dossier/cli.py: def masthead_cmd( *, root: Annotated[Path, typer.Option(exists=True, file_oka...
src/dossier/cli.py: def new( # noqa: PLR0913 (one keyword per CLI option) part: Annotated[ str, t...
src/dossier/cli.py: def quality_cmd( *, root: Annotated[Path, typer.Option(exists=True, file_okay...
src/dossier/cli.py: def quickstart_cmd( *, root: Annotated[Path, typer.Option(exists=True, file_o...
(107 more)
```

Added or new form:

```text
crates/dossier/src/checks/features.rs: pub name: String
crates/dossier/src/checks/features.rs: pub problems: Vec<String>
crates/dossier/src/checks/features.rs: pub public: bool
crates/dossier/src/checks/features.rs: pub status: String
crates/dossier/src/checks/features.rs: pub struct Feature
crates/dossier/src/checks/features.rs: pub summary: String
crates/dossier/src/checks/mod.rs: pub const CHECKS: [(&str, Option<Check>); 17] = [
crates/dossier/src/checks/mod.rs: pub fn run(name: &str, check: Option<Check>, root: &Path) -> Ch...
crates/dossier/src/checks/mod.rs: pub type Check = fn(&Path) -> Result<CheckResult>
crates/dossier/src/checks/registry.rs: pub fn packages(root: &Path) -> Vec<Package>
crates/dossier/src/checks/registry.rs: pub fn targets(content: &str) -> Vec<(usize, String)>
crates/dossier/src/checks/registry.rs: pub manifest: PathBuf
crates/dossier/src/checks/registry.rs: pub readme: PathBuf
crates/dossier/src/checks/registry.rs: pub repo: String
crates/dossier/src/checks/registry.rs: pub struct Package
(187 more)
```

## Changelog highlights

```text
**0.9.0**
- **Rust binary:** the `dossier` CLI is now the compiled Rust binary (`crates/dossier/`), with the
  same output, exit codes and `--json` / `--format check-result` schemas.
- **No Python dependencies or import API:** PyPI ships binary wheels (`maturin`, `bindings = "bin"`)
  and an sdist with no runtime Python dependencies; `import dossier` is removed.
- **Pre-commit hook:** unchanged in use (same `id`, `entry` and `--skip boundaries`), but its
  install now compiles the binary with `maturin` (Rust is fetched when the machine has none), so the
  first run is slower.
- **GitHub Action:** `action.yml` installs the published wheel matching the action checkout's
  `pyproject.toml` via `uv tool run` (an unreleased ref on `main` runs the last released version).
- **Standalone script:** `standalone/dossier.py` pins `evocaslab-dossier==0.9.0` and delegates to
  the installed binary.
```

## Done when

- This repo uses dossier 0.9.0 and its gate passes.
- New features that replace local code are used, and workarounds the release makes needless are removed.
- With nothing to adopt, the bump is the updater's pull request, merged by the PR step
  (`B-261204-open-prs-have-an-owner`).
