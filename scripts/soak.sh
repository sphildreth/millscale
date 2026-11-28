#!/usr/bin/env bash
# Scripted read-only endurance run. Usage:
#   scripts/soak.sh 1800 /tmp/ms-endurance/videos:/tmp/ms-endurance/photos
#
# Runs the release binary with a disposable config/cache, cycles the supplied
# directories, scrolls continuously and changes view/density/thumbnail/frame
# settings. Samples application + descendant RSS/CPU every 10 s. Writes the
# telemetry JSON and CSV to the paths below. Never touches source files.
set -euo pipefail

secs=${1:-1800}
dirs=${2:-"$PWD"}
root=${SOAK_ROOT:-/tmp/millscale-soak}
rm -rf "$root"
mkdir -p "$root/config" "$root/cache"

IFS=: read -r -a parts <<<"$dirs"
left=${parts[0]}
right=${parts[1]:-${parts[0]}}
XDG_CONFIG_HOME="$root/config" XDG_CACHE_HOME="$root/cache" \
  target/release/millscale --left "$left" \
  --right "$right" --mode thumbs --w 1600 --h 1000 --no-session \
  --endurance "$secs" --endurance-dirs "$dirs" \
  --dump "$root/telemetry.json" >"$root/app.log" 2>&1 &
pid=$!
echo "millscale pid $pid; sampling to $root/samples.csv"

echo "secs,app_rss_kb,worker_rss_kb,total_rss_kb,app_cpu_ticks,worker_cpu_ticks,cache_bytes,cache_files" >"$root/samples.csv"
start=$(date +%s)
while kill -0 "$pid" 2>/dev/null; do
  now=$(date +%s)
  app_rss=$(awk '/VmRSS:/{print $2}' "/proc/$pid/status" 2>/dev/null || echo 0)
  app_cpu=$(awk '{print $14+$15}' "/proc/$pid/stat" 2>/dev/null || echo 0)
  wrss=0
  wcpu=0
  kids=$(cat /proc/"$pid"/task/*/children 2>/dev/null | tr ' ' '\n' | grep -E '^[0-9]+$' | sort -u || true)
  for k in $kids; do
    r=$(awk '/VmRSS:/{print $2}' "/proc/$k/status" 2>/dev/null || echo 0)
    c=$(awk '{print $14+$15}' "/proc/$k/stat" 2>/dev/null || echo 0)
    wrss=$((wrss + r))
    wcpu=$((wcpu + c))
  done
  cbytes=
  cfiles=
  if [ $(( (now - start) % 30 )) -eq 0 ]; then
    cbytes=$(du -sb "$root/cache" 2>/dev/null | awk '{print $1}' || true)
    cfiles=$(find "$root/cache" -name '*.mst' 2>/dev/null | wc -l)
  fi
  echo "$((now-start)),$app_rss,$wrss,$((app_rss+wrss)),$app_cpu,$wcpu,$cbytes,$cfiles" >>"$root/samples.csv"
  sleep 10
done

wait "$pid" || true
echo "done; telemetry: $root/telemetry.json; samples: $root/samples.csv"
