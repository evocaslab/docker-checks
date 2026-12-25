# Architecture

Reviewed against the code on 2026-12-24.

```mermaid
flowchart LR
    F[Dockerfile] --> P[core: parse]
    P --> R[core: rules]
    F --> B[docker buildx build --check]
    F --> H[hadolint]
    R --> M[app: one finding model]
    C[docker-checks.toml, comments, --skip] --> Y[core: policy]
    Y --> M
    B --> M
    H --> M
    M --> T[text]
    M --> J[check-result/1 JSON lines]
```

`compose` has its own input side and the same finding model after it:

```mermaid
flowchart LR
    Y[Compose files] --> D[docker compose config, nothing interpolated]
    D --> R[core: compose rules on the merged model]
    Y --> L[core: lines, comments, version key]
    R --> M[app: one finding model]
    L --> M
```

| Path | Holds |
| --- | --- |
| `crates/core` | the parser, shell word splitting, variable expansion and the rules; no input or output |
| `crates/core/src/compose` | the Compose rules on the model, profiles, references, ports, redaction, source lines |
| `crates/core/src/policy` | catalogue types, config, skips; no Docker words, so it can move to a shared crate |
| `crates/core/src/rules/catalogue.rs` | the one source of each rule's text, weight and basis |
| `crates/app` | the `docker-checks` command: files, external tools, text and JSON output, exit codes |
| `crates/core/tests/fixtures` | one passing and one failing Dockerfile per rule at least |

The parser keeps what the rules need and no more. Rules read instructions, not text lines, so a continuation or a
heredoc cannot hide a command.

A fix is an edit of a byte range of the source (`crates/core/src/rules/fix.rs`), so what it does not touch stays.
The parser records where each piece of a joined line came from for that. `crates/app/src/fix.rs` applies the edits
of the findings the policy keeps, or prints them as a diff.
