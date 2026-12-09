#!/usr/bin/env bash
# Fast performance regression guard for CI. This is deliberately coarse: it
# catches order-of-magnitude regressions in enumeration, recursive walk and copy
# throughput without turning a shared runner into a benchmark oracle.
set -euo pipefail
cd "$(dirname "$0")/.."

bench=${MILLSCALE_BENCH:-target/release/millscale-bench}
if [ ! -x "$bench" ]; then
  cargo build --locked --release -p millscale-bench
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/millscale-perf-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
"$bench" --dir "$tmp/bench" --files 10000 --rounds 1 >"$tmp/out.txt" 2>&1
cat "$tmp/out.txt"

if grep -qiE 'panic|error:' "$tmp/out.txt"; then
  echo "check-performance: benchmark reported an error" >&2
  exit 1
fi

parse=$(awk '/getdents64 \+ parse/ {print $(NF-2); exit}' "$tmp/out.txt")
walk=$(awk '/walk_tree \(per node\)/ {print $(NF-2); exit}' "$tmp/out.txt")
copy=$(awk '/copy_file_range: .*GiB\/s/ {print $(NF-1); exit}' "$tmp/out.txt")

[ -n "$parse" ] && [ -n "$walk" ] && [ -n "$copy" ] || {
  echo "check-performance: expected benchmark rows are missing" >&2
  exit 1
}

# Generous, order-of-magnitude thresholds. The measured 2026-12-09 values were
# 218 ns/entry parse, 263 ns/node walk and 1.3-1.6 GiB/s copy.
awk -v v="$parse" 'BEGIN { exit !(v + 0 <= 3000) }' || {
  echo "check-performance: getdents parse ${parse} ns/entry > 3000 ns" >&2
  exit 1
}
awk -v v="$walk" 'BEGIN { exit !(v + 0 <= 3000) }' || {
  echo "check-performance: walk_tree ${walk} ns/node > 3000 ns" >&2
  exit 1
}
awk -v v="$copy" 'BEGIN { exit !(v + 0 >= 0.10) }' || {
  echo "check-performance: copy ${copy} GiB/s < 0.10 GiB/s" >&2
  exit 1
}

echo "check-performance: PASS (parse ${parse} ns/entry, walk ${walk} ns/node, copy ${copy} GiB/s)"
