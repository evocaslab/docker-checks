# Development flow

The path of a change from commit to release. The tiers are declared in [dev-flow.toml](../dev-flow.toml), drawn as a
model in [architecture/dev-flow/](architecture/dev-flow/atlas.yaml), and checked by the `dev-flow` hook.

| Tier | When | What runs |
| --- | --- | --- |
| T0 | commit | the hooks of `.pre-commit-config.yaml` |
| T1 | push | `just q-check`, run before asking for review |
| T2 | before a merge | the workflow `ci` on the pull request; its job `gate` must pass |
| T3 | pull request and `main` | the workflow `dev-flow`: the flow rules only |
| T4 | periodic | none |

A release is a `vX.Y.Z` tag on `main`. A pushed tag starts the workflow `release`, which builds it. A red T3 blocks a
release, not a merge.
