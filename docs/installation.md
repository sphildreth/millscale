# Installation

## Requirements

| Item | Requirement |
|---|---|
| OS | Linux x86_64. x86_64 raw syscalls are currently assumed. |
| Display | X11 session. XWayland may work but is not verified; native Wayland is a later milestone. |
| Rust | Current stable toolchain with Cargo (2024 edition). |
| Fonts | One system TTF sans font: DejaVu, Liberation, Noto or FreeSans. |
| Disk | A writable XDG cache directory for thumbnails (optional; browsing works without it). |
| Media | No FFmpeg, GStreamer, libjpeg/libavcodec or external thumbnailer is used at runtime. |

## Build and run

```bash
git clone <repository> millscale
cd millscale
cargo run --release
```

The first build needs network access to fetch the locked crates. Later builds can
use `--locked` and an offline Cargo cache:

```bash
cargo build --locked --release
cargo run --locked --release
```

`cargo run --release` is the intended launcher. There is no install step required
for development. Optional command-line arguments:

```text
--left DIR --right DIR   initial directories (overrides the saved session)
--w N --h N              initial window size (the WM may adjust it)
--mode detailed|thumbs   initial view for new panes
--sort name|size|date    initial sort
--no-session             do not restore the last session
--cache-dir DIR          thumbnail cache directory
--cache-mb N             disk cache budget override
--no-cache               disable the persistent thumbnail cache
--clear-cache            clear a Millscale-owned cache at startup
--exit-after SECS        exit automatically (scripted runs)
--dump FILE              write telemetry JSON on exit
```

## Desktop entry (optional)

Millscale is not packaged yet. For a local launcher, create
`~/.local/share/applications/millscale.desktop` pointing at the built binary:

```ini
[Desktop Entry]
Type=Application
Name=Millscale
Comment=Engineered for speed. Designed to just work.
Exec=/absolute/path/to/millscale
Icon=/absolute/path/to/assets/icons/png/06-app-orange/millscale-256.png
StartupWMClass=Millscale
Terminal=false
Categories=System;FileManager;
```

Do not copy the repository into a system directory or install a package until the
maintainer accepts a release. The application performs no network access and does
not check for updates.

## Verify the build

```bash
./scripts/check.sh
```

This runs formatting, Clippy with warnings denied, the locked workspace tests and a
locked release build. Media correctness tests are deterministic and do not require
FFmpeg.

## Uninstall

Development builds leave only:

- the binary/target directory (delete `target/`),
- `$XDG_CONFIG_HOME/millscale/` (settings and session),
- `$XDG_CACHE_HOME/millscale/thumbs/` (thumbnails, marked as Millscale-owned).

Deleting those directories is safe while Millscale is not running. Never point
`--cache-dir` at a directory containing unrelated files: Millscale refuses to claim
a non-empty directory without its ownership marker, and `--clear-cache` only removes
its own shard entries.
