# Initial-release feature audit — 2026-11-29

Source of truth: committed code at HEAD `1acfad4` (Wayland DnD fix). Status is
based on reading the implementation and existing evidence, not on prior status
claims.

| Requirement | Status | Evidence / gap |
|---|---|---|
| Configurable file activation, defaulting to the system-associated app | **MISSING** | `activate_selection` always opens the native Quick Look for files; `Cmd::OpenExternal` / `open_external` is an explicit xdg-open command. No config key or default-app routing. |
| Open With + default application selection | VERIFIED | `openwith.rs`, palette/chooser, `set_default`, screenshots; tests |
| Native F3 viewer and Space Quick Look | **PARTIAL** | `F3`/Space open `Overlay::Quick`; image/video thumbnails and metadata render. Text, Markdown, JSON and source files fall back to an icon/“no preview”, not readable content. |
| Native Markdown rendering and source view | MISSING | no renderer in `render.rs`; `.md` is only an icon/type label |
| Offline Mermaid rendering inside Markdown | MISSING | no Mermaid parser/layout renderer |
| Standalone Mermaid file viewing | MISSING | same |
| Native JSON tree / formatted / raw viewing | MISSING | no JSON parser/viewer |
| JSONL / NDJSON viewing | MISSING | same |
| Source-code syntax highlighting | MISSING | no tokenizer/highlighter; `.rs/.py/...` treated as generic files |
| Text selection and clipboard copy in viewers; exact whitespace | MISSING | Quick Look has no text-selection model; only file-path clipboard exists |
| Centralized semantic theme architecture | **PARTIAL** | all colors flow through `theme.rs` constants, but they are compile-time consts with one palette; no runtime theme object |
| Graphite theme | VERIFIED (current palette) | current `theme.rs` palette |
| Light theme | MISSING | — |
| Midnight Commander Classic | MISSING | — |
| Breeze-inspired Dark | MISSING | — |
| Commander Classic | MISSING | — |
| Nordic | MISSING | — |
| Live theme switching + preference persistence | MISSING | no theme setting/command/config key |
| Persistent bookmarks + create/remove/rename/reorder | VERIFIED | config version 3, tests, screenshots |
| Explicit sort field/direction/folders-first | VERIFIED | field menu/commands/tests |
| Adjustable thumbnail sizes with documented dimensions | VERIFIED | presets/slider/Ctrl+wheel, docs |
| Approved keyboard shortcuts | VERIFIED | `design/keyboard.md`, shortcut tests |
| Existing multi-pane/tab/navigation/file-op/thumbnail/media | VERIFIED | acceptance matrix, tests, evidence |

## Distribution readiness (Phase 1)

| Channel | Status | Gap / next action |
|---|---|---|
| GitHub Releases | NOT STARTED | local release workflow/checksum manifest; no upload authorized |
| Linux x86_64 binaries | VERIFIED locally | release binaries built; RPM pair at code freeze |
| ARM64 binaries | BLOCKED locally | no aarch64 toolchain/emulation; cross-build workflow needed |
| RPM | VERIFIED | reproducible + clean-room at code freeze `8b2f5a9` (now stale after DnD fix) |
| DEB | MISSING | no packaging metadata/builder |
| crates.io readiness | NOT READY | workspace package is `publish = false`; library crates have path-only deps and no public API decision |
| Cargo Binstall | MISSING | no release asset naming/compatibility workflow |
| Fedora COPR | NOT STARTED | requires external COPR account/infrastructure |
| AUR | NOT STARTED | requires external AUR account; PKGBUILD can be prepared |

## Immediate implementation order

1. Activation setting (preview vs system default; default system) + docs/tests.
2. Text/Markdown/JSON viewer core with selection/copy; Markdown and Mermaid offline rendering.
3. Runtime theme object and the five additional palettes with live switching.
4. Distribution artifacts/workflows (DEB, ARM64 cross-build, binstall/crates decision).
5. Re-run Wayland DnD action/cancellation matrix, performance and final packaging.

This audit is a planning record; each row moves only when its acceptance test
and evidence exist.
