#!/usr/bin/env bash
# Usage: scripts/check-boundaries.sh
# The library crate (crates/core) never depends on the command crate. Exit 1 on a violation.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if grep -Eq '^[[:space:]]*docker-checks([[:space:]]*=|\.workspace)' "${root}/crates/core/Cargo.toml"; then
  echo "boundary violated: crates/core depends on the docker-checks command" >&2
  exit 1
fi
echo "ok: crates/core does not depend on the command"
