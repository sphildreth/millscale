# Performance contract

Latest dated evidence: [`development/PERF-2026-12-09.md`](development/PERF-2026-12-09.md).
The fast regression guard is `scripts/check-performance.sh`, run by CI after the
main gate.

## Reported PoC baseline (not independently reproduced)

The development machine was reported as Ryzen 9 3900X, NVMe, Btrfs zstd:1,
X11/Cinnamon. Historical raw/summary evidence is archived under history/poc.
The latest media phase used 97 files (96 MP4/H.264 and one unsupported AVI),
not the full real mixed-format library. The 3,000-entry stress test used duplicate
entries (hardlinks), not 3,000 distinct long videos. Older reports differ in
workload/window size/cache conditions; retain those differences instead of blending
runs.

| Metric | Reported result |
|---|---|
| Scan to painted listing, 100k / 1M | 40.4 / 298 ms (one earlier run) |
| Header probe, warm / cold | 0.095 / 0.684 ms (earlier reported workload) |
| MP4 extraction p50 / p95 / p99 | 65.0 / 123.6 / 192.8 ms |
| MP4 container open p50 / p95 | 8.6 / 31.5 ms |
| MP4 success | 96/96; 96/97 all tested candidates |
| Longest single-video RSS, 319 minutes | 46.7 MB, previously 280 MB |
| Two-pane cold-cache viewport / peak RSS | 1.71 s / 139 MB; second run reported 187 MB |
| Earlier warm viewport | 18 ms for 72 tiles |
| Earlier settled CPU | Reported 0% |
| Earlier synthetic scroll p99 | 0.83 ms application frame processing |

The historical Phase 5 doc labels 187 MB as warm RSS; the agent's accompanying report
calls it a second cold run at a different window size. Treat cache condition as
unverified until remeasured. Some results use MB and others MiB; retain original
labels, normalize units in future reports. Aggregate per-entry time is throughput,
not individual latency. Application frame processing is not display presentation.

## Proposed foundation targets (validate on reference workstation)

| Workload | Target |
|---|---|
| Warm local metadata/header probe | p95 <1 ms, record metadata vs content separately |
| 100k warm listing first useful paint | <100 ms |
| Input/scroll | p99 frame processing <16.7 ms, measure input-to-display separately |
| Conventional MP4/H.264 on supported corpus | 100% valid candidate success; extraction p50 <100 ms |
| Native video first visible / 72-tile cold viewport | <250 ms / <2 s on equivalent MP4 reference workload |
| Warm viewport | <50 ms for equivalent viewport |
| 1080p / 4K single decode peak RSS | <50 / <100 MiB, report codec/profile and helper memory |
| Integrated representative two-pane video browse | <200 MiB process RSS, report helpers/display allocations separately |
| Settled CPU and work | near zero, empty stale work queue, no continuous decoding |
| Endurance | 30 min; memory plateaus after cache warmup, no crashes, no unbounded queues |
| Cache | recovery after corruption/deletion/write failure, bounded disk, no source writes |
| Unsupported/invalid media | explicit reason, bounded failure, no crash or unbounded processing |

These are proposed targets, not warranties. Correctness, safety and hard resource
limits are mandatory gates. A performance miss must be recorded with maintainer
approval before changing the target; no threshold weakening to conceal regressions.

## Benchmark protocol

- Pin commit, lockfile, rustc, build flags, CPU/kernel/storage/mount/compositor,
  dimensions, pane count, thumbnail size, worker settings and limits. Include sample
  count, run count, median/p95/p99/max, errors, successes and denominator.
- Separate warm source page cache from persistent thumbnail cache and in-memory
  cache. `fadvise` eviction is advisory; verify physical I/O separately from logical
  bytes read. Do not globally drop caches on an active workstation.
- Compare same files/codec/target frame and frame selection policy, output dimensions,
  color and quality; compare decoded YUV separately from RGB/resize. FFmpeg may be
  installed for oracle generation only. Record reference version and exact commands.
- Use synthetic 1k/10k/100k/1M entries; 8k photo fixtures; mixed-format 3k videos.
  Label duplicate/symlink stress separately from unique-media benchmarks. Include
  real 24MP+ photos, long videos, 4K, bad indexes, malformed files and mount stalls.
- Capture process/worker RSS or PSS, native buffers, display-server and GPU resources,
  wall/CPU, bytes, queue depths, hit/miss/evictions, first thumbnail, settled viewport,
  frame processing and actual presentation/input delay. Measure after idle/soak.
- Nemo comparison must do equivalent work and avoid affecting an existing session;
  old scripts are guarded and not release-quality. Never claim broad speedup from
  syscall counts alone. Keep machine-dependent timing gates out of generic shared CI.
- Store local raw logs in ignored `benchmark-runs/`; commit only reviewed aggregate
  results and synthetic/redistributable fixtures, never paths or generated thumbnails.

## Session 02 measurements (isolated decoder workers)

### Protocol

- Commit and host as recorded in `development/SESSION-02.md`; release build with
  `lto=fat`, `codegen-units=1`, `panic=unwind`.
- Source page cache and thumbnail cache are reported separately. Every run uses a
  disposable `XDG_CONFIG_HOME`/`XDG_CACHE_HOME`.
- Decoding runs in `decoder-worker` children. "App RSS" is `/proc/<app>/status`;
  "aggregate" adds the RSS of every direct child worker (and therefore includes the
  app). Peak values are maxima over 10 s samples for the 30-minute soak; short
  benchmarks report the final/peak telemetry fields.
- Format extraction uses `media-thumb` in-process to isolate codec cost, plus the
  worker/IPC overhead in the integrated workload. FFmpeg is used only to generate the
  synthetic fixtures, never at run time.

### Format coverage (synthetic 320×180, 160×90 thumbnail, position 15%)

`media-thumb` in-process, 15 runs each; p50. The integrated worker adds IPC and one
pixel copy (~0.1–0.5 ms at these sizes).

| Container / codec | p50 |
|---|---|
| MP4/H.264 | 2.15 ms |
| MKV/H.264 | 5.93 ms |
| AVI/H.264 | 5.60 ms |
| AVI/MPEG-4 | 4.90 ms |
| AVI/MJPEG | 1.93 ms |
| MP4/HEVC | 7.92 ms |
| ASF/WMV2 | 4.37 ms |
| MP4/H.264 1080p | 43.85 ms |
| MP4/HEVC 1080p | 131.92 ms |
| MP4/H.264 4K | 168.22 ms |

1080p H.264 is inside the 100 ms target; HEVC 1080p and 4K H.264 miss it and are
reported as misses.

### Short benchmarks

| Workload | Result |
|---|---|
| 54-tile gallery cold | first 33.2 ms, viewport **211.2 ms**, aggregate **77.2 MiB** |
| 54-tile gallery warm | first 23.7 ms, viewport **36.6 ms**, 54/54 hits |
| 100k detailed first useful paint | **52.7 ms** (enumeration 30.3 ms) |
| Idle 20 s warm | 8 paints, final CPU **0.00%**, 0.40% average incl. startup |
| Peak worker count | 3; 0 crashes/timeouts/restarts in the soak |
| 100k scroll after corner AA | p50 3.29 / p95 4.72 / p99 7.29 ms app frame time |

### 30-minute soak

1800 s, 1600×1000, two panes, continuous scroll and 4 s scripted navigation/view/
density/thumbnail/settings changes over 24 synthetic videos and 2,000 generated
photos.

| Metric | Result |
|---|---|
| Peak app / worker / aggregate RSS | 116.1 / 182.2 / **283.2 MiB** |
| Aggregate RSS after 300 s | 282.9–283.2 MiB (plateau) |
| CPU 1800 s app/workers | 3.58% / 1.72% of one core |
| CPU last 900 s app/workers | 3.18% / 0.02% (continuous scroll) |
| Frame app p50/p95/p99/max | 2.32 / 10.34 / 21.41 / 51.07 ms |
| Worker crashes/timeouts | 0 / 0 |
| Cache hits / submissions | 12,741 / 15,150 (84.1%) |
| Failures / corrupt / stale cache | 0 / 0 / 0 |
| Cache at exit | 2,409 entries, 202.3 MiB / 256 MiB |

The <200 MiB integrated two-pane target is **missed** for this 4K/HEVC/12 MP mixed
workload. Per-worker `RLIMIT_AS` bounds the worst case; a machine-wide hard cap is
retained as MS-108. The frame-interval p95 includes deliberate idle gaps and is not a
display-latency claim. The 30-minute run preceded the final cache-identity v8 and UI
polish edits; the final tree passed the cold/warm/100k/idle runs and full tests.

### Interpretation limits

The corpus is synthetic. The 3000-entry directory contains hardlinks and is a
scheduling test, not 3000 unique video decodes. No Nemo comparison was run in this
session, so no cross-application speed claim is made. 4K and HEVC decode costs
depend heavily on profile and bitrate; only the generated fixtures were measured.

## Session 04 measurements (large thumbnails, 4K, bookmarks, placement)

Environment: reference Fedora/X11 host, 3840×2160 primary display at
`Xft.dpi: 120` (scale 1.25), release build, synthetic 48×(2000×1500) JPEG fixtures,
two visible panes, thumbnail cache `/tmp/ms-4k-cache`, content workers 3. The
window was 3840×2160 with the active tab at a 500×375 logical box and the default
preset XXL. No personal media or paths are part of the evidence.

### 4K gallery, cold and warm

| Metric | Cold cache | Warm cache |
|---|---|---|
| Submitted / decoded / cache hits | 59 / 59 / 0 | 59 / 0 / 59 |
| First thumbnail | 137.5 ms | 130.9 ms |
| Viewport complete | 455.8 ms | 292.3 ms |
| Decode p50 / p95 / max | 7.39 / 16.50 / 20.45 ms | 0 / 0 / 0 ms |
| App RSS / aggregate RSS (app + workers) | 154.6 / 339.1 MiB | 149.4 / 149.4 MiB |
| Cache at exit | 59 entries / 40.7 MiB | 59 entries / 40.7 MiB |
| CPU average over run | 5.58% | 4.30% |
| Frame application p50 / p95 | 80.65 / 95.93 ms | 80.54 / 89.66 ms |

The 4K full-window software paint is the dominant cost (≈80 ms p50) and is reported
as a **miss** for interactive frame latency; it is not compared with the 1600×1000
baseline as if it were the same workload. Thumbnail decode and viewport completion
remain bounded and the scheduler reached `pending_work = 0` in both runs.

### 100k directory after session 04

| Metric | Result |
|---|---|
| Enumeration | 48.47 ms |
| First listing paint | 158.21 ms |
| Metadata batches | 26; p50 7.15 ms, p95 8.40 ms |
| App RSS | 124.7 MiB |
| Pending work at exit | 0 |

### Idle and endurance

| Workload | Result |
|---|---|
| 10 s idle, 1600×1000, two panes | final CPU 0.00%, average 0.99% incl. startup; app RSS 106.0 MiB |
| 20 s scripted navigation/scroll/mode/thumbnail soak | 48 decodes, 0 failures, 0 worker crashes/timeouts; app peak 130.8 MiB, aggregate peak 148.6 MiB; pending 0 at exit |

### Interpretation limits

The 4K run uses the current software renderer, which does not scale the whole UI for
HiDPI; only thumbnail decode requests use the display scale. The measured frame
latency reflects painting a 3840×2160 damaged window, not compositor presentation
or input latency. No Nemo comparison was run. The aggregate memory target remains
open as MS-108. External clipboard interoperability was verified manually with
`xclip`; it is not part of the timing tables.

## Session 05 measurements (M0/M1/M2 closure)

Environment: release build, 1600×1000 unless noted, X11, synthetic fixtures under
`/var/tmp/millscale-fixtures`. No personal media. Source page cache and thumbnail
cache state are stated per run.

### One-million-entry directory

`d1000000` (1,000,064 entries), sort=size, no thumbnail cache, 20 s:

| Metric | Result |
|---|---|
| Enumeration | 243.64 ms |
| First listing paint | 742.71 ms |
| Metadata batches | 197; p50 6.48 / p95 8.23 ms |
| Metadata per entry | p50 1.59 µs |
| App RSS | 236.7 MB |
| CPU over run | 83.06% |
| Pending at exit | 0 |

### 8,000-photo gallery

Cold thumbnail cache, 150×112 logical box, two panes, 20 s:

| Metric | Result |
|---|---|
| First paint / first thumbnail | 14.47 / 26.04 ms |
| Viewport complete | 87.24 ms |
| Submitted/decoded/cache hits | 15 / 15 / 0 |
| App / aggregate RSS | 60.4 / 79.0 MiB |
| CPU average | 0.65% |
| Pending at exit | 0 |

### Slow FUSE/SFTP mount

rclone SFTP server → 300 ms/direction TCP delay → FUSE mount; slow tree on the
left, local fixture on the right, 12 s:

| Metric | Result |
|---|---|
| First UI paint | 12.87 ms |
| First listing paint (slow pane) | 2420.18 ms |
| Paints/frames | 3 / 3 |
| CPU average | 1.33% |
| Pending at exit | 0 |

### MP4/codec corpus

96 generated MP4/H.264 files: inventory 96/96, thumbnail decode 96/96.
18-file MP4/HEVC/MKV/AVI/WMV2/WMV1 matrix: inventory 18/18; decode 15/18
(two malformed ASF seeds and WMV1 refused by design). Existing PSNR/padding
correctness tests pass.

### Fuzzing

4 × 120 s libFuzzer: asf 21 exec/s / 150 new units, mp4 69/123, content 2/88,
cache 7558/0; 0 crashes; peak RSS 459/513/543/151 MB. Bounded campaign, not a
proof of correctness.

### Nemo comparison

Nemo 6.8.3 window appeared 345–348 ms on the 1M directory (3 runs); RSS after 8 s
231,772 KB. Nemo's listing-completion time was not instrumented. This is a
launch/memory observation, not a speed ranking.

### Interpretation

The 4K software-renderer frame latency and the >200 MiB integrated memory target
remain measured misses from Session 04; the new aggregate worker `RLIMIT_AS`
ceiling is a hard worker-address-space bound, not a claim that the whole process
target is met. Real-world codec success rates are not claimed.

### 30-minute final soak (Session 05)

1800 s, 1200×800, two panes, 8k photos + 1k/10k/100k directory fixtures,
continuous scroll and 4 s scripted navigation/mode/thumbnail/settings changes.
No concurrent benchmark or build ran.

| Metric | Result |
|---|---|
| App RSS current / peak | 119.9 / **132.4 MiB** |
| Aggregate app + workers current / peak | 140.5 / **153.0 MiB** |
| CPU over run | **3.15%** |
| Paints / frames | 40,576 / 40,576 |
| Frame app p50 / p95 / p99 / max | 1.03 / 1.98 / 3.56 / 4.69 ms |
| Content submitted / decoded / hits | 4,967 / 1,100 / 3,867 |
| Failures / queue refusals | 0 / 0 |
| Worker crashes / restarts / timeouts | 0 / 0 / 0 |
| Cache at exit | 717 entries / 80.4 MiB |
| Pending at exit | 0 |

This meets the <200 MiB aggregate target for the photo/navigation workload. It
does not overturn the recorded Session 02 4K/HEVC/12 MP miss.

## RV-14 re-measurement (2026-12-03)

Environment and scope: Linux 7.3.6-300.fc45.x86_64, 24 logical CPUs, rustc
1.100.1, `cargo 1.100.1`. The session had `DISPLAY=:0` but no way to capture a
physical 4K X11/Wayland window; these are **headless microbenchmarks** in a
disposable `/tmp` tree, not display frame-time or 4K measurements. No personal
files, real cache or real Trash directory was used. All timings are **post-
remediation only**: a clean baseline tree was not built in this environment, so
no before/after delta is claimed.

Fixture generation (synthetic JPEG masters and a 1,000-entry tree):

```console
$ rm -rf /tmp/ms-rv14
$ target/release/fixtures --root /tmp/ms-rv14 --dirs 1000 --photos 120 --skip-1m
fixtures under /tmp/ms-rv14
  d1000  1000 entries  (+1000 in 0.0s, 6.7 µs/file)
  photos/.masters  24 masters encoded in 3.4s
  photos  120 photos  (+120 in 0.0s, 0.12 ms/file)
```

Cold thumbnail viewport (empty cache), 120 JPEGs, 36 visible cells, 2 workers:

```console
$ target/release/thumbbench --dir /tmp/ms-rv14/photos \
    --cache /tmp/ms-rv14/cache --cache-mb 64 --workers 2 --views 1 --cold
 time to first thumbnail       1.95 ms
 viewport complete           167.81 ms   (4.66 ms/image over 36 cells)
 throughput                   214.5 images/s
 decode paths              exif 9 · jpeg-scaled 27 · full 0 · cache-hit 0
 cache                     36 entries, 1.7/64 MiB, 0 hits, 36 misses
 memory                    peak 5 MiB, sustained 5 MiB
 abandonment               stale 0 · unwanted 0 · queue-refused 0 · dedup 0 · failures 0
```

Warm cache (same cache directory):

```console
$ target/release/thumbbench --dir /tmp/ms-rv14/photos \
    --cache /tmp/ms-rv14/cache --cache-mb 64 --workers 2 --views 1 --warm
 time to first thumbnail       0.23 ms
 viewport complete             2.50 ms   (0.07 ms/image over 36 cells)
 throughput                 14233.0 images/s
 decode paths              exif 0 · jpeg-scaled 0 · full 0 · cache-hit 36
```

The cold viewport numbers demonstrate that the decode ladder is active
(`jpeg-scaled 27`, `full 0`), not merely that files were served from memory.
The warm numbers are a persistent-cache result, not a decoder result.

Filesystem microbenchmark on 100,000 empty files (`statx`/`openat2`/walk):

```console
$ target/release/millscale-bench --dir /tmp/ms-rv14/bench --files 100000 --rounds 2
  statx, 1 thread (per entry)                 100,000     1.035 µs     1.042 µs
  statx, N threads (per entry)                100,000     96.21 ns    101.68 ns
  openat2 + close (per file)                  100,000     2.177 µs     2.441 µs
  copy_file_range 64 MiB (per file)                 1    37.482 ms    38.499 ms
  walk_tree (per node)                              1    276.74 ns    281.59 ns
  find -maxdepth 1 (per entry)                100,000    531.01 ns    531.01 ns
  ls -l (per entry)                           100,000     4.619 µs     4.619 µs
```

### X11 launch and thumbnail smoke run

An existing `DISPLAY=:0` allowed a short real-window run against the disposable
fixtures and a disposable cache (no personal config: `MILLSCALE_NO_CONFIG=1`):

```console
$ MILLSCALE_NO_CONFIG=1 target/release/millscale \
    --left /tmp/ms-rv14/photos --right /tmp/ms-rv14/d1000 \
    --no-session --mode thumbs --cache-dir /tmp/ms-rv14/gui-cache2 \
    --exit-after 5 --dump /tmp/ms-rv14/gui2.json
telemetry written to /tmp/ms-rv14/gui2.json
```

| Metric | Observed |
|---|---|
| First paint / listing paint | 13.561 ms / 13.562 ms |
| Paints in 5.002 s | 9 |
| First thumbnail | 24.267 ms |
| Content decoded | 8 (from_exif 2, jpeg_scaled 6, full 0), 0 failed |
| Thumbnail decode p50 / p95 / max | 12.95 / 22.08 / 22.08 ms |
| App RSS current/peak | 67,900 KiB / 67,900 KiB |
| Worker RSS | 89,376 KiB |
| Cache after run | 8 entries, 687,296 bytes, 0 corrupt |

This verifies startup, first paint, the asynchronous cache open and the decode
ladder on a real X11 window. It is **not** a 4K measurement and the window was
not captured for documentation.

Not measured in this session, and therefore not claimed: 4K partial-damage frame
time, idle wakeups/second, 1M-entry RSS after the sparse-media change, live
Wayland scrolling/fractional-scale captures, and before/after deltas. Persistent
cache and cold source cache were separate runs; the OS page cache was not
dropped (`/proc/sys/vm/drop_caches` was not written).

## MS-115 recursive search (2026-12-04)

Scope: the on-demand search worker ([ADR 0016](adr/0016-bounded-recursive-search.md)),
not the UI renderer. Commands, fixtures and interpretation are recorded in
[`development/SESSION-12.md`](development/SESSION-12.md). The benchmark mode is
headless (`millscale --search-bench DIR --search-query TEXT [--search-content]`)
and does not open a window, read configuration or write a cache.

Host and build: Fedora 45, kernel 7.3.6-300, rustc 1.100.1, release profile
(`lto=fat`, `codegen-units=1`). Fixtures were generated under the ignored
`.cache/perf/` tree immediately before the runs, so the source page cache was
**warm**; this is not a cold-cache measurement. No personal files were used.

| Workload | Entries | Result | Run 1 | Run 2 |
|---|---|---|---|---|
| 100k files in 1,000 dirs, name substring `f042` | 101,000 visited | 1,000 hits | 51.0 ms (19,619/s) | 49.9 ms (20,044/s) |
| 100k files in 1,000 dirs, no match `zzz-no-such-name` | 101,000 visited | 0 hits | 45.5 ms | 45.5 ms |
| 20k files (≈79 MiB), content `needle` | 20,100 visited | 2,000 hits | 152.5 ms (13,115/s) | 154.0 ms (12,989/s) |
| 100k entries (5× hardlinked 79 MiB), content `needle` | 50,296 visited | 5,000 hits, capped | 384.0 ms (13,022/s) | 382.3 ms (13,079/s) |

The 100,000-entry content run stops at the 5,000-result cap after visiting about
half the entries; it is a cap measurement, not a full-scan measurement. The
20,000-file run is the full-scan content number. The 100,000-entry name run counts
the 1,000 directories as visited entries.

Observed in the scripted UI (headless Weston, 1600×1000, 100,000-entry content
fixture, 5,000-result capped content search with 20 scripted wheel steps):

| Metric | Result |
|---|---|
| Search | 5,000 hits, 50,296 visited, 454.9 ms, content mode |
| Paints / frames | 64 |
| Frame application p50 / p95 / p99 / max | 7.38 / 8.72 / 10.60 / 14.14 ms |
| App RSS during the run | 242,392 KiB (100k-entry listing + 5k results) |
| CPU average over the run | 25.1% |

This is a warm-cache, single-host measurement of the worker plus the overlay's
incremental painting; it does not measure compositor presentation latency and it
is not compared with another search tool.

These are single-run medians of a warm local filesystem on one machine. Network
mounts, cold metadata and cold page cache are not measured here and no comparison
with `find`, `rg` or another file manager is claimed.

## Video thumbnail scheduling (2026-12-05)

Scope: the content scheduler's admission estimate in
`crates/millscale-content/src/engine.rs`, not decode throughput or the UI
renderer. Full protocol, fixtures and interpretation are in
[`development/SESSION-13.md`](development/SESSION-13.md). Headless Weston
13, 1600×1000, release build; each run used an explicit disposable thumbnail
cache and the tested videos' source pages were evicted with `fadvise` before
every run (not a global cache drop). Baseline and fixed binaries differ only in
the video permit; the scheduler-wait accounting fix is in both.

A video decode reconstructs the coded frame, so its footprint is set by the
stream resolution, not the container length. The old estimate reserved
`clamp(src_size/8, 24, 300) MiB` for a video, letting one 2.4 GiB recording take
300 of the 320 MiB budget and serialize the three-worker pool. The new estimate
is a fixed 96 MiB admission permit; still images keep their size-scaled
estimate. `RLIMIT_AS` and the aggregate worker ceiling remain the hard bounds.

Measured peak RSS for one thumbnail decode (whole `media-thumb` process,
synthetic FFmpeg fixtures): 26 MiB (1080p H.264), 42 MiB (1080p HEVC), 87 MiB
(4K H.264), 148 MiB (4K HEVC). 96 MiB covers the H.264 paths and 1080p HEVC; the
4K HEVC generic path exceeds it, and an overlapping three-way 4K HEVC workload
can exceed the 320 MiB estimate by about 124 MiB. That is an estimate overshoot
recorded here, not an unbounded allocation; ADR 0013 §4 keeps the kernel limits
authoritative.

Twelve synthetic 2.4 GiB, 22-minute 1080p recordings (reflinks, distinct
inodes), seven interleaved pairs; medians:

| Metric | Baseline | Fixed |
|---|---|---|
| Viewport complete | 545.2 ms | 208.9 ms |
| Scheduler memory wait, whole run | 928.3 ms | 0 ms |
| Non-decode overhead p50 | 79.6 ms | 4.9 ms |
| Decode p50 | 39.5 ms | 41.7 ms |
| First thumbnail | 65.0 ms | 67.9 ms |

Paired viewport ratios: 2.67, 2.69, 2.52, 2.62, 2.71, 1.21 and 2.61×. The 1.21×
pair ran during a host I/O/CPU burst (decode p50 103 ms) and is kept in the
denominator. Decode time did not improve.

Operator-reported directory (34 H.264/MP4 recordings, 1080p with a few 720p,
287 GB, 18 min–4 h 25 min, local read-only ext4 SSD), three interleaved pairs;
medians:

| Metric | Baseline | Fixed |
|---|---|---|
| Viewport complete | 3069 ms | 1163 ms |
| Scheduler memory wait, whole run | 5329 ms | 0 ms |
| Non-decode overhead p50 | 143.5 ms | 6.3 ms |
| Decode p50 | 75.6 ms | 81.1 ms |
| First thumbnail | 101 ms | 127 ms |

These are not a reproduced "over 10 seconds" run; they establish that permit
waiting, not decode, was 5.3 s of a 3.1 s viewport for 34 large files and grows
with the number of large videos in the window. `viewport_complete_ms` is the
application's own all-wanted-thumbnails-ready metric, not compositor
presentation. No 72-visible-cell, mixed photo+video, network-mount or cold
global-page-cache measurement was made. `content.src_bytes_read` still reports
the container size for a video decode (≈104 GB for the 34-file run though only
`moov` plus one sample per file is read); that pre-existing counter is not used
in any number above and remains a separate observability defect.
