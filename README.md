# Millscale

**Engineered for speed. Designed to just work.**

Pure Rust. Bare-metal performance. Zero plugin headaches.

Classic commander productivity. Native image and video thumbnails. No thumbnailer
plugins, no FFmpeg runtime dependency, no webview, and no unnecessary background work.

Millscale is moving from a successful experimental PoC into product development.
This repository is the source baseline for the v0.1.0 foundation, **not a production
file manager**. The imported application is still version 0.0.1 and read-only with
respect to browsed files; it has known cache and decoder safety risks. Do not run as
root or browse hostile media before the foundation security gates are complete.

## Start here

`docs/` holds user-facing documentation; `design/` holds engineering and design
records. See [AGENTS.md](AGENTS.md) for the repository convention.

| Document | Purpose |
|---|---|
| [Product requirements](design/PRD.md) | What Millscale should become |
| [Technical specification](design/SPEC.md) | Architecture, contracts, resource and safety invariants |
| [Implementation plan](design/IMPLEMENTATION.md) | First engineering steps and acceptance gates |
| [Roadmap](design/ROADMAP.md) | Version milestones and prioritized backlog |
| [Performance contract](design/PERFORMANCE.md) | Evidence, test protocol and proposed release targets |
| [ADRs](design/adr/README.md) | Foundational decisions and open decisions |
| [PoC history](design/history/poc/README-HISTORY.md) | Preserved experimental evidence, not current requirements |
| [Import notes](design/IMPORT.md) | What was imported, changed and not verified |
| [Design system](design/ui/DESIGN-SYSTEM.md) | Palette, metrics, icons and interaction states |
| [UX specification](design/ui/UX-SPEC.md) | Adaptive Commander shell behaviour and shortcuts |

## Build the imported baseline

Linux x86_64, an X11 desktop (XWayland may work but is not verified), an installed
Rust toolchain and a usable system font. No FFmpeg is needed for the runtime or
committed media tests. Cargo must be able to obtain the locked dependencies on
its first build. The precise minimum Rust/kernel versions still need verification.

```bash
./scripts/check.sh
cargo run --locked --release -- --left "$HOME" --right "$PWD" --no-cache
```

For a deliberately isolated cache experiment (do not use an existing directory):

```bash
cache=$(mktemp -d -t millscale-preview.XXXXXXXX)
cargo run --locked --release -- --left /path/to/test-media --mode thumbs --cache-dir "$cache"
```

The initial command disables the persistent cache because the imported cache
implementation has not completed its path-safety audit. Do not use `--clear-cache`
with arbitrary directories; legacy benchmark tools are for disposable fixtures only.

| Key | Imported behavior |
|---|---|
| Tab | Switch active pane |
| Arrow keys, Home, End, PgUp, PgDn | Navigate |
| Enter / double-click | Enter directory |
| Backspace | Parent |
| t | Detailed → thumbnails → preview |
| s / S | Cycle sort / reverse |
| r | Rescan |
| F1 | Diagnostics |
| q / Esc | Quit |

The PoC supports two panes, still-image formats JPEG/PNG/WebP/GIF/BMP/TIFF,
conventional MP4/H.264 and limited ASF/WMV2. Long WMV files can hit a budget
error; fragmented MP4, AVI, MKV, HEVC and other codecs are not supported yet.
Future layouts will support one to four panes with a dual-pane default.

## Repository status

Do not ship or publish a release merely because the imported PoC runs. First
reproduce the baseline, audit its unsafe and destructive boundaries, then execute
M1 in the implementation plan. See [AGENTS.md](AGENTS.md) for coding-agent rules.

Project license: MIT. See [LICENSE](LICENSE) and [third-party notices](THIRD_PARTY.md).
Confirm fixture provenance and redistribution obligations before the first public
release.
