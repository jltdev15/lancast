#!/usr/bin/env bash
set -euo pipefail
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo clippy -p lancast --features viewer-only --all-targets --locked -- -D warnings
cargo test -p lancast --features viewer-only --locked
