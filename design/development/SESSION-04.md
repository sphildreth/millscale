# Session 04 — everyday usability implementation

Date: 2026-11-28. Reference host: Fedora 45 / Linux 7.3.6 x86_64, X11
(`DISPLAY=:0`), rustc 1.100.1, cargo 1.100.1. Displays: DisplayPort-0 primary
3840×2160 at +1920+0, DisplayPort-1 1920×1080 at +0+0, HDMI-A-0 2560×1440 at
+5760+0; `Xft.dpi: 120`.

This record covers implementation, not approval of M3. Source-modifying file
operations remain disabled. Implementation commit: `c33273c` (the documentation
and evidence in this commit follow it).

## 1. Scope and result

The accepted reconciliation was implemented for the M2 read-only items:

- architectural fixes: no filesystem calls in sidebar layout/draw/hover paths;
  asynchronous cached bookmark availability; a working sort control; per-pane
  zoom; versioned config/session migration; no canonicalise/stat on navigation;
- complete bookmarks: add current/selected/dragged directories, labels, reorder,
  remove, rename, open-in-new-tab, cached unavailable state and GTK/Nemo import;
- independent sorting: field menu, adjacent direction toggle, folders-first and
  column-header behaviour, persisted per tab;
- thumbnail sizing: five editable logical presets, continuous slider,
  `Ctrl+wheel`, keyboard step/reset, exact per-tab persistence and scale-aware
  physical requests;
- X11 window placement: versioned record, observed state/geometry, monitor
  identity, restore/primary/manager, off-screen clamping and maximize/fullscreen
  preservation;
- clipboard: full path, filename, parent path and current directory, with
  multi-selection preserved across refresh;
- Open in Terminal: detection/override, argv-safe working directory and worker
  launch;
- UI quality: the dead sort chip now opens a menu, the direction button works,
  check states and tooltips are visible, and Settings has separate
  Thumbnails/Desktop categories with working preset/terminal prompts.

Deliberately out of scope and still unavailable: rename, copy/move to pane, new
folder, trash/permanent delete, paste, undo/redo, archives, trash UI, network
connection/discovery, external drag-and-drop, native Wayland and full UI HiDPI
scaling.

## 2. Architectural fixes

- `App::sidebar_layout` now reads a cached `bookmark_avail` vector. Bookmark
  availability is resolved by a dedicated bounded aux worker (`Work::probe_bookmarks`)
  and delivered as `Msg::Bookmarks`; the UI thread never stats a bookmark during
  draw, hover, hit-testing, session restore or path validation.
- One probe is queued at a time; a dead network path occupies a worker, not the
  event loop. A second aux worker handles terminal launch and bookmark import so a
  stuck probe cannot block those actions.
- `Ctrl+D` is add-only now; removal has its own command/menu. Bookmark operations
  are pure list/meta edits and never touch the target directory.
- `sort_by` (field + direction cycle) was replaced by `set_sort_field`,
  `sort_header` (column click/reverse), `toggle_sort_direction` and
  `toggle_folders_first`.
- `zoom_thumbs` acts only on the active tab. `apply_live_settings` no longer
  overwrites every tab's thumbnail size.
- Navigation (`Ctrl+L`, Up, Enter on a directory) no longer calls
  `canonicalize`/`is_dir` on the UI thread; the scan worker reports errors.
- Session restore no longer stats saved paths; a stale network tab is restored and
  the scan error is shown in-pane.
- Config version 3 and session version 3 are implemented. Session parsing is
  line-tolerant; a declared newer version is rejected as a whole. Config version
  1/2 and session version 2 load with safe defaults.
- `window` is a separate versioned record; corrupt/newer records fall back without
  disturbing config or session.

## 3. Implementation evidence

### Automated gates

```text
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --release -- -D warnings
cargo test --locked --workspace --release
→ 110 passed, 0 failed
  (16 content unit, 63 GUI unit, 9 worker-isolation, 22 media correctness)
cargo build --locked --workspace --release --bins
→ success
```

New tests include: config version 2 → labelled bookmark migration; unescaped label
labels; newer/missing/malformed config; session v2 tolerance and newer-version
rejection; bookmark add/dedupe/order/move/remove; multi-selection survival across
refresh; 4×2×2 sort/folders-first metadata matrix; 100,000-entry synthetic sort;
continuous physical-request scaling; window geometry/state/monitor-removal;
terminal cwd/argv; GTK bookmark parsing; clipboard text escaping.

### Scripted GUI evidence

All runs used generated `/tmp` fixtures. Commands and observed results:

```text
XDG_CONFIG_HOME=/tmp/ms-cfg2 millscale --no-session --left /tmp/ms-fixture \
  --right /tmp/ms-fixture --select-all --copy-kind full --exit-after 5
xclip -selection clipboard -o
→ newline-separated selected absolute paths, including a path with spaces

--copy-kind filename/parent/directory
→ bare names / deduplicated parents / active directory

config terminal=/tmp/ms-fake-terminal; --open-terminal
/tmp/ms-terminal-cwd
→ /tmp/ms-fixture/alpha   (safe cwd, no shell)

--import-bookmarks with a GTK bookmarks file
config:
  bookmark = Alpha%20Folder /tmp/ms-fixture/alpha
  bookmark = Beta /tmp/ms-fixture/beta

--bookmark-rename 1="Renamed B" → bookmark = Renamed%20B ...
--bookmark-move 0:2              → order changed and saved
--bookmark-remove 0              → entry removed, directories unchanged
--bookmark-add (cwd=album)       → bookmark added without modifying album
--bookmark-open-tab 0            → session gained a tab at that bookmark
```

Window placement was exercised on the three-monitor host:

- first launch centred a 1200×800 window on primary at 3240,712 and saved
  `monitor DisplayPort-0`;
- restart restored the observed position (y moved to 744 by the window manager,
  which was saved rather than the requested value);
- a synthetic record at `9000,-500`, 3000×2000 on `Ghost-9` was recovered to
  2340,112 on DisplayPort-0 with the size preserved;
- `window_placement = primary` moved a record from DisplayPort-1 onto
  DisplayPort-0;
- `_NET_WM_STATE_MAXIMIZED_HORZ/VERT` was observed with `xprop` while the normal
  geometry remained saved.

Captures (synthetic fixtures, no personal data):

- `design/ui/implementation/session-04/sort-menu.png`
- `design/ui/implementation/session-04/thumbnail-presets-settings.png`
- `design/ui/implementation/session-04/four-pane-independent.png` (3840×2160,
  four different sort/folders/thumbnail-box states)

### Measurements

`design/PERFORMANCE.md` contains the full table. Key measured values:

| Workload | Result |
|---|---|
| 4K, 48 JPEGs, 500×375 active box, cold | viewport 455.8 ms; decode p50 7.39 ms; app 154.6 MiB; aggregate 339.1 MiB; frame p50 80.65 ms |
| 4K warm | 59/59 cache hits; viewport 292.3 ms; app/aggregate 149.4 MiB; frame p50 80.54 ms |
| 100k detailed, sort=size | enumeration 48.47 ms; first listing paint 158.21 ms; app 124.7 MiB; pending 0 |
| 10 s idle | final CPU 0.00%; average 0.99% incl. startup; app 106.0 MiB |
| 20 s endurance | 48 decodes, 0 failures, 0 worker crashes/timeouts; peak app 130.8 MiB, aggregate 148.6 MiB |

The 4K frame time is a **miss** for interactive latency under the current software
renderer and is reported, not hidden. Aggregate memory remains above the <200 MiB
target; MS-108 is still open. No Nemo comparison was run.

## 4. Limitations and follow-up

- External drag-and-drop from other applications is not implemented. Internal
  listing→bookmarks drag and bookmark reordering are implemented; their data
  operations are automated, but real pointer automation was not available on this
  host, so the gesture path itself is manual-only evidence.
- Full UI HiDPI/fractional scaling and Wayland positioning remain MS-203. Only
  thumbnail decode requests use `Xft.dpi`/the explicit scale setting.
- The terminal starts the system-configured shell that the terminal itself uses;
  Millscale passes the working directory as process state and never constructs a
  shell string.
- Bookmark availability is a best-effort cached probe; a very slow mount may show a
  stale "available" state until the probe completes.
- Newline-separated path text is ambiguous for filenames containing newlines; this
  is documented. Invalid UTF-8 is represented as `\xNN`.
- File operations, archives, trash and network connection management remain M3/M4
  and were not enabled. No fake controls or success claims were added.
- `cargo deny check` runs but fails on pre-existing advisories/bans (`ttf-parser`
  unmaintained via `fontdue`; the oxideav family is also flagged). `licenses` and
  `sources` pass. This session adds no new crate (only the existing `x11rb` RandR
  feature), so the failure is recorded as a baseline dependency issue, not hidden.
  Archive dependency audit remains part of MS-204.

## 5. Changed areas

Core: `crates/millscale-gui/src/{app,config,model,theme,render,work,x11}.rs`, new
`window.rs` and `terminal.rs`, `Cargo.toml` (`x11rb` randr feature).
User docs: `README.md`, `docs/{getting-started,configuration,keyboard-shortcuts,
installation,workspaces,troubleshooting}.md`.
Engineering docs: `design/{PERFORMANCE,ROADMAP,IMPLEMENTATION,SPEC,
REQUIREMENTS-RECONCILIATION}.md`, ADR 0008/0011 status and the ADR index,
`design/ui/{UX-SPEC,DESIGN-SYSTEM}.md`, this record and the capture README.
