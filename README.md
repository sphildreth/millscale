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
  <a href="docs/installation.md"><img src="https://img.shields.io/badge/platform-Linux%20X11-lightgrey.svg" alt="Platform: Linux X11"></a>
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

M0–M2 are closed for the supported format matrix. M3 core file operations,
Trash, archive compression/extraction and mounted-network browsing are now
implemented; remaining M3/M4 work is Wayland, packaging, external drag-and-drop
and desktop change notifications. Browsing, previews, thumbnails, selection, panes,
tabs, bookmarks, independent sorting, continuous thumbnail sizing, URI and path
clipboard commands, window placement, terminal launch and the
keyboard/customization system are enabled. M3 write operations were explicitly
approved and are implemented with confirmations, conflict decisions, background
progress and cancellation.

## Features

- **Multi-pane workspace.** Two panes by default, with single, stacked, three-pane
  and four-pane layouts; draggable dividers, per-pane tabs, history, independent
  sort field/direction/folders-first, view, filter, path entry, hidden files and a
  Places/Bookmarks/Devices sidebar.
- **File management.** Rename, new folder, copy/move between panes or by drag,
  clipboard cut/copy/paste, recoverable Trash, permanent delete, conflict
  decisions, progress/cancel and reversible rename/move/trash where safe.
- **Archives.** ZIP, TAR and tar.gz creation/extraction plus tar.zst, with
  traversal/symlink/size guards and atomic extraction.
- **Mounted network storage.** Network sidebar for SMB/CIFS, NFS, SSHFS, rclone
  and GVFS mounts; no credentials are stored by Millscale.
- **Managed bookmarks.** Labels, reorder, remove, add selected folders, open in a
  new tab, drag-and-drop ordering, GTK/Nemo import and cached availability for
  disconnected or unmounted targets. Bookmark edits never modify the folder.
- **Native media.** Detailed lists and thumbnail galleries with real image and
  video stills, duration badges, bounded prefetch, five editable presets from
  Small to XXL, continuous per-pane zoom (slider, `Ctrl+wheel`, keyboard),
  scale-aware decode requests and a self-healing persistent cache.
- **Preview without launching.** Quick Look (`Space`) and native viewer (`F3`)
  render Markdown (including offline Mermaid diagrams), JSON tree/pretty/raw,
  JSONL, highlighted source and bounded plain text, with exact-source copy.
  A read-only Properties dialog is available on `Ctrl+I`.
- **Six semantic themes.** Graphite, Light, Midnight Commander Classic,
  Breeze-inspired Dark, Commander Classic and Nordic, switchable live in Settings
  and persisted in `config`.
- **One command system.** Keyboard, F-key strip, menus, context menu and command
  palette (`Ctrl+K`) share one registry, with Millscale, Classic Commander, Linux
  Desktop and Custom profiles, editable bindings, conflict resolution and
  import/export.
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
- **Built for containment and measurement.** Decoder workers run with kernel
  limits, deadlines, crash/hang recovery and no orphan processes. The cache
  validates ownership, headers and CRCs before allocating or deleting.
  Diagnostics report app and aggregate worker memory separately, with no idle
  rendering or background indexing.

## Quick start

Requirements: Linux x86_64, an X11 session (XWayland may work but is not verified),
a current stable Rust toolchain, and a system TTF sans font (DejaVu, Liberation,
Noto or FreeSans; Inter and Open Sans are also accepted). No FFmpeg is needed at
runtime.

```bash
git clone https://github.com/sphildreth/millscale.git
cd millscale
cargo run --release
```

The first launch opens the current directory on the left and `$HOME` on the right.
Later launches restore the previous session when Start location is **Last session**
and **Restore session** is enabled (both defaults).

Useful first commands:

```bash
cargo run --release -- --left ~/Pictures --right ~/Videos --mode thumbs
cargo run --release -- --left /path/to/media --no-session
```

`--help` lists every user-facing option. `--no-cache` disables the persistent thumbnail cache;
the cache is a Millscale-owned XDG directory and is safe to leave enabled. There
are no published packages or releases yet; build from source.

## Status and limits

- File operations are enabled with confirmation and conflict handling. Trash is
  freedesktop-based for the home filesystem and per-mount `.Trash-uid` roots;
  network filesystems that cannot provide a usable Trash require explicit
  permanent-deletion approval.
- Remaining daily-driver gaps: native Wayland, external drag-and-drop from other
  applications, live change notifications and tested distribution packaging.
- X11 only in this build; native Wayland is a later milestone. The UI itself does
  not yet auto-scale for HiDPI; thumbnail decode requests honour `Xft.dpi` or an
  explicit display-scale setting. Windows and macOS are not supported.
- Supported media: JPEG, PNG, WebP, GIF, BMP and TIFF images; MP4/H.264,
  MP4/HEVC, MKV/H.264, MKV/HEVC, AVI/H.264, AVI/MPEG-4, AVI/MJPEG and ASF/WMV2
  video thumbnails. WMV1 is explicitly refused; WMV3/VC-1 are untested;
  fragmented MP4, MOV, WebM and MPEG-TS are not supported. See
  [supported formats](docs/supported-formats.md) for codec, colour and decoder
  containment details.
- There is no video playback, audio decode, timeline scrubber or transcoding.
- Archive browsing without extraction is not yet provided. Archives are created
  and extracted natively; WMV1 remains unsupported and WMV3/VC-1 unverified.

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
| [Getting started](docs/getting-started.md) | First session, panes, navigation |
| [File operations](docs/file-operations.md) | Copy/move/rename, conflicts, Trash, archives, network mounts |
| [Configuration](docs/configuration.md) | XDG files, settings, cache |
| [Keyboard shortcuts](docs/keyboard-shortcuts.md) | Profiles, defaults, customization, panes |
| [Workspaces](docs/workspaces.md) | Session restore and layout presets |
| [Supported formats](docs/supported-formats.md) | Media support and limitations |
| [Troubleshooting](docs/troubleshooting.md) | Common failures and diagnostics |

**Engineering and project records**

- [Design system](design/ui/DESIGN-SYSTEM.md), [UX specification](design/ui/UX-SPEC.md)
  and the [screenshot capture index](design/ui/implementation/README.md)
- [Keyboard architecture](design/keyboard.md), [product requirements](design/PRD.md),
  [technical specification](design/SPEC.md) and [ADRs](design/adr/README.md)
- [Implementation plan](design/IMPLEMENTATION.md), [roadmap](design/ROADMAP.md) and
  [performance contract](design/PERFORMANCE.md)
- [Daily-driver requirements reconciliation](design/REQUIREMENTS-RECONCILIATION.md)
  (gap analysis, proposed backlog and open decisions; no implementation)
- [Session 03 record](design/development/SESSION-03.md),
  [Session 02](design/development/SESSION-02.md) and
  [Session 01](design/development/SESSION-01.md)
- [Third-party notices](THIRD_PARTY.md) and [AGENTS.md](AGENTS.md)

Repository convention: `docs/` is user-facing documentation; `design/` holds
requirements, specifications, ADRs, design references, performance evidence and
development records.

## Development

```bash
./scripts/check.sh          # fmt, clippy -D warnings, locked tests and build
```

The script does not need network access once dependencies are locked and cached.
Media correctness tests are deterministic and require no FFmpeg. Fuzz targets live
in `fuzz/` (`cargo +nightly fuzz run asf` etc.) and are not part of the default
gate. CI runs the same script on Ubuntu 24.04.

| Crate | Role |
|---|---|
| `millscale-gui` | X11 shell, pane model, renderer, command registry and app state |
| `millscale-content` | Thumbnail engine, cache and isolated decoder workers |
| `millscale-media` | Pure-Rust image and video decoders with synthetic fixtures |
| `millscale-io` | Allocation-free directory enumeration, `statx` metadata and copy primitives |
| `millscale-index` | Fast name folding, sorting and viewport lookup |
| `millscale-sys` | Raw syscall and process boundary |
| `millscale-bench` | Benchmark and fixture tooling |

See [CONTRIBUTING.md](CONTRIBUTING.md) for the contribution workflow and
[SECURITY.md](SECURITY.md) for private vulnerability reporting. No supported
stable release exists yet.

## License

MIT. See [LICENSE](LICENSE) and [third-party notices](THIRD_PARTY.md).
