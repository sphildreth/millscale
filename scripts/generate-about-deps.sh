#!/usr/bin/env bash
# Regenerate the embedded About-dialog dependency metadata.
#
#   scripts/generate-about-deps.sh          # write the generated module
#   scripts/generate-about-deps.sh --check  # fail if it is stale
#
# `cargo metadata` runs as a separate process before the generator binary, so
# the generator never invokes Cargo recursively from a build script. The
# application build script only hashes Cargo.lock and rejects stale metadata; it
# does not run Cargo.
set -euo pipefail
cd "$(dirname "$0")/.."

mode=--write
case "${1:-}" in
  --write | "") mode=--write ;;
  --check) mode=--check ;;
  *)
    echo "usage: $0 [--write|--check]" >&2
    exit 2
    ;;
esac

targets=(x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu)
work=target/about-deps
mkdir -p "$work"

args=()
for target in "${targets[@]}"; do
  out="$work/metadata-$target.json"
  # --filter-platform applies cfg/target-specific dependency resolution; the
  # loaded graph is still rooted at the `millscale` application package.
  cargo metadata --locked --format-version 1 --filter-platform "$target" >"$out"
  args+=(--metadata "$target=$out")
done

cargo build --locked --quiet -p millscale-about-deps
out=crates/millscale-gui/src/about/deps_generated.rs
tmp="$work/deps_generated.rs"
target/debug/millscale-about-deps \
  "${args[@]}" \
  --lock Cargo.lock \
  --out "$tmp" \
  --write
rustfmt --edition 2024 "$tmp"

if [ "$mode" = "--check" ]; then
  if ! cmp -s "$tmp" "$out"; then
    echo "about-deps: $out is stale; run scripts/generate-about-deps.sh" >&2
    exit 1
  fi
  echo "about-deps: metadata is current"
else
  cp "$tmp" "$out"
fi
