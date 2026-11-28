# Running the MillScale benchmarks

Three layers, deliberately separate:

| Layer | What it measures | Command |
|---|---|---|
| Engine | syscall and CPU cost, nanoseconds, no GUI | `cargo run --release -p millscale-bench` |
| Application | what a user feels: scan→paint, frame times, RSS, CPU | `scripts/bench.sh` |
| External | MillScale vs Nemo with one stopwatch neither controls | `scripts/compare.sh` |

---

## 1. Fixtures

```bash
cargo build --release
./target/release/fixtures --root /var/tmp/millscale-fixtures \
    --dirs 1000,10000,100000,1000000 --photos 8000 \
    --source /usr/share/backgrounds/images
```

Creates:

- `d1000/`, `d10000/`, `d100000/`, `d1000000/` — flat directories of empty files
  with 64 subdirectories each. 1M entries takes ~25 s and ~1 GB of btrfs metadata.
- `photos/` — 8,000 JPEGs at camera-class resolutions (1800×1200 … 3200×2400),
  built by copying 24 *masters*: 3 real photographs from
  `/usr/share/backgrounds/images` plus 21 synthetically generated ones with
  multi-octave noise and tonal gradients. Copies, not re-encodes: encoding 8,000
  distinct 10-megapixel JPEGs costs about an hour of CPU, and decode cost depends
  on pixel count, which is preserved. Point `--source ~/Pictures` at your own photos
  if you want real content (note: on btrfs the copies are reflinks, so this costs
  ~60 MB of actual disk).

Everything is idempotent; re-running fills in what is missing.

## 2. Application suite

```bash
scripts/bench.sh
```

For each fixture it runs the real GUI and reads back the JSON telemetry the
application wrote about itself:

```bash
./target/release/millscale --left <dir> --w 1600 --h 900 \
    --rescan-every 400 --exit-after 6 --dump out.json
```

`--rescan-every 400` re-scans the pane every 400 ms so that enumeration produces a
distribution (p50/p95) instead of a single sample. It raises CPU proportionally —
that is why the application's "CPU" column is high for those rows.

Results land in `bench-results/report.md`.

### Metric definitions

| Column | Meaning |
|---|---|
| `enum p50/p95` | `getdents64` + record parse + fold + name sort, timed **inside** the scan worker |
| `meta µs/ent` | `statx` cost per entry, for entries actually on screen — not the whole directory |
| `header p50` | thumbnail dimension probe (header-only read), milliseconds |
| `content paint` | scan start → the frame that actually contains the listing. Not process start-up. |
| `frame p50/p95/p99` | application time per painted frame (compose + upload), not frame interval |
| `RSS peak` | from `/proc/self/statm`, sampled every 250 ms |
| `CPU` | **run average** of process user+system time over wall time; can exceed 100 % (multiple threads) |

### Cold vs warm

`scripts/bench.sh` uses `evict` (POSIX_FADV_DONTNEED on every file) to drop file
**data** from the page cache without privileges.

It does **not** evict dentries or inodes, and it does not evict directory content.
That is why enumeration barely moves between warm and cold here, while the
thumbnail header probe moves 7×. Do not over-read the cold column.

For a true cold cache you need root:

```bash
sudo sh -c 'echo 3 > /proc/sys/vm/drop_caches'
```

Run it between the warm and cold passes and note it in your results. `scripts/bench.sh`
deliberately does not do this, because shelling out to `sudo` from a benchmark
script is how benchmarks lie.

## 3. Engine microbenchmarks

```bash
cargo run --release -p millscale-bench -- --files 20000 --rounds 5
```

Reports nanoseconds per operation with a TSC calibrated against
`CLOCK_MONOTONIC_RAW`, including the `statx` single-thread vs 16-thread comparison
and the `FICLONE`/`copy_file_range` ladder. Destructive cases (unlink, reflink) run
in a scratch subdirectory that is recreated per round.

Pin the CPU and stop the governor from moving for stable numbers:

```bash
cpupower frequency-set -g performance     # needs root
taskset -c 2,3 ./target/release/millscale-bench
```

Numbers on a loaded desktop are noisy — this machine had a VM and a database
running and varied by 20–30 % between runs.

## 3a. Content engine

```bash
cargo run --release --bin thumbbench -- \
    --dir /var/tmp/millscale-fixtures/photos --cache /var/tmp/thumbs \
    --cold --warm --faults
```

Simulates a viewport of 36 cells, fills it, and repeats over 8 viewports, reporting
time-to-first-thumbnail, viewport completion, throughput, decode-path mix, cache
hit rate, peak/sustained RSS, CPU, and bytes read from storage (`/proc/self/io`,
which counts real device reads rather than page-cache hits).

`--faults` then deliberately breaks things: overwrites every cache file with
garbage, deletes the cache directory, replaces an image with different content,
feeds in 25 malformed files and a PNG claiming 65535×65535, fixes a file that
previously failed, and scrolls through 40 viewports as fast as possible to check
that obsolete work is abandoned rather than queued.

`--cold` means an empty *thumbnail* cache. For a genuinely cold source cache, evict
the images first:

```bash
./target/release/evict /var/tmp/millscale-fixtures/photos
```

## 4. Comparing against Nemo

```bash
scripts/compare.sh millscale
scripts/compare.sh nemo
```

Two measurements, because Nemo has no internal instrumentation:

1. **External stopwatch** — finds the window, screenshots it every ~15 ms, reports
   time to mapped window and time to the first non-uniform frame. Coarse
   (±200 ms, dominated by `import`), but it trusts neither program.
2. **Syscall profile** — `strace -f -c` over 5 s on the same fixture. This is the
   apples-to-apples one, because it measures workload, not features:

```bash
strace -f -c -e trace=statx,newfstatat,getdents64,openat,ioctl \
    ./target/release/millscale --left /var/tmp/millscale-fixtures/d100000 \
    --right /var/tmp/millscale-fixtures/d1000 --w 1600 --h 900 --exit-after 4
```

### Fair-comparison checklist

- Kill any running `nemo` process first (it is single-instance, and a warm instance
  will understate its start-up). `nemo-desktop` is a different binary and can be
  left alone.
- Use the same directory, the same window size, and the same session.
- Compare `strace` counts before comparing wall times: syscall counts are stable,
  wall times are not.
- Nemo does more than MillScale on purpose (icons, GVfs, extensions, sidebar). The
  syscall comparison measures the *cost of that work on this workload*, not whether
  those features are worth having.
- Run each measurement three times and report medians. This machine's noise band
  on start-up measurements is ±15 %.

## 5. Known measurement limitations

- No MIT-SHM: uploads go through `PutImage`, so frame times include a socket
  transfer that a shipping version would avoid.
- Frame timings are application time, not end-to-end latency to the display; there
  is no compositor-side timestamp.
- RSS peak is sampled at 250 ms, so a very short allocation spike can be missed.
- CPU is process-wide and includes background decode workers, which is the point,
  but it means the number is not "UI thread CPU".
- The 1M-entry fixture lives in the page cache differently from a real cold boot;
  see the cold-cache note above.
