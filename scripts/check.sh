#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
command -v cargo >/dev/null || { echo 'Install Rust/Cargo first.' >&2; exit 127; }
rustc -Vv
cargo -V
cargo test --locked --workspace --release
cargo build --locked --workspace --release --bins
