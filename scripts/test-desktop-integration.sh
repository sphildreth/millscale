#!/usr/bin/env bash
# Exercise the org.freedesktop.FileManager1 and Millscale activation service
# over a real session bus. The Rust test is ignored by default so a plain
# `cargo test` does not require a bus.
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v dbus-run-session >/dev/null 2>&1; then
  echo 'test-desktop-integration: dbus-run-session is not installed; skipping' >&2
  exit 0
fi

if [ -z "${MILLSCALE_BIN:-}" ]; then
  cargo build --locked -p millscale --bin millscale
  export MILLSCALE_BIN="$PWD/target/debug/millscale"
fi
if [ ! -x "$MILLSCALE_BIN" ]; then
  echo "test-desktop-integration: MILLSCALE_BIN is not executable: $MILLSCALE_BIN" >&2
  exit 2
fi
exec dbus-run-session -- \
  cargo test --locked -p millscale-gui-lib --test filemanager1 -- --ignored
