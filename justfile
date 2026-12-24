set positional-arguments
set quiet

# List the recipes.
[group('help')]
default:
    just --list

# Format, lint, test, document and check the dependencies.
[group('quality')]
q-check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
    cargo deny check
    prek run --all-files

# Scan the whole history for secrets.
[group('quality')]
q-secrets:
    prek run --all-files --hook-stage manual gitleaks-history

# Static scan for risky code; OMMASCAN_RULES names the rules directory.
[group('quality')]
q-scan:
    ommascan scan static . --rules "${OMMASCAN_RULES:?set it to the ommascan rules directory}" --preset public
