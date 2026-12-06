# Session 13 — video thumbnails must not serialize on container size

Date: 2026-12-05. Reference host: Fedora 45, kernel 7.3.6-300, 24 logical CPUs,
btrfs on NVMe, rustc 1.100.1, release profile (`lto=fat`, `codegen-units=1`),
headless Weston 13, 1600×1000. Base commit `68e23bc`.

Trigger: *"Directories with many large videos take too long to render previews.
An example is the `/mnt/incoming/webcams` directory; sometimes it's fast,
sometimes it's more than 10 seconds."*

## Root cause

`estimate_request` in `crates/millscale-content/src/engine.rs` sized a video
permit from the **container file size**:

```rust
(src_size / 8).clamp(24 << 20, 300 << 20)
```

A video decode reconstructs the coded frame; a four-hour 1080p recording is
gigabytes long but needs one 1080p frame buffer. The estimate therefore reserved
300 MiB of the default 320 MiB scheduler budget for a single 2.4 GiB recording.
Only one of the three decoder workers could hold a permit; the other two blocked
inside `MemoryBudget::reserve` before dispatching, and gallery viewports
serialized. Decode time itself was unchanged (p50 75 ms on 1080p). This is why
the same directory was sometimes fast (thumbnail cache warm / fewer videos in
the window) and sometimes slow: the wall time was dominated by permit waiting,
which grows with the number and size of the videos.

A second defect was found while measuring it: `Engine::snapshot` read
`Stats::mem_wait_us`, but `MemoryBudget::reserve` records the wait on the budget's
own `waited_us`. Nothing ever wrote the `Stats` field, so every wait counter in
diagnostics and `thumbbench` was a constant zero. The snapshot now reads the
budget.

## Change

- A video request reserves a documented `VIDEO_DECODE_PERMIT = 96 MiB` regardless
  of container length. Three permits fit in the default 320 MiB budget, so the
  default three-worker pool runs at its designed concurrency.
- Still-image estimates are unchanged (`src_size × 8`, clamped 24–200 MiB).
- No hard bound was weakened. `RLIMIT_AS` (512 MiB per worker by default) and the
  aggregate `worker_mem_mb` ceiling (1536 MiB) remain the kernel-enforced limits.
  The permit is an admission heuristic; ADR 0013 §4 already says this.
- GUI telemetry now reports `content.scheduler_mem_wait_us`.

Files: `crates/millscale-content/src/engine.rs`,
`crates/millscale-gui/src/telemetry.rs`.

## Tests

```console
$ cargo test --locked --lib engine::
running 7 tests
test engine::tests::video_permit_does_not_scale_with_the_container_size ... ok
test engine::tests::default_budget_admits_one_video_decode_per_worker ... ok
test engine::tests::memory_budget_wait_is_counted_and_reported_in_the_snapshot ... ok
test engine::tests::still_image_permit_still_scales_with_the_source_size ... ok
...
test result: ok. 7 passed; 0 failed
```

`cargo fmt --all -- --check` and
`cargo clippy --locked --workspace --all-targets --release -- -D warnings`
pass, and so does the complete gate:

```console
$ bash scripts/check.sh
...
check.sh: all gates passed
```


## Measured decode footprint

One thumbnail through `target/release/media-thumb`, peak RSS of the whole
process (`/usr/bin/time -v`), synthetic fixtures generated with FFmpeg (oracle
only, never at run time):

| Fixture | Codec / path | Peak RSS |
|---|---|---|
| 1920×1080, 6 s | H.264, MP4 fast path | 26 MiB |
| 1920×1080, 6 s | HEVC, generic path | 42 MiB |
| 3840×2160, 6 s | H.264, MP4 fast path | 87 MiB |
| 3840×2160, 4 s | HEVC, generic path | 148 MiB |

96 MiB covers the H.264 paths and the 1080p HEVC path. The 4K HEVC generic path
exceeds it; with three such decodes the admission estimate can exceed 320 MiB by
about 124 MiB. The kernel `RLIMIT_AS` ceiling still bounds each worker and the
aggregate ceiling bounds the pool, so this is an estimate overshoot, not an
unbounded allocation. It is recorded here rather than hidden by lowering the
permit to 160 MiB, which would reduce the default pool to two concurrent decodes
and miss the cold-viewport target below.

## Measurement protocol

Two workloads, same binary layout, same headless Weston, disposable
`XDG_CONFIG_HOME`/`XDG_CACHE_HOME` and thumbnail cache. The source page cache for
every measured video was evicted with `posix_fadvise(POSIX_FADV_DONTNEED)` before
each run (`fadvise` is advisory; the run order was interleaved to spread any
residual cache benefit across both binaries). Baseline and fixed binaries were
built from the same tree; the only difference is the video estimate (the wait
accounting fix is in both). Each run discarded the thumbnail cache.

The baseline and fixed releases were built into `target/` and
`target/baseline/`; runs alternated baseline, fixed, baseline, fixed…

## Results — synthetic large videos

Twelve 2.4 GiB, 22-minute 1080p/H.264 recordings, reflinked from one master so
each has a distinct inode and its own cache identity without duplicating extents.
Seven interleaved pairs, 8 s run, default limits (3 workers, 320 MiB permit
budget, three-permit video estimate after the change):

| Metric (median of 7) | Baseline | Fixed |
|---|---|---|
| Viewport complete | **545.2 ms** | **208.9 ms** |
| Scheduler memory wait (whole run) | **928.3 ms** | **0 ms** |
| Non-decode overhead p50 | 79.6 ms | 4.9 ms |
| Decode p50 | 39.5 ms | 41.7 ms |
| First thumbnail | 65.0 ms | 67.9 ms |
| Decoded / submitted | 12 / 12 | 12 / 12 |

Paired viewport ratios were 2.67, 2.69, 2.52, 2.62, 2.71, 1.21 and 2.61×. The
1.21× pair also had a decode p50 of 103 ms (against 39–45 ms elsewhere): the
host had an I/O/CPU burst, and both binaries were slow. That outlier is retained
in the denominator. Decode time did not improve — the fix restores concurrency,
it does not make codecs faster.

## Results — operator-reported directory

The operator-reported directory: 34 H.264/MP4 recordings, 1080p (a few 720p),
287 GB total, durations 18 min–4 h 25 min, on a local read-only ext4 SSD
(`noatime`, non-rotational). Three interleaved pairs, 10 s run, cold thumbnail
cache, source pages evicted per run. No file names, paths or frames were recorded;
the cache was an explicit disposable directory.

| Metric (median of 3) | Baseline | Fixed |
|---|---|---|
| Viewport complete | **3069 ms** | **1163 ms** |
| Scheduler memory wait (whole run) | **5329 ms** | **0 ms** |
| Non-decode overhead p50 | 143.5 ms | 6.3 ms |
| Decode p50 | 75.6 ms | 81.1 ms |
| First thumbnail | 101 ms | 127 ms |
| Decoded / submitted | 34 / 34 | 34 / 34 |

Baseline viewport values were 3160, 2863 and 3069 ms; fixed values were 1543,
1163 and 1159 ms. The scheduler wait exceeds the viewport time because up to
three worker threads can be blocked at once.

These numbers do not reproduce a single "over 10 seconds" run: the reported
latency depends on file count, mount load and how much of the window is video.
They do show the mechanism that made such runs possible — 5.3 s of pure permit
waiting for 34 files, growing linearly with the number of large videos.

## Interpretation limits

- The cold source claim is per-file `fadvise` eviction, not a dropped global
  page cache; `/proc/sys/vm/drop_caches` was not written. Thumbnail caches were
  cold. Runs on the synthetic set used fresh reflinks; extents are shared, but
  page cache is per-inode.
- `viewport_complete_ms` is the application's own telemetry (all wanted visible
  thumbnails reported ready), not compositor presentation or input latency. The
  window was headless Weston; no physical-display capture was made.
- The synthetic videos are encoded by FFmpeg from `testsrc2`, not real camera
  output; bitrate and keyframe interval differ from the operator's files. The
  operator-directory runs cover that difference but are aggregate-only.
- The 72-tile cold-viewport target in `PERFORMANCE.md` was not re-measured at 72
  visible cells; the 1600×1000 window showed 34 (operator) and 12 (synthetic)
  cells. No mixed photo+video or network-mount measurement was made.
- `content.src_bytes_read` still reports the **container size** for every video
  decode (`worker.rs` sets `bytes_read = meta.len()`), so the 12 synthetic
  recordings report ≈31 GB and the 34 operator files report ≈104 GB read while
  only the `moov` plus one compressed sample (≈0.1–0.3 MB each) is read. That
  counter predates this change, is not used in any number above, and is left
  as a separate, unfixed observability defect.
- This was an admission-estimate change, not a codec or renderer change. 4K
  HEVC can now over-admit the scheduler estimate (see the footprint table); the
  hard `RLIMIT_AS` and aggregate ceiling are unchanged.
