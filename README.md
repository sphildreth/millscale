# Millscale

**Engineered for speed. Designed to just work.**

Millscale is a Linux-first, Rust-native multi-pane file manager with a native
image/video thumbnail engine. It combines classic commander keyboard productivity
with a mouse-friendly multi-pane shell: no webview, no JavaScript runtime,
no FFmpeg runtime, no desktop thumbnail service and no thumbnailer plugins.

> **Status: polished read-only alpha (0.0.1, Session 03).** Browsing, previews,
> thumbnail generation, selection, panes, tabs, URI clipboard copy/cut and the
> full keyboard/customization system are enabled. Rename, copy/move to pane,
> new folder, trash, permanent delete, paste and undo/redo are deliberately
> unavailable; their commands are visibly disabled with a reason. M3 (safe file
> operations) needs explicit maintainer approval before they are enabled.

![Millscale main window](design/ui/implementation/session-03/10-fkey-default.png)

More keyboard evidence: [help dialog](design/ui/implementation/session-03/01-keyboard-help.png),
[Keyboard Shortcuts settings](design/ui/implementation/session-03/04-settings-keyboard.png),
[profile selector](design/ui/implementation/session-03/05-profile-selector.png),
[shortcut conflict](design/ui/implementation/session-03/07-shortcut-conflict.png).

## Run it

Requirements: Linux x86_64 with an X11 session (XWayland may work but is not
verified), a current stable Rust toolchain, and a system TTF font (DejaVu/Liberation/
Noto are searched automatically). No FFmpeg is needed at runtime.

```bash
cargo run --release
```

The first launch opens the current directory on the left and `$HOME` on the right.
Subsequent launches restore the previous session unless disabled in Settings.

Useful first commands:

```bash
cargo run --release -- --left ~/Pictures --right ~/Videos --mode thumbs
cargo run --release -- --left /path/to/media --no-session
```

`--help` lists every option. `--no-cache` disables the persistent thumbnail cache;
the cache is a Millscale-owned XDG directory and is safe to leave enabled.

## What works

- Two panes by default; single, stacked, three-pane and four-pane layouts with
  draggable dividers. Tabs, independent history, independent sort/filter/mode.
- Detailed list and native thumbnail gallery per pane, with a per-pane list/grid
  selector and thumbnail-size slider, real image and video thumbnails, duration
  badges, all-column resizing and bounded prefetch.
- Quick Look (`Space`), native viewer (`F3`), bounded text previews, and a
  read-only Properties dialog (`Ctrl+I`).
- Filter (`Ctrl+F`), path entry (`Ctrl+L`), hidden files (`Ctrl+H`), bookmarks,
  Places/Devices sidebar, workspace/session restore and persisted settings.
- One command registry behind the keyboard, F-key strip, menus, context menu and
  command palette (`Ctrl+K`), with Millscale, Classic Commander and Linux Desktop
  keyboard profiles, searchable categorized shortcut help (`F1`), editable
  bindings, conflict resolution, import/export and honest disabled states.
- Native X11 file clipboard copy/cut (`text/uri-list`, GNOME and KDE markers),
  text path copy, and pane-to-pane commands that stay independent of the clipboard.
- Deterministic multi-pane destinations with textual `ACTIVE` / `TARGET →` /
  `SET TARGET` chips, reading-order Tab traversal, pane-workspace swapping and
  destination-directory synchronization.
- Application-owned, self-healing thumbnail cache with ownership checks, atomic
  writes, bounded reads, codec/duration identity and no recursive deletion of
  arbitrary directories.
- OS-isolated decoder workers with kernel limits, deadlines, crash/hang recovery
  and no orphan processes; aggregate app + worker memory is reported separately.
- Measured diagnostics (status-bar chip or the command palette; assignable in
  Settings) with no idle rendering or background indexing.

Supported media (see [docs/supported-formats.md](docs/supported-formats.md)):
JPEG/PNG/WebP/GIF/BMP/TIFF images; MP4/H.264, MP4/HEVC, MKV/H.264, MKV/HEVC,
AVI/H.264, AVI/MPEG-4, AVI/MJPEG and ASF/WMV2 video thumbnails. WMV1 is explicitly
refused; WMV3/VC-1 are untested; fragmented MP4, MOV and WebM are not supported.

## Start here

| Document | Purpose |
|---|---|
| [Installation](docs/installation.md) | Build, run and desktop setup |
| [Getting started](docs/getting-started.md) | First session, panes, navigation |
| [Configuration](docs/configuration.md) | XDG files, settings, cache |
| [Keyboard shortcuts](docs/keyboard-shortcuts.md) | Profiles, defaults, customization, panes |
| [Workspaces](docs/workspaces.md) | Session restore and layout presets |
| [Supported formats](docs/supported-formats.md) | Media support and limitations |
| [Troubleshooting](docs/troubleshooting.md) | Common failures and diagnostics |
| [Design system](design/ui/DESIGN-SYSTEM.md) | Palette, metrics, icons, states |
| [UX specification](design/ui/UX-SPEC.md) | Shell behaviour and interaction contract |
| [Keyboard architecture](design/keyboard.md) | Command registry, resolution, profiles, clipboard, panes |
| [Product requirements](design/PRD.md) | What Millscale should become |
| [Technical specification](design/SPEC.md) | Architecture and safety invariants |
| [Implementation plan](design/IMPLEMENTATION.md) | Remaining milestones |
| [Roadmap](design/ROADMAP.md) | Version milestones and backlog |
| [Performance](design/PERFORMANCE.md) | Targets and measurement protocol |
| [ADRs](design/adr/README.md) | Foundational decisions |
| [Session 03 record](design/development/SESSION-03.md) | Keyboard overhaul evidence and limitations |
| [Session record](design/development/SESSION-02.md) | What Session 02 measured and did not |
| [Session 01 record](design/development/SESSION-01.md) | Foundation build record |
| [Third-party notices](THIRD_PARTY.md) | Licences, vendored patch, fixtures |

Repository convention: `docs/` is user-facing documentation; `design/` holds
requirements, specifications, ADRs, design references, performance evidence and
development records. See [AGENTS.md](AGENTS.md).

## Build and test

```bash
./scripts/check.sh          # fmt, clippy -D warnings, locked tests and build
```

The script does not need network access once dependencies are locked and cached.
Media correctness tests are deterministic and require no FFmpeg. Fuzz targets live
in `fuzz/` (`cargo +nightly fuzz run asf` etc.) and are not part of the default gate.

Project licence: MIT. See [LICENSE](LICENSE) and [third-party notices](THIRD_PARTY.md).
