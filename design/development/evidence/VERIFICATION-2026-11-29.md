# Verification evidence — 2026-11-29 (Session 09, round 9)

Commit under test: `004e5e7` (plus the security commits `e655622` and the
Wayland commits it builds on). Reference host: Fedora 45, X11 display `:0`,
16 logical CPUs; release binary built by `scripts/check.sh` with the locked
workspace.

This record covers bounded verification debt only. It is not a claim of
exhaustive proof, and the self-review is not independent signoff.

## Fuzz campaign

The four committed libFuzzer targets were run directly against the current
release fuzz binaries for 60 seconds each, reusing the committed corpora. The
`cargo fuzz run` wrapper did not report completion reliably in this environment,
so the binaries were invoked directly; command shape:

```text
target/x86_64-unknown-linux-gnu/release/<target> \
  -max_total_time=60 -rss_limit_mb=2048 -print_final_stats=1 corpus/<target>
```

| Target | Executions | Exec/s | New units | Peak RSS | Crashes/artifacts |
|---|---|---|---|---|---|
| asf | 1,432 | 23 | 40 | 479 MB | 0 |
| mp4 | 4,422 | 72 | 37 | 533 MB | 0 |
| content | 167 | 2 | 0 | 494 MB | 0 |
| cache | 412,268 | 6,758 | 0 | 150 MB | 0 |

After WMV1 support landed, the ASF target was rebuilt and run again for 60 s:
**1,172 executions, 36 new units, 472 MB peak RSS, no crash/artifact**. This
exercises the new WMV1 header and MS-MPEG4-v3 block path through ASF keyframe
decoding and the thumbnail entry point.

`fuzz/artifacts` still contains only the retained Session 01 ASF OOM regression;
no artifact was produced by either campaign. The content target is slow because it
loads a 165-file/11 MB corpus with real decodes; the campaign is correspondingly
shallow and does not replace a longer campaign.

## Microbenchmarks

`target/release/millscale-bench --files 20000 --dir /tmp/ms-bench-d1 --rounds 5
--threads 8` (synthetic directory, warm dentry cache; full log in
`bench-2026-11-29.txt`). Selected medians:

| Operation | Median |
|---|---|
| getdents64 + parse (per entry) | 266 ns |
| dirent record parse | 10.1 ns |
| ASCII casefold | 10.1 ns |
| fold + sort 100% (per entry) | 18.3 ns |
| visible-window computation (per frame) | 0.716 ns |
| binary search (per lookup) | 209 ns |
| statx, 1 thread | 1.118 µs |
| statx, 8 threads | 181 ns |
| openat2 + close | 2.635 µs |
| renameat2 (same dir) | 4.103 µs |
| unlinkat | 4.169 µs |
| copy_file_range, 64 MiB | 1.32–1.58 GiB/s |
| find -maxdepth 1 (per entry) | 639 ns |
| ls -l (per entry) | 3.978 µs |

FICLONE was unsupported on the test filesystem; reflink tier was skipped as
reported by the harness.

## Thumbnail scroll benchmark

120 synthetic 800×600 PNGs, cold thumbnail cache, 1400×900, 8 s scripted
continuous scroll (`--scroll-bench 8 --mode thumbs --dump`). Full telemetry:
`scroll-telemetry-2026-11-29.json`.

| Metric | Measured |
|---|---|
| Frames / paints | 569 / 569 (8.004 s uptime) |
| First paint | 12.61 ms |
| App frame p50 / p95 / p99 / max | 1.27 / 7.26 / 9.02 / 12.25 ms |
| Frame interval p50 / p95 | 6.20 / 31.74 ms |
| Scroll frame average | 2.25 ms |
| Thumbnail decode p50 / p95 / max (n=190) | 7.29 / 9.28 / 14.08 ms |
| First thumbnail | 28.26 ms |
| App RSS | 67.7 MiB |
| Worker RSS | 105.6 MiB |
| Worker crashes / restarts / timeouts | 0 / 0 / 0 |
| Thumb cache | 120 entries, 10.3 MiB |
| Hit rate during run | 35.8% |
| CPU average | 15.2% |
| Pending work at exit | 0 |

These are warm-cache, synthetic-media numbers; they are not a cold-spinning-disk
or network-mount measurement.

## UI event paths

JSONL evidence (every `ok:true` assertion) committed under this directory:

- `ui-overlays.jsonl` — archive inspector opened from the palette, custom-action
  picker, Open With results (117 matches), Add Network edit + message, and the F5
  confirmation dialog, all driven by real key/type events.
- `ui-watcher.jsonl` — an externally created file appears without manual refresh
  (1 → 2 entries).
- `ui-trash.jsonl` — isolated synthetic Trash lists and closes.

Screenshots: `../../ui/implementation/session-09/archive-inspector.png` and
`trash-listing.png` (synthetic fixture only). `MILLSCALE_TRASH_HOME_ONLY=1` gates
mount-Trash enumeration for tests; see security self-review F-S4.

## Endurance

A 30-minute scripted soak (`scripts/soak.sh 1800`) over the synthetic image and
20k-file trees is running against the scroll-clip build (`d68637a`; PID 195723,
SOAK_ROOT `/tmp/millscale-soak-10`). An earlier soak was stopped when the clip
fix changed the release binary. Its telemetry
(`samples.csv`, `telemetry.json`, `app.log`) is appended here when the run
completes. It must be read from the generated CSV/JSON, not from this paragraph.

## Endurance result (post-fix build, 33 minutes)

The scripted soak over the synthetic image and 20k-file trees ran for
`uptime_s = 2003.4` (33.4 min) on the scroll-clip build. Telemetry:
`endurance-2026-11-29.json`; 10 s samples: `endurance-2026-11-29.csv`.

| Metric | Measured |
|---|---|
| Paints/frames | 16,734 |
| App RSS current / peak | 71.4 / 85.4 MiB |
| Worker RSS current / peak | 103.5 / 124.7 MiB |
| CPU average | 1.70% |
| Worker crashes / restarts / timeouts | 0 / 0 / 0 |
| Thumb cache | 240 entries, 26.9 MiB (budget 256 MiB), 0 corrupt |
| Submitted / decoded / cache hits | 1492 / 240 / 1250 |
| Pending work at exit | 0 |

**Caveat:** the frame-time maxima (≈993 s) are contaminated by an X server
stall caused by the test tooling (a screenshot client blocked the display while
the soak was running); the app was blocked in `XPutImage`, not doing work. RSS,
worker and cache metrics are unaffected and stable. A clean rerun without
concurrent X clients is required to use the frame-latency percentiles. The run
also did not self-terminate at 1800 s while the display was blocked; it exited
when the display recovered/closed.

## Clean 15-minute endurance rerun (no concurrent X clients)

`uptime_s = 900.021`, 18,011 frames, source commit with the scroll-clip fix.
Telemetry: `endurance-clean-2026-11-29.json`; samples:
`endurance-clean-2026-11-29.csv`.

| Metric | Measured |
|---|---|
| App frame p50 / p95 / p99 / max | 1.95 / 8.01 / 16.40 / 25.08 ms |
| Frame interval p50 / p95 | 47.56 / 201.47 ms (harness scroll tick + mode changes) |
| App RSS current / peak | 72.0 / 86.2 MiB |
| Worker RSS current / peak | 103.8 / 124.5 MiB |
| CPU average | 4.75% |
| Worker crashes / restarts / timeouts | 0 / 0 / 0 |
| Thumb cache | 240 entries, 26.9 MiB, 0 corrupt, 85% hit rate |
| Submitted / decoded / failed | 1602 / 240 / 0 |
| Pending work at exit | 0 |

This replaces the contaminated frame-latency numbers from the earlier run; the
33-minute run remains useful for RSS/leak evidence. No X clients were used
during this rerun.

## Archive-extraction fuzz target

Archive extraction was moved into the `millscale-archive` library so the parser
and safety rules can be fuzzed without a window. New `fuzz/fuzz_targets/archive.rs`
treats every input as ZIP/TAR/tar.gz/tar.zst, extracts into a fresh temporary
directory with tiny budgets (1 MiB per entry / 4 MiB total / 1,000 entries), and
discards the result. 60 s campaign:

| Executions | New units | Peak RSS | Crashes/artifacts |
|---|---|---|---|
| 153,351 | 2,628 | 431 MB | 0 |

No escape, panic, artifact or unbounded write occurred. The existing ops tests
(round-trip, traversal refusal, symlink skipping, limits, listing truncation)
continue to pass against the library-backed extraction path.
