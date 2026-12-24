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

| Path | Holds |
| --- | --- |
| `crates/core` | the parser, shell word splitting, variable expansion and the rules; no input or output |
| `crates/core/src/policy` | catalogue types, config, skips; no Docker words, so it can move to a shared crate |
| `crates/core/src/rules/catalogue.rs` | the one source of each rule's text, weight and basis |
| `crates/app` | the `docker-checks` command: files, external tools, text and JSON output, exit codes |
| `crates/core/tests/fixtures` | one passing and one failing Dockerfile per rule at least |

The parser keeps what the rules need and no more. Rules read instructions, not text lines, so a continuation or a
heredoc cannot hide a command.
