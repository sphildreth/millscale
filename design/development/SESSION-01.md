# Session 01 — Adaptive Commander product foundation

Status: foundation build complete; milestone acceptance is **not** claimed. This is
the exact working record for the session, including failures and limits.

## Host and baseline

| Item | Value |
|---|---|
| Host | Fedora 45, kernel `7.3.4-300.fc45.x86_64`, X11 (`:0`) |
| CPU / RAM | AMD Ryzen 9 3900X, 12C/24T; 62 GiB |
| Storage | NVMe, `/home` 1.9 T, ~581 G free at start |
| Toolchain | `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0`, edition 2024, resolver 3 |
| Baseline commit | `48759f6` (imported tree after the docs/design restructure) |
| Display | 8320×2160 virtual desktop across monitors; window captures are client areas |

Baseline reproduction before changes:

```
cargo fmt --all -- --check                        pass
cargo build --locked --workspace --release --bins pass
cargo test --locked --workspace --release         pass (11 media tests)
```

The imported 0.0.1 PoC launched at 1600×1000 with synthetic fixtures (dual
thumbnail mode, blue selection, no tabs or chrome, fixed two panes, WMV1 shown as
`UNAVAILABLE`). The capture was kept outside the repository. Historical numbers in
`design/PERFORMANCE.md` were treated as claims, not re-measured here.

## Reproduced gates at the end of the session

```
cargo fmt --all -- --check                                              pass
cargo clippy --locked --workspace --all-targets --release -- -D warnings pass
cargo test --locked --workspace --release                               pass
cargo build --locked --workspace --release --bins                       pass
cargo +nightly fuzz run {asf,mp4,content,cache} -- -max_total_time=30   pass
cargo deny check licenses                                              pass (warnings only for unused allowances)
```

Workspace tests: 16 media correctness tests, 11 GUI state/config/work tests,
9 cache tests (run through the root lib target), plus workspace unit targets.
CI is expected to run `scripts/check.sh`, which now includes fmt/clippy.

## Backlog status

| ID | Status | Evidence / limit |
|---|---|---|
| MS-001 | passed (review pending) | Locked build/tests/launch reproducible; no release tag |
| MS-010 | passed | Ownership marker; foreign/symlinked roots refused; scoped clear; unique `O_EXCL` temp files; header-first bounded reads; CRC covers kind/duration/position; index keyed by path hash + geometry + frame position; 9 cache tests |
| MS-011 | partial | All `unsafe` sites reviewed (below); one non-UTF-8 font-walk abort fixed; no independent external audit |
| MS-012 | partial | Global scheduler; bounded queues, objects, packets, keyframes, bytes; panic containment. No OS-enforced worker isolation/hang timeout; memory permits are estimates |
| MS-013 | partial | Fuzz targets built and executed; found/fixed two real crashes; no long campaign or automated corpus |
| MS-020 | passed | Indexed/unindexed ASF keyframe seek, bounded; FFmpeg YUV exact match |
| MS-021 | partial | Native PSNR/padding/malformed/pipeline tests pass; 96-file corpus unavailable |
| MS-022 | blocked | No authorized real mixed corpus; synthetic fixtures only |
| MS-030 | passed | PaneId/TabId generations, tabs, 1–4 layouts, target model, tests |
| MS-031 | partial | Raw-byte identity, stable cursor/sort/filter; 1M long-sort evidence absent; multi-selection lost on refresh |
| MS-032 | partial | No steady-state UI-thread FS/decode I/O; startup reads mounts/fonts; slow-mount/soak evidence absent |
| MS-103 | implemented, review pending | Adaptive Commander shell, settings, palette, context menus, screenshots |
| MS-104 | partial | Native images/video stills/text, duration+codec on live decode; cached codec omitted; no playback by design |
| MS-040 | partial | 100k paint, 72-tile cold/warm, scroll, 1080p/4K RSS measured; no 30-min soak, Nemo comparison, 1M run |
| MS-101/102 | not started | No additional codec claims |
| MS-201+ | not started | Write operations remain disabled; M3 approval required |

## Changes by commit

| Commit | Content |
|---|---|
| `5c34263` | docs/design split, canonical MIT LICENSE, edition 2024 for media crate |
| `da7c8f8` | DESIGN-SYSTEM and UX-SPEC derived from approved references; session record |
| `01f0a24` | Multipane/tab identity model, Adaptive Commander shell, command registry, settings/session, safe cache boundary |
| `2af0828` | Bounded ASF Simple Index + unindexed random access; tests and dev YUV oracle |
| `aad0629` | Vendored wmv-decoder safety bounds, panic containment, fuzz targets and regression fixtures, clippy/dead-code cleanup |
| this commit | User docs, final screenshots, measured evidence, roadmap/session updates |

## MS-011 unsafe/ABI audit

Reviewed sites and invariants:

- `millscale-sys`: raw `syscall0..6` x86_64 wrappers; arguments are passed through as
  registers and results checked with `check()` (negative errno). ABI is x86_64-only;
  no other architecture is claimed. `Statx::zeroed` is used before `statx`.
- `millscale-sys::fs`: `openat/openat2/close/renameat2/...` take NUL-terminated C
  paths. Callers build the buffer and push `0` (`work.rs`, `gfx.rs`, `io` walkers);
  `close` is called on every success path. `stat_batch` closes its directory fd on
  all exits. `walk_find` had an `ok()?` that abandoned the whole font search on a
  non-UTF-8 entry; fixed to skip that entry.
- `gfx.rs` font search uses bounded depth and a fixed 64 KiB directory buffer;
  `getdents64` records are bounds-checked by `dirent::parse_into`.
- `x11.rs` uses x11rb (safe API with the `allow-unsafe-code` feature), bounded
  `PutImage` bands under the 256 KiB request limit, clipped `CopyArea`, and a raw
  `poll(2)` on the X socket. `poll` timeout is converted to `usize` from a positive
  constant; the return value/EINTR are ignored deliberately (event loop re-polls).
- Canvas/font/icon code checks all slice and rect bounds; the thumbnail cache parser
  validates header fields and payload length before allocating.
- `panic=unwind` now, so the decoder boundary can contain third-party panics. The
  app sets a rate-limited panic hook; it never aborts the process for malformed media.
- Vendored `wmv-decoder` contains the crate's `ffi` module but the application uses
  only safe Rust APIs; the crate's own unsafe is MPL-2.0 upstream code.
- Residual: OOM and decoder hangs are not recoverable in-process (MS-012 open).
  Cache-key collision remains theoretically possible at 64-bit FNV, mitigated by
  source size/mtime/geometry checks; not an adversarial guarantee.

## MS-020 ASF evidence

Fixtures (synthetic, FFmpeg development-time only):

```
ffmpeg -f lavfi -i testsrc2=size=320x180:rate=15:duration=600 \
  -c:v wmv2 -b:v 300k /tmp/ms-fixtures/videos/long_wmv2_10min.wmv
```

Measured with the release `media-thumb`:

| Case | Result |
|---|---|
| 10-min WMV2, 75%, indexed | 6.74 ms total, 52 packets read, 6 keyframes decoded, PTS 450400 ms, RSS 5.3 MiB |
| 10-min WMV2, 75%, index GUID stripped | 64 packets read, same PTS 450400 ms, bounded fallback |
| Old sequential path | Would decode ~6750 frames and stop at the 2000-frame budget; no longer used |
| FFmpeg oracle | `ffmpeg -ss 450.4 ... -pix_fmt yuv420p` vs `media-yuv`: Y/U/V planes bit-identical (`maxdiff 0`, PSNR 99) |

Tests: indexed and stripped-index paths agree on the keyframe; corrupt entry counts
do not panic or run away; oversized object regression is rejected; the WMV2 IDCT
overflow regression is contained. The 4-second fixture's native PSNR gate remains
≥45 dB.

## Performance measurements (new)

Fixtures: `/tmp/ms-perf/mixed3000` = 2000 synthetic JPEG entries + 1000 hardlinks to
a generated 1 s H.264 clip; `/tmp/ms-perf/d100000` = 100 000 empty entries. All
measurements on the host above, window client area 1600×1000 or 1920×1048, release
build, isolated XDG config/cache. Numbers in this table were re-run on the final
build after the cache-v6 and polling changes, except where marked earlier. Source page cache was warm after
fixture creation; thumbnail cache was explicitly cold or warm as noted.

| Workload | Result |
|---|---|
| 100k entries, detailed, first useful listing paint | **47.9 ms** (first window paint 14.5 ms; enumeration 30.6 ms) |
| 100k scroll frame app time | p50 2.28 ms, p95 2.96, **p99 4.29**, max 15.80 ms; frame interval p99 18.2 ms including deliberate poll sleeps |
| 72-tile gallery cold (single pane, 70 tiles requested) | first thumb 29.1 ms, **viewport complete 214.0 ms**, RSS 63.4 MiB, CPU 9.8% |
| 72-tile gallery warm | first thumb 17.4 ms, **viewport complete 25.4 ms**, RSS 59.2 MiB, CPU 1.0% |
| 24-tile dual pane cold (earlier build) | first thumb 30.8 ms, viewport 97.9 ms, decode p50 7.8 ms, RSS 62.9 MiB |
| 24-tile dual pane warm (earlier build) | first thumb 21.5 ms, viewport 27.0 ms, RSS 58.9 MiB |
| 3000-item gallery scroll | frame app p50 5.38, p95 7.24, **p99 8.70**, max 12.49 ms; frame interval p99 31.3 ms (including 15 ms poll); RSS peak 118.0 MiB; 986 stale/unwanted requests dropped |
| MP4/H.264 320×180 extraction | p50 **2.0 ms**, RSS ~4 MiB |
| MP4/H.264 1920×1080 extraction | p50 **44.3 ms**, standalone RSS 24.5 MiB |
| MP4/H.264 3840×2160 extraction | p50 **169.2 ms** (above the 100 ms target), standalone RSS 84.8 MiB |
| Idle settled CPU | **0.2%** average over a 10 s idle detailed pane, 3 paints/frames after startup, RSS 58.8 MiB; no continuous decode |

Historical targets (100k 40.4 ms; MP4 65 ms; cold viewport 1.71 s; warm 18 ms;
139 MB RSS) are from the imported PoC and were not re-measured under identical
conditions. Current 100k paint is 51.3 ms (still under the 100 ms target); current
MP4 extraction is faster than the historical median but the 4K case misses the
100 ms target. Do not conflate MB/MiB or cold/warm caches.

## Fuzzing

`cargo +nightly fuzz build` then, after fixing the initial findings:

```
cargo +nightly fuzz run asf     -- -max_total_time=30 -timeout=10 -rss_limit_mb=1024
cargo +nightly fuzz run mp4     -- -max_total_time=30 -timeout=10 -rss_limit_mb=1024
cargo +nightly fuzz run content -- -max_total_time=30 -timeout=10 -rss_limit_mb=1024
cargo +nightly fuzz run cache   -- -max_total_time=30 -timeout=10 -rss_limit_mb=1024
```

| Target | Runs (30 s) | Outcome |
|---|---|---|
| asf | 750 | no crash/OOM/hang after fixes |
| mp4 | 2337 | no crash/OOM/hang |
| content | 97 | no crash/OOM/hang |
| cache | 228394 | no crash/OOM/hang |

After the cache-key change (video frame position) the cache target was re-run for
20 s: 162 643 runs, no findings; ASF re-ran 20 s: 466 runs, no findings.

Earlier runs found two real defects, both retained as sanitized regression fixtures
and tests:

1. A malformed ASF packet declared a ~2.3 GiB media object; upstream
   `wmv-decoder 0.2.0` resized before checking and aborted on allocation failure.
   Fixed by vendored bounds (8 MiB objects, 1 MiB extradata, 16 MiB packets) and a
   bounded packet scan (96 MiB).
2. Malformed WMV2 blocks overflow the IDCT; overflow checks in the vendored crate
   turn this into a contained decode error instead of a process abort.

The fuzz corpora/artifacts are gitignored. Fixture SHA-256 prefixes:
`asf_oversized_object.wmv` `caf499a8671561b2`, `asf_wmv2_idct_panic.wmv`
`bb5c044ccc6c5e2a`.

## Screenshots

Real captures (no retouching) in `design/ui/implementation/`:

- `01-main-dual-pane.png` — 1920-wide dual pane, detailed project + video gallery
- `02-command-palette.png`
- `03-quick-look.png` — video still with duration/codec
- `04-settings-appearance.png`
- `05-thumbnail-gallery-3000.png` — 3000-entry mixed directory filtered to 1000 videos
- `06-four-pane-layout.png`

Fixtures are synthetic; no personal media, paths, filenames or caches are shown.
The WM limited the client area to 1920×1048 on the active monitor; a larger capture
was not possible without moving the window to another display.
Comparison with the approved mockups: palette/settings/quad/tab/selection/hover
language matches the graphite-orange system. Differences: host font (DejaVu Sans),
Quick Look has no playback controls (intentional), write commands visibly disabled,
expanded sidebar. See `design/ui/implementation/README.md`.

## Functional verification performed

- Launch/exit, start-location handling, independent pane paths/history, name-column
  resize, three-pane and stacked presets (exercised; four-pane captured), symlink
  type/list handling without following targets, layouts 1/2/4 (three-pane preset
  present in state; screenshot set covers 2 and 4), divider drag, add/close tabs,
  sort by size via header/label, filter, hidden files, bookmarks, non-UTF-8 name
  escaping, error state for an unreadable directory, Quick Look image/video/text,
  Properties, Settings appearance change (thumbnail size), palette launch of a
  layout change, context menu, target chip updates, session restore across restart,
  config/session atomic files.
- Rapid navigation while decoding and stale work: stale/unwanted counters increase
  and no wrong-directory thumbnails were observed in spot checks. A dedicated
  wrong-file assertion test is still missing (MS-032/MS-040).
- Cache: unit tests for foreign/symlinked roots, scoped clear, truncation, oversized
  headers, concurrent writers, legacy adoption, frame-position isolation and
  per-variant indexing/eviction accounting.
- Metadata failures are marked unknown once instead of being re-requested forever. UI warning path exists; an
  end-to-end unwritable-cache run was not completed.
- No source file is modified; all write commands are disabled.

## Known problems and open gates

1. **MS-012 containment**: OOM/hang recovery still relies on in-process bounds and
   panic unwinding, not an OS-limited worker. A hostile file that allocates within
   the 8/32 MiB limits but hangs a decoder would block a worker (queue backpressure,
   UI responsive, no result). Needs the worker-isolation milestone.
2. **4K video extraction p50 169 ms**, above the 100 ms target; 1080p is 44 ms.
3. No 30-minute endurance run, no Nemo comparison, no 1M-entry sort measurement.
4. MS-022 blocked: no authorized real video corpus; codec coverage remains MP4/H.264
   and ASF/WMV2. WMV1 is rejected (contained arithmetic overflow). AVI/MKV/HEVC/
   WMV3/VC-1 unsupported.
5. Multi-selection is not preserved across a refresh (cursor is). Named workspaces,
   shortcut rebinding, clipboard and recursive search are not implemented and are
   not advertised.
6. `cargo deny check licenses` passes with `deny.toml`; cargo-deny is not installed by
   the CI workflow, so licence auditing is currently a local/manual gate.
7. Cached video previews lose codec text (duration and source dimensions are stored;
   codec is not) and the cache filename retains a 64-bit path hash, with source
   size/mtime/geometry validation as the collision mitigation.
8. The UI-thread event loop polls the X fd at 4 ms while work is pending; idle is
   30 ms. This is not continuous rendering, but a pipe-based wakeup would be cleaner.
9. High-DPI display scaling and native Wayland are unverified; only the Name column
   width is resizable (Size/Type/Modified widths are fixed).
10. The generated window screenshots are 1920×1048 because the WM shrank the client
   area; no larger capture was taken.

## Fixtures and provenance

All committed fixtures are synthetic FFmpeg outputs or fuzz mutations of them, or
synthetic PPM references generated from our own decoder for scaler tests (clearly
labelled). No personal media was used. Temporary fixtures live under `/tmp` and are
not in Git.
