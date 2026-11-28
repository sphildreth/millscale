# Performance contract

## Reported PoC baseline (not independently reproduced)

The development machine was reported as Ryzen 9 3900X, NVMe, Btrfs zstd:1,
X11/Cinnamon. Historical raw/summary evidence is archived under history/poc.
The latest media phase used 97 files (96 MP4/H.264 and one unsupported AVI),
not the full real mixed-format library. The 3,000-entry stress test used duplicate
symlinks, not 3,000 distinct long videos. Older reports differ in workload/window
size/cache conditions; retain those differences instead of blending runs.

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
