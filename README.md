<p align="center">
  <img src="assets/icons/svg/millscale-06-app-orange.svg" alt="Millscale app icon" width="96">
</p>

<h1 align="center">Millscale</h1>

<p align="center">
  <strong>Engineered for speed. Designed to just work.</strong><br>
  A Linux-first, Rust-native multi-pane file manager with a native image and video
  thumbnail engine — no webview, JavaScript runtime, FFmpeg runtime, desktop
  thumbnail service or thumbnailer plugins.
</p>

<p align="center">
  <a href="https://github.com/sphildreth/millscale/actions/workflows/ci.yml"><img src="https://github.com/sphildreth/millscale/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI build status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT license"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/rust-2024%20edition-orange.svg" alt="Rust 2024 edition"></a>
  <a href="docs/installation.md"><img src="https://img.shields.io/badge/platform-Linux%20X11%20%7C%20Wayland-lightgrey.svg" alt="Platform: Linux X11 and Wayland"></a>
  <a href="design/ROADMAP.md"><img src="https://img.shields.io/badge/status-file--manager%20alpha-orange.svg" alt="Status: file-manager alpha"></a>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#status-and-limits">Status and limits</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#development">Development</a>
</p>

<p align="center">
  <img src="design/ui/implementation/readme/demo.gif" alt="Millscale showing an image gallery, a video listing, Quick Look, the command palette and a four-pane layout" width="1000">
</p>

<p align="center"><sub>Actual Millscale 0.0.1 captures on X11 using synthetic fixtures; no personal media or real home paths are shown.</sub></p>

## Overview

Millscale combines classic commander keyboard productivity with a mouse-friendly
multi-pane shell. It browses local directories, renders real image and video
thumbnails in-process, previews files natively, and keeps pane state independent.
The media path is pure Rust: decoders run in isolated worker processes, thumbnails
are cached under an application-owned XDG directory, and no FFmpeg or desktop
thumbnailer is used at runtime.

The supported media matrix, core file operations, Trash, archive
compression/extraction, mounted-network browsing, native X11/Wayland backends,
external file drag-and-drop, live change notifications, text/Markdown/JSON
viewers and seven semantic themes are implemented. Browsing, previews, thumbnails,
selection, panes, tabs, bookmarks, independent sorting, continuous thumbnail
sizing, URI and path clipboard commands, window placement, terminal launch and the
keyboard/customization system are enabled. File operations are conflict-aware,
background and cancellable; the extra confirmation dialog is opt-in. Release
qualification evidence and remaining gaps are tracked in
`design/development/ACCEPTANCE-MATRIX.md`.

## Features

- **Multi-pane workspace.** Two panes by default, with single, stacked, three-pane
  and four-pane layouts; draggable dividers, per-pane tabs, history, independent
  sort field/direction/folders-first, view, filter, path entry, hidden files and a
  Places/Bookmarks/Devices sidebar.
- **File management.** Rename, batch rename with a live pattern preview, new
  folder, copy/move between panes or by drag,
  clipboard cut/copy/paste, recoverable Trash, permanent delete, conflict
  decisions, progress/cancel, operation-scoped undo and redo for
  rename/move/Trash/new-folder, and reversible rename/move/trash where safe.
- **Desktop file-manager locations.** `recent://`, `computer://`, `network://`
  and a browseable `trash://` tab share sorting, filtering, selection and
  previews; remote GVFS/device launches mount on a worker and open the local
  mount. The Trash tab supports restore, restore-to, permanent delete and Empty
  Trash with the existing deletion policy.
- **Archives.** ZIP, TAR and tar.gz creation/extraction plus tar.zst and bzip2
  extraction, with traversal/symlink/size guards and atomic extraction. A
  read-only archive browser navigates folders, previews bounded text/images and
  extracts only the selected entries; `.tar.bz2` is browsable and a plain `.bz2`
  decompresses through **Extract archive**.
- **Mounted network storage.** Network sidebar for SMB/CIFS, NFS, SSHFS, rclone
  and GVFS mounts; no credentials are stored by Millscale.
- **Managed bookmarks.** Labels, reorder, remove, add selected folders, open in a
  new tab, drag-and-drop ordering, GTK/Nemo import and cached availability for
  disconnected or unmounted targets. Bookmark edits never modify the folder.
- **Native media.** Detailed lists and thumbnail galleries with real image and
  video stills, duration badges, bounded prefetch, five editable presets from
  Small to XXL, continuous per-pane zoom (slider, `Ctrl+wheel`, keyboard),
  scale-aware decode requests and a self-healing persistent cache.
- **On-demand search.** `Ctrl+Shift+F` opens simple and advanced find: match files
  and folders by name, glob or path, or search inside file contents, with type,
  size, hidden-file and cross-filesystem options. A cancellable bounded worker
  streams results while the interface stays responsive; no index, daemon or
  external `find`/`rg` process is involved.
- **Preview without launching.** Quick Look (`Space`) and native viewer (`F3`)
  render Markdown (including offline Mermaid diagrams), JSON tree/pretty/raw,
  JSONL, highlighted source and bounded plain text, with exact-source copy.
  A read-only Properties dialog is available on `Ctrl+I`.
- **Seven semantic themes.** Graphite, Light, Midnight Commander Classic,
  Breeze-inspired Dark, Commander Classic, Nordic and High Contrast, switchable
  live in Settings and persisted in `config`. High Contrast is selected
  automatically when the desktop reports a high-contrast theme, or explicitly
  with `contrast = high`.
- **One command system.** Keyboard, F-key strip, menus, context menu and command
  palette (`Ctrl+K`) share one registry, with Millscale, Classic Commander, Linux
  Desktop and Custom profiles, editable bindings, conflict resolution and
  import/export.
- **Custom Open With choices.** Pin an installed application to a file type or
  add a named, shell-free command that receives the selected files. A manager
  keeps these Millscale-local choices editable without changing desktop menus,
  system defaults or installed applications.
- **Clipboard, terminal and destinations.** Native X11 file clipboard copy/cut
  (`text/uri-list`, GNOME and KDE markers), full path/filename/parent/current
  directory text commands, argv-safe Open in Terminal, explicit
  `ACTIVE` / `TARGET →` / `SET TARGET` pane semantics, reading-order pane traversal,
  workspace swapping and destination-directory synchronization.
- **Configurable mouse navigation.** X11 side buttons 8/9 navigate back/forward
  by default; Settings → Desktop captures any side button number.
- **Persistent window placement and workspaces.** Monitor identity, position, size
  and maximized/fullscreen state are restored, with off-screen clamping and
  explicit restore/primary/manager policies. Named workspaces save/restore/rename/
  delete the same pane/tab/view state without touching files.
- **Bounded workers.** A configurable aggregate address-space ceiling is divided
  across decoder workers and enforced with per-process `RLIMIT_AS`, in addition to
  the shared scheduler estimates.
- **About and attribution.** **Help → About Millscale** shows the approved logo
  and tagline, package-derived version, MIT license and copyright, GitHub and
  license links, and a generated **Built with Rust** list of direct (38) or
  resolved (251) third-party runtime crates with exact versions and SPDX
  expressions. **Copy Info** copies a privacy-safe diagnostic summary; the crate
  list scrolls independently and respects every theme and UI scale.
- **Built for containment and measurement.** Decoder workers run with kernel
  limits, deadlines, crash/hang recovery and no orphan processes. The cache
  validates ownership, headers and CRCs before allocating or deleting.
  Diagnostics report app and aggregate worker memory separately, with no idle
  rendering or background indexing.

## Quick start

Requirements: Linux x86_64, a native X11 or Wayland session, a current stable
Rust toolchain, and a system TTF sans font (DejaVu, Liberation, Noto or FreeSans;
Inter and Open Sans are also accepted). No FFmpeg or desktop thumbnailer is
needed at runtime.

```bash
git clone https://github.com/sphildreth/millscale.git
cd millscale
cargo run --release
```

Local RPM and DEB packages can be produced with `scripts/repro-rpm.sh` and
`scripts/build-deb.sh`; installation is documented in
[docs/installation.md](docs/installation.md). The latest unsigned x86_64 release
is [2026.12.16](https://github.com/sphildreth/millscale/releases/tag/v2026.12.16);
no signed repository or registry package is published yet.

The first launch opens the current directory on the left and `$HOME` on the right.
Later launches restore the previous session when Start location is **Last session**
and **Restore session** is enabled (both defaults).

Useful first commands:

```bash
cargo run --release -- --left ~/Pictures --right ~/Videos --mode thumbs
cargo run --release -- --left /path/to/media --no-session
```

`--help` lists every user-facing option. `--no-cache` disables the persistent thumbnail cache;
the cache is a Millscale-owned XDG directory and is safe to leave enabled. The
latest tagged release is `v2026.12.16`; no signed package repository is published
yet, so build from source or use the unsigned release assets.

## Status and limits

- File operations are enabled with optional confirmation and conflict handling.
  Trash is freedesktop-based for the home filesystem and per-mount `.Trash-uid`
  roots; network filesystems that cannot provide a usable Trash require explicit
  permanent-deletion approval.
- Native X11 and native Wayland (xdg-shell/wl_shm) are implemented; Wayland
  supports integer and fractional `--ui-scale` rendering through `wp_viewporter`,
  clipboard and compositor-mediated file drag-and-drop. XWayland is not used
  when a Wayland session is detected. Windows and macOS are not supported.
- Release-candidate limitations: target-side Move is intentionally disabled
  (copy-only target on X11 and Wayland), viewer selection is line-granular, Markdown covers
  the core subset rather than every GFM construct, JSON trees are fully expanded,
  and forced-colours/high-contrast integration is untested. ARM64 binaries and
  COPR/AUR/crates.io publication remain external. The GitHub release is unsigned
  and independent security signoff remains pending.
- HiDPI: X11 honours `Xft.dpi` or `--ui-scale`; Wayland honours the compositor
  integer scale, `--ui-scale`, `wp_viewporter` destinations and
  `wp_fractional_scale_v1` when advertised. Fonts, thumbnails, hitboxes and
  dialogs are scale-aware.
- Supported media: JPEG, PNG, WebP, GIF, BMP and TIFF images; MP4/H.264,
  MP4/HEVC, MKV/H.264, MKV/HEVC, AVI/H.264, AVI/MPEG-4, AVI/MJPEG, ASF/WMV2,
  ASF/WMV1, WMV3 and VC-1 keyframe thumbnails inside the tested matrix. WMV3/VC-1
  B-frames, interlaced and additional profiles remain outside it; fragmented MP4,
  MOV, WebM and MPEG-TS are not supported. See
  [supported formats](docs/supported-formats.md) for codec, colour and decoder
  containment details.
- Search is on demand: no persistent index, regular expressions, archive/Trash
  contents or symlink traversal. It is capped at 5,000 results, 2,000,000 visited
  entries, 60 seconds and 64 directory levels, and stays on the starting
  filesystem unless **Stay on this filesystem** is turned off. ASCII case folding
  only; non-ASCII matches are case-sensitive. See [Search](docs/search.md).
- There is no video playback, audio decode, timeline scrubber or transcoding.
- Archive browsing is read-only: folders and entries can be listed, previewed
  and selectively extracted, but not edited, renamed, deleted or created inside
  an archive. Listing is capped at 10,000 entries; preview is capped at 8 MiB /
  8,000,000 pixels; nested archives are not opened. Archives are created and
  extracted natively through the fuzzed `millscale-archive` crate. Bzip2 is
  extraction/read-only: `.tar.bz2` is browsable and a plain `.bz2` decompresses
  to its stripped filename through **Extract archive**; bzip2 creation is not
  offered.
- Outgoing drag-and-drop negotiates **Copy and Move** on both X11 (hold Shift;
  Ctrl forces Copy) and Wayland. When a destination accepts **Move** and reports
  a successful finished drop, Millscale moves its own originals to Trash rather
  than deleting them, because the trigger is a drag gesture rather than an
  explicit delete. True `mv` semantics are opt-in through
  **Settings → Desktop → Drag-out move**. Copy, failed/cancelled drops and
  timeouts leave the originals untouched. Incoming drags are always treated as
  copies; dropping into Millscale never removes the source's files.

## Screenshots

<p align="center">
  <img src="design/ui/implementation/readme/millscale-four-pane.png" alt="Four-pane Millscale layout with an image gallery, a video listing, project files and user documentation" width="1000">
</p>

<p align="center"><sub>Static still from the same capture set. More:
<a href="design/ui/implementation/readme/millscale-main.png">main window</a> ·
<a href="design/ui/implementation/readme/millscale-quick-look.png">Quick Look</a> ·
<a href="design/ui/implementation/readme/millscale-command-palette.png">command palette</a>.</sub></p>

## Documentation

**User guide**

| Document | Purpose |
|---|---|
| [Installation](docs/installation.md) | Build, run and desktop setup |
| [Desktop integration](docs/desktop-integration.md) | Default file manager, launch contract, FileManager1 |
| [Getting started](docs/getting-started.md) | First session, panes, navigation |
| [File operations](docs/file-operations.md) | Copy/move/rename, conflicts, Trash, archives, network mounts |
| [Search](docs/search.md) | Simple and advanced find, content search, limits |
| [Archives](docs/archives.md) | Browse, preview and selectively extract archives |
| [Configuration](docs/configuration.md) | XDG files, settings, cache |
| [Keyboard shortcuts](docs/keyboard-shortcuts.md) | Profiles, defaults, customization, panes |
| [Workspaces](docs/workspaces.md) | Session restore and layout presets |
| [Supported formats](docs/supported-formats.md) | Media support and limitations |
| [Troubleshooting](docs/troubleshooting.md) | Common failures and diagnostics |
| [Changelog](CHANGELOG.md) | Product release notes and calendar-version policy |

**Engineering and project records**

- [Design system](design/ui/DESIGN-SYSTEM.md), [UX specification](design/ui/UX-SPEC.md)
  and the [screenshot capture index](design/ui/implementation/README.md)
- [About dialog and dependency attribution](design/ABOUT.md) and the
  [Session 10 implementation record](design/development/SESSION-10.md)
- [Keyboard architecture](design/keyboard.md), [product requirements](design/PRD.md),
  [technical specification](design/SPEC.md) and the
  [ADR policy and index](design/adr/README.md) with its
  [mandatory template](design/adr/0000-template.md)
- [Implementation plan](design/IMPLEMENTATION.md), [roadmap](design/ROADMAP.md) and
  [performance contract](design/PERFORMANCE.md)
- [Daily-driver requirements reconciliation](design/REQUIREMENTS-RECONCILIATION.md)
  (gap analysis, proposed backlog and open decisions; no implementation)
- [Session 15 record](design/development/SESSION-15.md),
  [Session 14 record](design/development/SESSION-14.md),
  [Session 03 record](design/development/SESSION-03.md),
  [Session 02](design/development/SESSION-02.md) and
  [Session 01](design/development/SESSION-01.md)
- [Third-party notices](THIRD_PARTY.md) and [AGENTS.md](AGENTS.md)

Repository convention: `docs/` is user-facing documentation; `design/` holds
requirements, specifications, ADRs, design references, performance evidence and
development records.

## Development

```bash
python3 -m pip install -r requirements-dev.txt  # optional: rich progress bars
python3 scripts/do-precheck.py                  # pre-commit gate, rich progress on a TTY
./scripts/check.sh                              # plain CI-equivalent wrapper
```

`do-precheck.py` runs the toolchain, ADR, dependency-metadata, format, clippy,
locked-test, release-build, shell-syntax, credential-scan and whitespace gates.
It stops at the first failure and prints the failing command's output.
`check.sh` delegates to the same runner in plain CI mode, so local and CI gate
lists cannot drift. The script does not need network access once dependencies
are locked and cached. Media correctness tests are deterministic and require no
FFmpeg. Fuzz targets live in `fuzz/` (`cargo +nightly fuzz run asf` etc.) and
are not part of the default gate. CI runs the same gate on Ubuntu 24.04.

| Crate | Role |
|---|---|
| `millscale-gui` | X11 and Wayland shell, pane model, renderer, command registry and app state |
| `millscale-content` | Thumbnail engine, cache and isolated decoder workers |
| `millscale-media` | Pure-Rust image and video decoders with synthetic fixtures |
| `millscale-io` | Allocation-free directory enumeration, `statx` metadata and copy primitives |
| `millscale-index` | Fast name folding, sorting and viewport lookup |
| `millscale-sys` | Raw syscall and process boundary |
| `millscale-bench` | Benchmark and fixture tooling |
| `millscale-gui-lib` | Testable library mirror of the GUI for headless event/paint tests |

See [CONTRIBUTING.md](CONTRIBUTING.md) for the contribution workflow and
[SECURITY.md](SECURITY.md) for private vulnerability reporting. The latest tagged
release is an alpha release candidate; no stable release or signed package
channel exists yet.

## License

MIT. See [LICENSE](LICENSE) and [third-party notices](THIRD_PARTY.md).
