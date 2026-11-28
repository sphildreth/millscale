#!/usr/bin/env bash
# Historical PoC script. Run only in an isolated desktop session with disposable fixtures.
if [[ "${MILLSCALE_LEGACY_BENCH_OK:-}" != "1" ]]; then
  echo 'Legacy benchmark: review design/history/poc/README-HISTORY.md first.' >&2
  exit 2
fi
# Coarse external time-to-window / time-to-first-paint, plus syscall counts.
#
# Why this exists: MillScale reports its own precise latencies, Nemo does not.
# To compare two programs honestly you need one stopwatch that neither controls.
# This is that stopwatch — and it is *coarse*: each screenshot costs ~150-200 ms,
# so treat "first paint" as ±200 ms. Use the millisecond columns in MillScale's
# own JSON for anything precise.
#
#   scripts/compare.sh millscale
#   scripts/compare.sh nemo
#
# Outputs one line per run, and a syscall summary from strace.

set -uo pipefail

FIXTURE="${FIXTURE:-/var/tmp/millscale-fixtures/d100000}"
which="${1:-millscale}"
runs="${RUNS:-2}"

case "$which" in
  millscale) cmd=(./target/release/millscale --left "$FIXTURE" --w 1600 --h 900 --exit-after 12); title="MillScale";;
  nemo)      cmd=(nemo -n "$FIXTURE"); title="$(basename "$FIXTURE")";;
  *) echo "usage: $0 millscale|nemo"; exit 2;;
esac

if pgrep -x nemo >/dev/null || pgrep -x millscale >/dev/null; then
  echo 'Refusing comparison: an existing Nemo or Millscale process is running.' >&2
  exit 2
fi

one() {
  local tmp; tmp=$(mktemp -d)
  local t0 tmap tpaint win
  t0=$(date +%s%N)
  "${cmd[@]}" >/dev/null 2>&1 &
  local pid=$!

  win=""
  for _ in $(seq 1 400); do
    win=$(wmctrl -lp 2>/dev/null | awk -v p="$pid" '$3==p {print $1; exit}')
    [ -z "$win" ] && win=$(wmctrl -l 2>/dev/null | grep -F -- "$title" | awk '{print $1; exit}')
    [ -n "$win" ] && break
    sleep 0.005
  done
  tmap=$(( ($(date +%s%N) - t0) / 1000000 ))

  if [ -n "$win" ]; then
    wmctrl -i -a "$win" >/dev/null 2>&1
    tpaint=""
    for i in $(seq 1 60); do
      if import -window "$win" "$tmp/f.png" 2>/dev/null; then
        local sd
        sd=$(identify -format '%[fx:standard_deviation]' "$tmp/f.png" 2>/dev/null || echo 0)
        if awk "BEGIN{exit !($sd > 0.05)}"; then
          tpaint=$(( ($(date +%s%N) - t0) / 1000000 ))
          break
        fi
      fi
      sleep 0.01
    done
  fi

  kill "$pid" 2>/dev/null

  rm -rf "$tmp"
  printf '  window %-6s ms   first paint %-6s ms   (%s)\n' "${tmap:-—}" "${tpaint:-—}" "$which"
}

echo "fixture: $FIXTURE"
for _ in $(seq 1 "$runs"); do one; sleep 0.5; done

echo
echo "syscall profile (5 s, same fixture) — the statx storm shows up here:"
timeout 5 strace -f -c -e trace=statx,newfstatat,getdents64,openat,ioctl \
  "${cmd[@]}" 2>&1 >/dev/null | tail -14

