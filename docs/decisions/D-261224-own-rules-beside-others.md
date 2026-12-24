---
id: D-261224-own-rules-beside-others
status: accepted
date: 2026-12-24
reopen_when: hadolint or BuildKit accept custom rules that express these, or a maintained parser crate reads heredocs
---

# Own rules run beside BuildKit and hadolint, on an own parser

## Context

The rules began as a script copied between repositories. Its findings were read apart from those of
`docker build --check` and hadolint.

## Drivers

- One report, one exit code.
- No GPL or AGPL code or rule text in a permissively licensed tool.
- Commands inside continuations and heredocs must be seen.

## Considered options

| Option | Fits the drivers | Cost | Hard to undo | Evidence |
| --- | --- | --- | --- | --- |
| **Own rules, run the others as programs** (chosen) | all three | a parser of a few hundred lines | no | `crates/core` |
| Contribute rules upstream | one report only with their format | their schedule and language | no | no custom rule support |
| `parse-dockerfile` 0.1.9 | misses heredoc forms | low | no | fails on `RUN python3 <<EOF` |

## Decision

Write the rules and a small parser here; run the other checkers as separate programs and translate their JSON.

## Consequences

The parser must be kept up with new Dockerfile syntax.
