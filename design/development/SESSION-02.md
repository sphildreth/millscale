# Session 02 — visual refinement, decoder containment, cache and format coverage

Status: implementation complete for the scope recorded here; milestone acceptance is
**not** claimed. This is the working record, including what remains untested.

## Host and baseline

| Item | Value |
|---|---|
| Host | Fedora 45, kernel `7.3.4-300.fc45.x86_64`, X11 (`:0`) |
| CPU / RAM | AMD Ryzen 9 3900X, 12C/24T; 62 GiB |
| Storage | NVMe, `/tmp` tmpfs 32 GiB |
| Toolchain | `rustc 1.100.0`, `cargo 1.100.0`, edition 2024, resolver 3 |
| Session start | `f8cd14f` (Session 01 completion) |
| Window captures | X11 client area, 1600×1000 or 1920×1080 as noted |

Baseline before changes:

```bash
cargo fmt --all -- --check                         pass
cargo build --locked --workspace --release --bins  pass
cargo test --locked --workspace --release          pass (media 16, GUI 11, cache 9, workers 0)
```

## Priority 1 — visual refinement

- Centralised tokens in `crates/millscale-gui/src/theme.rs` at the requested values:
  `#15181C` window, `#1C2127` surface, `#252C34` raised, `#39414A` border,
  `#F28C28` accent, `#50371F` selected, `#E8ECF0`/`#A6B0BC` text, 14/12/18 px type,
  18 px icons, 24/30/36 px rows, 44 px toolbar, 32 px controls, 4 px spacing.
- Toolbar rebuilt as four groups with responsive hide order (filter, commands label,
  layout, view toggles) so controls cannot overlap; the path field always keeps a
  usable width. The product title is **Millscale** only: the window title, brand
  block, help and all user-facing text contain no internal design-concept name. The
  toolbar shows the approved orange/silver fast-folder at 28 px with the silver
  Millscale wordmark (`#D8DEE3`).
- Independent pane breadcrumb controls now include per-pane list/grid selector,
  refresh and sort. Detailed columns (Name, Size, Type, Modified) are all resizable
  and persisted in the session.
- Active pane has a 2 px orange outline, orange tab rule and `ACTIVE` chip; the
  target has `TARGET →`; a single active target shows `ACTIVE · TARGET`. The status
  bar repeats the target textually.
- Tabs, gallery cards, duration overlays, captions, selection, hover, scrollbars
  (12 px track with visible thumb, hover orange), split-divider hover/drag, F-key
  strip, sidebar grouping/rail and tooltips (including disabled reasons) were
  refined. The per-pane thumbnail slider has four stops and requeues thumbnails.
- Quick Look uses 68% of the body for the preview, scales large previews with a
  bounded nearest-neighbour path, keeps metadata readable, exposes previous/next,
  open-external and close, and adds no fake playback controls. A picture is never
  upscaled beyond its native size.
- Properties now asks the shared scheduler for a thumbnail and media metadata, so
  resolution, duration and codec are available without a UI-thread decode.
- Command palette adds enabled-state text (`ready`/`disabled`), reason text,
  shortcut chips, result count and a scroll indicator.
- Settings uses a 196 px category rail, category explanations, 60 px preference
  rows, real toggles/steppers and live read-only cards (token preview, implemented
  formats, cache/queue/worker/memory, shortcut reference, safety statement).

Remaining visual limits: DejaVu Sans is still the host approximation; X11 scaling
is not exercised; the preference rows do not use a native toolkit.

### Corner rendering correction

The shared `fill_round_rect`, `stroke_round_rect` and `fill_circle` primitives used
integer pixel masks and coarse quarter rings. That produced stair steps, detached
border pixels and the appearance of rectangular corner masks.

They now share one radius/geometry model and use 8×8 coverage samples only in the
four corner squares (or circle edge pixels). Straight runs remain opaque, no
allocation or coverage buffer is created, and fills/borders use the same radius.
The UI radius is 4 logical pixels everywhere (3–4 px requirement); tiny accent rails
are square. The extra 1 px top-highlight rectangle that protruded through dialog
corners was removed. The detailed-list header is now a fixed overlay drawn after the
scrolling rows.

Verified at normal/small/large text scales and 1200/1600/1920-wide windows. Native
compositor fractional scaling remains outside this X11 renderer, as recorded in the
known limitations.

### Scrolling defect found in review

Wheel scrolling copied the entire pane content rectangle with X11 `CopyArea`, including
the detailed-list column header and the scrollbar. The header then moved with the
rows, so labels such as Name/Size/Type/Modified appeared over directory entries and
the view looked like it jumped. Scroll limits also used the full pane height instead
of the body height below the header, so the final row could stay clipped.

Fixed in `scroll_by`/`ensure_visible`/`max_scroll`/`dirty_rows`/scrollbar geometry:
only the body below the header is copied, the header is painted after the rows as a
fixed overlay, the scrollbar is repainted, dirty rectangles use the body offset, and
limits use the actual content viewport. The CopyArea optimization is retained for
wheel scrolling.

## Priority 2 — dialogs, settings and persistence

- All-column resizing, per-tab thumbnail size and column widths are persisted.
- Copy Path is implemented through the X11 CLIPBOARD selection (non-destructive,
  path text only) and verified with `xclip -selection clipboard -o` against a
  scripted `--copy-path` run. Named workspaces, shortcut rebinding/conflict
  detection and generic clipboard actions (file names/contents) remain **not
  implemented** and are retained as backlog MS-106/MS-107.
- No decorative control was added: every enabled setting still writes config and
  applies live where supported. Restart-required scheduler/cache fields say so.

## Priority 3 — MS-012 decoder containment

New `millscale-content::worker` + `decoder-worker` binary + `millscale-sys::process`:

- Child applies `RLIMIT_AS` (512 MiB), `RLIMIT_CPU` (30/35 s),
  `RLIMIT_FSIZE=0`, `RLIMIT_CORE=0`, `RLIMIT_NOFILE=32`, then
  `PR_SET_PDEATHSIG(SIGKILL)` with a parent-id recheck.
- Versioned, length-prefixed IPC: 4 KiB path, 64-byte codec, 1 KiB error,
  64 MiB payload; pixel geometry must match the payload exactly.
- Parent deadline, kill/reap, restart, crash/timeout/spawn-failure counters,
  fail-closed spawn behaviour. No in-process decode fallback.
- `O_NOFOLLOW` + source size/mtime validation + decode through `/proc/self/fd/N`.
- Aggregate RSS reads application plus descendant workers. Diagnostics and JSON
  telemetry report both.

Fault-injection tests (`tests/worker_isolation.rs`, real worker binary):

```
cargo test --locked --release --test worker_isolation
9 passed: normal MP4 decode, changed source refusal, symlink refusal, hang ->
  Timeout + child gone, abort -> Crashed + child gone, RLIMIT_AS OOM -> contained,
  Drop reaps child, Engine recovers after abort (1 crash, restart, next decode
  succeeds), Engine recovers after hang (1 timeout, restart, next decode succeeds).
```

MS-012 status: **containment mechanism implemented and objectively tested**; the
remaining gap is a machine-wide aggregate hard ceiling (the scheduler permit is
still an estimate; the kernel limit is per worker). It is retained as MS-108.

## Priority 4 — thumbnail correctness and cache

- WMV1 was routed through the WMV2 decoder and published partially reconstructed
  (corrupt) output. It is now explicitly refused; the regression test asserts an
  `Unsupported("WMV1…")` error rather than a picture. The fuzz oversized-object
  fixture was rewritten to FourCC `WMV2` so its ASF allocation-bound regression
  still reaches the parser.
- `Thumb` now carries container duration; cached entries store codec text,
  duration, source dimensions, kind and CRCs. Cache version bumped to 8 with device/inode identity; older
  entries miss and self-heal.
- Local decode opens `O_NOFOLLOW`, validates size/mtime and (when available)
  device/inode identity, and decodes through the stable descriptor. Cache headers
  store and revalidate device/inode identity; writes stay unique-temp + fsync +
  atomic rename. New tests cover codec round-trip, deleted
  directory recreation, read-only shard write failure, stale decoder version
  discard, and the existing corruption/concurrency/ownership cases.
- Residual: 64-bit FNV path hash collisions remain theoretically possible, mitigated
  by header path hash + source size/mtime + geometry checks; not adversarial
  collision resistance.

## Priority 5 — endurance and performance evidence

Corpus: `/tmp/ms-endurance` — 24 unique synthetic videos covering MP4/H.264
(including 1080p and 4K), MKV/H.264, MP4/HEVC (1080p), AVI/H.264, AVI/MPEG-4,
AVI/MJPEG and ASF/WMV2; 2,000 generated 12 MP/24 MP JPEGs (188 MB); a project
directory of Markdown files. The 2,000-photo directory is the same synthetic set
used in Session 01; the video set is generated test patterns. No real/personal media
was used.

The 30-minute run used the scripted `--endurance 1800` harness with a disposable
config and cache, two panes (videos + photos), a 1600×1000 client area, continuous
35 ms scrolling, 4-second navigation/view/density/thumbnail-size/settings changes,
active-pane switching, refresh and periodic cache-resident revisits. Samples every
10 s read application RSS and every direct child worker's RSS/CPU.

| Metric | Measured |
|---|---|
| Uptime / paints | 1800.05 s / 31,474 frames (17.5 fps average with deliberate pauses) |
| Peak application RSS | 118,932 KiB (116.1 MiB) |
| Peak worker RSS (sum) | 186,560 KiB (182.2 MiB) |
| **Peak aggregate app + workers** | **289,964 KiB (283.2 MiB)** |
| Aggregate RSS after 300 s | 282.9–283.2 MiB — plateau, no upward drift |
| CPU over 1800 s (app / workers) | 3.58% / 1.72% of one core (5.30% total) |
| CPU, last 900 s (app / workers) | 3.18% / 0.02% (3.20% total; endurance scroll is continuous) |
| Application frame time p50 / p95 / p99 / max | 2.32 / 10.34 / 21.41 / 51.07 ms |
| Worker crashes / timeouts / spawn failures | 0 / 0 / 0 |
| Content submitted / decoded / cache hits | 15,150 / 2,409 / 12,741 (84.1% hit) |
| Stale / unwanted / refused submissions | 0 / 0 / 0 (workload did not outrun the scheduler) |
| Failed decodes / corrupt cache entries / stale entries | 0 / 0 / 0 |
| Cache at exit | 2,409 entries, 202.3 MiB of a 256 MiB budget |
| Queue at exit | 0 pending |

The frame-interval series includes long gaps while panes are unchanged, so its
p95 (201 ms) is not a display-latency claim. Application frame work is the measured
compositor/upload cost.

### Cold/warm and idle

| Workload | Result |
|---|---|
| 54-tile gallery, cold thumbnail cache | first thumbnail 33.2 ms, viewport complete **211.2 ms**, app RSS 57.9 MiB, aggregate 77.2 MiB |
| 54-tile gallery, warm cache | first thumbnail 23.7 ms, viewport complete **36.6 ms**, app RSS/aggregate 57.8 MiB, 54/54 cache hits |
| 35-tile gallery (medium), cold / warm | 147.6 ms / 29.4 ms viewport complete |
| 100k entries, detailed, first useful listing paint | **52.7 ms** (enumeration 30.3 ms, first window paint 13.0 ms, app RSS 73.4 MiB) |
| 100k entries, scripted scroll, app frame p50/p95/p99 | 3.29 / 4.72 / **7.29 ms** (post-corner release, 8 s, within 16.7 ms target) |
| Idle 20 s, warm cache, no overlay | 8 paints, final CPU sample **0.00%**, 0.40% average including startup, aggregate RSS 57.7 MiB |
| Cold format gallery (7 synthetic files) | viewport complete 34.9 ms, 7 decodes, 0 failures |

### Format extraction p50 (in-process media engine, 160×90, 15 runs)

| Container / codec | p50 | Notes |
|---|---|---|
| MP4/H.264 320×180 | 2.15 ms | purpose-built path |
| MKV/H.264 320×180 | 5.93 ms | generic OxideAV path |
| AVI/H.264 320×180 | 5.60 ms | Annex-B packet |
| AVI/MPEG-4 320×180 | 4.90 ms | generic path |
| AVI/MJPEG 320×180 | 1.93 ms | direct JPEG frame |
| MP4/HEVC 320×180 | 7.92 ms | generic path |
| ASF/WMV2 320×180 | 4.37 ms | indexed ASF path |
| MP4/H.264 1080p | 43.85 ms | within 100 ms target |
| MP4/HEVC 1080p | 131.92 ms | above 100 ms target |
| MP4/H.264 4K | 168.22 ms | above 100 ms target (same class as Session 01) |

The isolated worker adds IPC + one pixel copy (roughly 0.1–0.5 ms on these
thumbnail sizes); the integrated gallery numbers above include it.

### Interpretation

- The Session 01 target of <200 MiB for an integrated representative two-pane video
  browse is **missed** by this mixed 4K/HEVC/12 MP workload at 283.2 MiB aggregate.
  This is reported as a miss, not hidden by changing the target. Per-worker hard
  limits still bound the maximum; the aggregate scheduler permit remains an
  estimate (MS-108).
- 4K H.264 extraction remains above the 100 ms target (168 ms p50). HEVC 1080p is
  also above it.
- The soak exercised cold decode, warm cache reuse, settings changes, pane switches,
  refresh, continuous scrolling and multiple formats. It did not create sustained
  stale-request pressure, so the zero stale count is a property of this workload,
  not proof that abandonment never occurs.

## Priority 6 — format coverage

Added tests and committed synthetic fixtures for:

| Container / codec | Path | Test |
|---|---|---|
| MKV/H.264 | OxideAV demux + H.264 decoder | `mkv_h264_decodes` |
| MKV/HEVC | OxideAV demux + HEVC decoder | exercised in soak, no committed fixture |
| MP4/HEVC | OxideAV MP4 demux + HEVC decoder | `mp4_hevc_decodes` |
| AVI/H.264 | OxideAV AVI demux + H.264 decoder | `avi_h264_decodes` |
| AVI/MPEG-4 | OxideAV AVI demux + MPEG-4 decoder | `avi_mpeg4_decodes` |
| AVI/MJPEG | OxideAV AVI demux + `jpeg-decoder` frame path | `avi_mjpeg_decodes` |

The generic path refuses 10-bit/4:2:2/4:4:4 output explicitly. WMV3/VC-1 decoder
paths exist but have no legal fixture and are **not claimed tested**. WMV1 is an
explicit gap. Fragmented MP4, MOV, WebM/VPx and MPEG-TS remain unsupported.

`jpeg-decoder` is built without its optional Rayon feature: under the worker's
kernel limits Rayon's global pool failed to initialise (EAGAIN), which surfaced as a
contained panic on some MJPEG files. Removing the feature fixed it and removes
hidden thread pools from the decoder process.

## CI link fix

GitHub Actions failed while linking the GUI test binary because the `x11rb`
`allow-unsafe-code` feature compiled its libxcb FFI module; the runner has the runtime
library but not the development linker name (`-lxcb`). Millscale only uses the pure-Rust
`RustConnection` API, so the feature was removed. `ldd target/release/millscale` now
reports no libxcb dependency, and the workspace builds without installing native X11
development packages.

## Gates run at the end of the session

All commands below were actually run on the final working tree; outputs are the
observed results.

```text
cargo fmt --all -- --check                                              pass
cargo clippy --locked --workspace --all-targets --release -- -D warnings pass (0 warnings)
cargo test --locked --workspace --release                               pass
cargo build --locked --workspace --release --bins                       pass
cargo deny check licenses                                               pass (unused-allowance warnings only)
cargo run --locked --release -- --exit-after 3                          pass (exit 0)
```

Test totals: 22 media correctness, 14 GUI state/config/rendering, 16 content library
(14 cache + 2 worker protocol), 9 real-binary worker isolation tests. The fuzz
targets were not rerun for the new format paths in this session; MS-013 remains
partial.

After the soak, the final tree added cache identity v8, Copy Path, native-size
preview (no upscaling), scheduler-driven Properties metadata and the last menu/UI
polish. The complete test suite and the cold/warm/100k/idle runs above were rerun on
that final tree. The 30-minute soak ran **before** those edits. The final tree was then
validated by the complete test suite and the cold/warm/100k/idle runs above; a
second full soak was not run. This distinction is deliberate.

## Screenshots

Real captures in `design/ui/implementation/session-02/`:

| File | State |
|---|---|
| `01-main-dual-pane.png` | 1920-wide project listing + format gallery, active/target chips, sliders |
| `02-thumbnail-gallery.png` | Per-pane gallery controls |
| `03-command-palette.png` | Palette with ready/disabled state and shortcuts |
| `04-quick-look.png` | 1080p H.264 still with dimensions/duration/codec |
| `05-settings.png` | Preferences-style General page with safety card |
| `06-settings-appearance.png` | Appearance page with live token/type preview |
| `07-properties.png` | Read-only Properties |
| `08-four-pane-layout.png` | Four-pane workspace |
| `09-wmv1-refused.png` | WMV1 explicit unsupported reason, no corrupt image |
| `10-format-coverage.png` | Seven synthetic container/codec fixtures |
| `11-diagnostics.png` | Worker counters, aggregate RSS, cache/queue |
| `12-corner-detail.png` | Unretouched 3× pixel enlargement of dialog, focus and button corners |

Fixtures are synthetic; no personal media, paths or caches appear. Captures are
1600×1000 unless the window manager allowed the requested 1920×1080 client area
(`01` is 1920×1080, `08` is 1920×1048).

## Known problems and retained backlog

1. Named workspaces and shortcut rebinding are not implemented (MS-106).
2. Clipboard copy is not implemented (MS-107).
3. Aggregate memory is bounded per worker, not by one machine-wide hard cap
   (MS-108); the engine permit remains an estimate.
4. WMV3/VC-1 are untested; WMV1 remains unsupported.
5. No authorized real-media corpus; all evidence uses synthetic test patterns and
   generated photos. The 3,000-entry directory includes hardlinks and is a
   scheduling test, not 3,000 unique decodes.
6. Nemo comparison is not run in this session.
7. High-DPI/Wayland and accessibility review remain open.
