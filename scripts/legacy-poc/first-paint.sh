#!/usr/bin/env bash
# Historical PoC script. Run only in an isolated desktop session with disposable fixtures.
if [[ "${MILLSCALE_LEGACY_BENCH_OK:-}" != "1" ]]; then
  echo 'Legacy benchmark: review design/history/poc/README-HISTORY.md first.' >&2
  exit 2
fi
# External, implementation-agnostic time-to-paint measurement.
#
# Launches any GUI command, finds its window by pid (or by title substring),
# screenshots it every 25 ms, and reports:
#   first   — ms until the window is no longer a flat colour (something is drawn)
#   settled — ms until 4 consecutive screenshots are identical (content stable)
#
# This exists so MillScale and Nemo can be compared with the same stopwatch.
# It is coarse (±25 ms) and it includes window-manager decoration time, which is
# the price of not depending on either program's own instrumentation.
#
#   scripts/first-paint.sh "nemo 100k" --title d100000 -- nemo --no-desktop /var/tmp/millscale-fixtures/d100000
#   scripts/first-paint.sh "millscale 100k" -- nemo-less -- ./target/release/millscale --left /var/tmp/millscale-fixtures/d100000

set -uo pipefail

label="${1:-app}"; shift
title=""
if [ "${1:-}" = "--title" ]; then title="$2"; shift 2; fi
[ "${1:-}" = "--" ] && shift

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

start=$(date +%s%N)
"$@" >"$tmp/out" 2>&1 &
pid=$!

win=""
for _ in $(seq 1 300); do
  win=$(wmctrl -lp 2>/dev/null | awk -v p="$pid" '$3==p {print $1; exit}')
  if [ -z "$win" ] && [ -n "$title" ]; then
    win=$(wmctrl -l 2>/dev/null | grep -F -- "$title" | awk '{print $1; exit}')
  fi
  [ -n "$win" ] && break
  sleep 0.02
done

if [ -z "$win" ]; then
  echo "$label: no window found after 6s"
  kill "$pid" 2>/dev/null
  exit 1
fi

first=""
settled=""
prev=""
same=0
for i in $(seq 1 200); do
  f="$tmp/f$i.png"
  # Crop off the bottom 60 px: MillScale's telemetry bar updates on a timer, so
  # a whole-window comparison would never settle. The same crop is applied to
  # every tool, so the comparison stays fair.
  if ! import -window "$win" png:- 2>/dev/null | convert - -gravity North -crop 100%x92% +repage "$f" 2>/dev/null; then
    sleep 0.015; continue
  fi
  now=$(date +%s%N)
  sd=$(identify -format '%[fx:standard_deviation]' "$f" 2>/dev/null || echo 0)
  if [ -z "$first" ] && awk "BEGIN{exit !($sd > 0.05)}"; then
    first=$(( (now - start) / 1000000 ))
  fi
  if [ -n "$prev" ] && cmp -s "$prev" "$f"; then
    same=$((same + 1))
  else
    same=0
  fi
  if [ "$same" -ge 4 ] && [ -n "$first" ]; then
    settled=$(( (now - start) / 1000000 ))
    break
  fi
  prev="$f"
  sleep 0.015
done

echo "$label: first paint ${first:-—} ms   settled ${settled:-—} ms   (window $win)"
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null
exit 0
