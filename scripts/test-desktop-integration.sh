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

cargo build --locked -p millscale --bin millscale
export MILLSCALE_BIN="$PWD/target/debug/millscale"
exec dbus-run-session -- \
  cargo test --locked -p millscale-gui-lib --test filemanager1 -- --ignored
