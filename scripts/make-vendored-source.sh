#!/usr/bin/env bash
# Build the offline source tarball used by the RPM spec and the Debian source
# package. The tarball contains the tracked tree plus vendor/ and
# .cargo/config.toml, so package builds never need the network.
#
# Usage: scripts/make-vendored-source.sh [output.tar.gz]
# Run after committing the tree; the archive is produced from HEAD (or from
# MILLSCALE_SOURCE_TREE, e.g. a tree object written from the index for a
# pre-commit packaging test).
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=${1:-"$root/dist/source/millscale-$version.tar.gz"}
epoch=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct HEAD)}
work="$root/target/vendored-source"
name="millscale-$version"
src="$work/$name"

rm -rf "$work"
mkdir -p "$src" "$(dirname "$out")"
git archive --format=tar "${MILLSCALE_SOURCE_TREE:-HEAD}" | tar -xf - -C "$src"

if ! command -v cargo >/dev/null; then
  echo "make-vendored-source: cargo is required to vendor crates" >&2
  exit 2
fi

(
  cd "$src"
  cargo vendor --locked vendor >"$work/vendor-config.toml"
  mkdir -p .cargo
  mv "$work/vendor-config.toml" .cargo/config.toml
  # cargo vendor does not write a checksum for the path-patched wmv-decoder.
  printf '{"files":{},"package":null}\n' > vendor/wmv-decoder/.cargo-checksum.json
  # debhelper's dh_clean removes every *.orig file, including the
  # Cargo.toml.orig files cargo vendor records in .cargo-checksum.json. Drop
  # both the files and their checksum entries so the vendored tree survives a
  # Debian clean and still verifies offline.
  python3 - <<'PYVENDOR'
import json
from pathlib import Path

for checksum in Path("vendor").glob("*/.cargo-checksum.json"):
    data = json.loads(checksum.read_text())
    files = data.get("files") or {}
    changed = False
    for name in list(files):
        if name.endswith(".orig"):
            files.pop(name)
            (checksum.parent / name).unlink(missing_ok=True)
            changed = True
    if changed:
        checksum.write_text(json.dumps(data, separators=(",", ":")))
PYVENDOR
  # The build must not see a stale local target or cache.
  rm -rf target .cache
)

tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner \
  -czf "$out" -C "$work" "$name"
echo "make-vendored-source: $out"
du -h "$out" | cut -f1
