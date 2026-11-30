#!/usr/bin/env bash
# Local and CI gate. No network-mounted media, FFmpeg runtime or host paths.
set -euo pipefail
cd "$(dirname "$0")/.."

command -v cargo >/dev/null || { echo 'Install Rust/Cargo first.' >&2; exit 127; }

echo '== toolchain =='
rustc -Vv
cargo -V

echo '== about dependency metadata =='
scripts/generate-about-deps.sh --check

echo '== format =='
cargo fmt --all -- --check

echo '== clippy (warnings denied) =='
cargo clippy --locked --workspace --all-targets --release -- -D warnings

echo '== locked tests =='
cargo test --locked --workspace --release

echo '== locked release build =='
cargo build --locked --workspace --release --bins

echo 'check.sh: all gates passed'
