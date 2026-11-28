#!/usr/bin/env bash
# Historical PoC script. Run only in an isolated desktop session with disposable fixtures.
if [[ "${MILLSCALE_LEGACY_BENCH_OK:-}" != "1" ]]; then
  echo 'Legacy benchmark: review design/history/poc/README-HISTORY.md first.' >&2
  exit 2
fi
# MillScale PoC — repeatable benchmark suite.
#
# Measures the graphical application, not the syscall microbenchmarks (those are
# `cargo run --release -p millscale-bench`). For each fixture and cache state it
# launches the real GUI, lets it settle, exits, and reads the JSON telemetry the
# application wrote about itself.
#
#   FIXTURES=/var/tmp/millscale-fixtures scripts/bench.sh
#
# "cold" here means file data evicted with POSIX_FADV_DONTNEED (no privileges).
# For a true cold cache including dentries/inodes, run as root:
#   sudo sh -c 'echo 3 > /proc/sys/vm/drop_caches'
# before the cold pass, and note it in the report.

set -uo pipefail

ROOT="${FIXTURES:-/var/tmp/millscale-fixtures}"
OUT="${OUT:-bench-results}"
GUI="${GUI:-./target/release/millscale}"
EVICT="${EVICT:-./target/release/evict}"
ENGINE="${ENGINE:-./target/release/millscale-bench}"

mkdir -p "$OUT"

W=1600
H=900

say() { printf '\n\033[1m%s\033[0m\n' "$*"; }

run_gui() {
  local label="$1"; shift
  printf '  %-34s ' "$label"
  local t0 t1
  t0=$(date +%s%N)
  "$GUI" --w "$W" --h "$H" --dump "$OUT/$label.json" "$@" >/dev/null 2>&1
  t1=$(date +%s%N)
  echo "done ($(( (t1 - t0) / 1000000 )) ms wall)"
}

say "engine microbenchmarks (5000-file dir, no GUI)"
if [ -x "$ENGINE" ]; then
  "$ENGINE" --files 5000 --rounds 3 > "$OUT/engine.txt" 2>&1
  echo "  written to $OUT/engine.txt"
fi

for n in 1000 10000 100000 1000000; do
  dir="$ROOT/d$n"
  [ -d "$dir" ] || { echo "missing fixture $dir (run millscale-fixtures)"; continue; }
  say "$n entries — detailed listing"

  echo "  warm cache"
  run_gui "warm-d$n" --left "$dir" --right "$ROOT/d1000" --rescan-every 400 --exit-after 6

  echo "  cold data cache"
  "$EVICT" "$dir" >/dev/null 2>&1
  run_gui "cold-d$n" --left "$dir" --right "$ROOT/d1000" --rescan-every 400 --exit-after 6

  echo "  scroll (warm)"
  run_gui "scroll-d$n" --left "$dir" --right "$ROOT/d1000" --scroll-bench 6
done

if [ -d "$ROOT/photos" ] && [ -x ./target/release/thumbbench ]; then
  say "content engine — 8000 photographs (cold source cache, fault injection)"
  "$EVICT" "$ROOT/photos" >/dev/null 2>&1
  ./target/release/thumbbench --dir "$ROOT/photos" --cache "$OUT/thumbs" \
      --cache-mb 256 --workers 3 --views 8 --cold --warm --faults \
      > "$OUT/content.txt" 2>&1
  cat "$OUT/content.txt"
fi

if [ -d "$ROOT/photos" ]; then
  say "8000 photographs — thumbnail listing (GUI)"
  echo "  cold thumbnail cache"
  rm -rf "$OUT/gui-thumbs"
  "$EVICT" "$ROOT/photos" >/dev/null 2>&1
  run_gui "photos-thumbs-cold" --left "$ROOT/photos" --right "$ROOT" --mode thumbs \
      --cache-dir "$OUT/gui-thumbs" --exit-after 8

  echo "  warm thumbnail cache"
  run_gui "photos-thumbs-warm" --left "$ROOT/photos" --right "$ROOT" --mode thumbs \
      --cache-dir "$OUT/gui-thumbs" --exit-after 8

  echo "  warm cache"
  run_gui "photos-warm" --left "$ROOT/photos" --right "$ROOT" --mode thumbs --exit-after 8

  echo "  cold data cache"
  "$EVICT" "$ROOT/photos" >/dev/null 2>&1
  run_gui "photos-cold" --left "$ROOT/photos" --right "$ROOT" --mode thumbs --exit-after 8

  echo "  scroll (warm, thumbnails)"
  run_gui "photos-scroll" --left "$ROOT/photos" --right "$ROOT" --mode thumbs \
      --cache-dir "$OUT/gui-thumbs" --scroll-bench 8
fi

say "report"
python3 "$(dirname "$0")/report.py" "$OUT" | tee "$OUT/report.md"
