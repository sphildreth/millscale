# Initial-release feature audit — 2026-11-29

Source of truth: committed code at HEAD `1acfad4` (Wayland DnD fix). Status is
based on reading the implementation and existing evidence, not on prior status
claims.

| Requirement | Status | Evidence / gap |
|---|---|---|
| Configurable file activation, defaulting to the system-associated app | **MISSING** | `activate_selection` always opens the native Quick Look for files; `Cmd::OpenExternal` / `open_external` is an explicit xdg-open command. No config key or default-app routing. |
| Open With + default application selection | VERIFIED | `openwith.rs`, palette/chooser, `set_default`, screenshots; tests |
| Native F3 viewer and Space Quick Look | **VERIFIED (media + text)** | `F3`/Space open `Overlay::Quick`; images/video metadata and bounded text now render. `evidence/VIEWERS-2026-11-29.md` |
| Native Markdown rendering and source view | VERIFIED (core subset) | `textview.rs` headings/lists/code/Mermaid; `viewers/markdown.png`; full GFM tables/collapse documented as limitations |
| Offline Mermaid rendering inside Markdown | IMPLEMENTED, VISUALLY VERIFIED | pure-Rust `mermaid-text` to Unicode diagram; `viewers/markdown.png` |
| Standalone Mermaid file viewing | IMPLEMENTED | `.mmd`/`.mermaid` rendered in Quick Look; unit test |
| Native JSON tree / formatted / raw viewing | IMPLEMENTED, VISUALLY VERIFIED | tree/pretty/raw modes, `t`/`r`; `viewers/json-tree.png`; tree not collapsible |
| JSONL / NDJSON viewing | IMPLEMENTED | bounded per-line JSON validation/display |
| Source-code syntax highlighting | IMPLEMENTED, VISUALLY VERIFIED | keyword/string/comment/number tokenizer; `viewers/source-selected.png` |
| Text selection and clipboard copy in viewers; exact whitespace | VERIFIED (line-granular) | click+drag/Shift+arrows/Ctrl+A/C; whole-document copy byte-identical; character/column selection documented as a limitation |
| Centralized semantic theme architecture | VERIFIED | one `Palette`; `theme::map` at Canvas/Fonts boundary; text mapped before antialiasing; tests |
| Graphite theme | VERIFIED | `evidence/themes/theme-graphite.png` |
| Light theme | VERIFIED | `evidence/themes/theme-light2.png` |
| Midnight Commander Classic | VERIFIED | `evidence/themes/theme-midnight-commander.png` |
| Breeze-inspired Dark | VERIFIED | `evidence/themes/theme-breeze-dark.png` |
| Commander Classic | VERIFIED | `evidence/themes/theme-commander-classic.png` |
| Nordic | VERIFIED | `evidence/themes/theme-nordic.png` |
| Live theme switching + preference persistence | VERIFIED | Settings → Appearance → Theme applies immediately and writes `theme = light` (config readback); runtime-palette contrast test passes all six themes |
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
