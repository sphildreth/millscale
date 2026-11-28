# Millscale design system

Status: implemented in the v0.1.0 Adaptive Commander shell. Derived from the
approved design references. When this document and a mockup disagree, the
reconciliation notes at the end explain which one the implementation follows.

## Design references

The approved raster references were imported at
`assets/branding/Millscale *.png` (they are design material, not application
branding assets, and were deliberately not rewritten or regenerated):

| File | Role |
|---|---|
| `Millscale Adaptive Commander Interface-3.png` | Master layout reference (fast-folder main window) |
| `Millscale File Manager Design System Board-2.png` | Palette, icon variants, settings/dialog anatomy |
| `Millscale Command Palette Interface-2.png` | Palette, menus, status strip |
| `Millscale Quick Preview in Graphite Orange-4.png` | Preview metadata panel, sidebar |
| `Millscale Workspace Layout Manager-5.png` | One-to-four pane layouts |
| `Millscale Adaptive Commander UI Showcase-1.png` | Early showcase; M-monogram era, layout only |
| `Millscale Dark UI Design Suite-1.png` | Early suite; M-monogram era, layout only |

Implemented-window captures are under `design/ui/implementation/` with a README
describing the synthetic fixtures and the remaining visual deviations.

The approved product mark is the silver/white outlined fast-folder with three
forward-moving burnt-orange stripes (`assets/icons/png/01-primary/millscale-*.png`,
`assets/icons/svg/millscale-01-primary.svg`). The M-monogram variants are not used
in the application.

## Palette

Flat graphite, no gradients or textures. Tokens live in `crates/millscale-gui/src/theme.rs`.

| Token | Value | Use |
|---|---|---|
| `WINDOW` | `#141416` | Window background, chrome |
| `PANE` | `#1b1b1e` | Pane surface |
| `PANE_ALT` | `#1f1f23` | Alternating row |
| `ELEVATED` | `#232327` | Menus, dialogs, toolbar fields |
| `BORDER` | `#2c2c31` | 1 px separators, pane borders |
| `BORDER_STRONG` | `#3a3a41` | Hover borders, column header rule |
| `TEXT` | `#e6e6e9` | Primary text |
| `TEXT_DIM` | `#9a9aa3` | Secondary text, metadata |
| `TEXT_FAINT` | `#6c6c75` | Disabled text, parent row |
| `ORANGE` | `#d97a2b` | Accent: active pane, selection, focus ring |
| `ORANGE_HOVER` | `#e68b3c` | Hover on accent surfaces |
| `ORANGE_SOFT` | `#3a2a1d` | Accent tint for selected sidebar row |
| `ORANGE_TEXT` | `#f0a45e` | Accent text on dark surfaces |
| `FOCUS` | `#f2b071` | Keyboard focus ring (2 px, dashed only when it must differ from selection) |
| `SEL_ROW` | `#c96f2e` | Selected row fill; `WINDOW`-dark text |
| `ERR` | `#e06a5a` | Errors |
| `WARN` | `#d9a441` | Budget/unsupported warnings |
| `OK` | `#6fbf8f` | Ready/success diagnostics |

Selection (orange row fill) and keyboard focus (2 px `FOCUS` outline plus a left
marker rail) are distinct; neither relies on colour alone. Hover raises the surface
by one step and never changes the selection.

## Metrics

| Token | Value |
|---|---|
| Toolbar height | 48 px |
| Sidebar width | 196 px (collapsible to 52 px icon rail) |
| Tab strip height | 34 px |
| Breadcrumb bar height | 40 px |
| Column header height | 28 px |
| Detailed row height | 28 px (compact: 24) |
| Grid cell width | 156 / 196 / 252 px by thumbnail size |
| Grid image box | cell width minus 16, 4:3 |
| Status bar height | 26 px |
| F-key strip height | 44 px |
| Base radius | 5 px; dialogs 8 px; thumbnails 5 px |
| Gutter / padding | 4 / 8 / 12 / 16 px |
| Font sizes | 12.5 px body, 11 px secondary, 14 px pane title, 16 px dialog title |
| Icon sizes | 16 px secondary chrome, 18 px toolbar, 18 px file rows, 20 px F-keys |
| Focus ring | 2 px |

Fonts use the host's DejaVu Sans/Liberation Sans stack (fontdue rasterisation,
antialiased). No web fonts, no bundled font licence surface.

## Icons

Crisp, 1.5 px stroke, square caps, 16/18 px grid, drawn with the renderer's
rect/line/circle primitives so they stay sharp at any scale. Icon set implemented in
`crates/millscale-gui/src/icons.rs`: nav arrows, home, folder, folder-open, file,
image, video, music, archive, text, link, drive, star, bookmark, search, funnel,
list, grid, columns, split, palette, settings, chevron, close, plus, refresh, sort,
trash, monogram-free brand mark.

File-type colour: folders `#e0a04a` (restrained amber), images `#7fb6df`, video
`#c58ae0`, audio `#7fc7a8`, archives `#c9a86a`, documents `#a9b0bd`, symlinks
`#8fd6c8`. Colour is decoration; the type column and icon shape carry the meaning.

## States

| State | Treatment |
|---|---|
| Hover | Surface `ELEVATED`, border `BORDER_STRONG`, cursor unchanged |
| Pressed | Fill `#2a2a30` |
| Selected | Orange row fill, dark text, 1 px top highlight |
| Focused (keyboard) | 2 px `FOCUS` outline, visible on buttons, tabs, fields, grid cells |
| Disabled | 45 % text opacity, no hover; reason shown in the status line or tooltip-like footer |
| Loading | Animated-free "…" placeholder with a dim caption; no spinner on the UI thread |
| Empty | Centred icon + one-sentence explanation + one obvious action |
| Error | `ERR` text in the pane, retry hint, never a blank pane |

## Layout

Window chrome: brand/toolbar, optional sidebar, pane workspace, status bar, F-key
strip. Panes have a tab strip, breadcrumb bar and content region. One to four panes
share one divider model with a minimum pane size of 320×220 px. Active pane has a
1 px orange outline and orange tab underline; the explicit transfer target carries a
small orange arrow chip. Dialogs and the palette are centred overlays with a 45 %
window scrim, never separate top-level windows.

## Reconciliation with the references

1. **Quick Look**: the mockup shows playback controls, a timeline scrubber and audio.
   Millscale v0.1.0 does not play media, so the implemented overlay shows a large
   still, metadata and Open/Close/Previous/Next only. A scrubber would imply playback.
2. **Write commands**: the mockups show Copy/Move/Rename/Delete. File operations are
   unapproved until M3. They are present in the command registry and F-key strip but
   disabled with an explicit reason ("file operations are disabled until M3"). No
   dead button pretends to work.
3. **Pane grid**: the mockup's gallery shows the same directory in both panes. The
   implementation keeps independent histories, tabs and modes per pane.
4. **Fonts**: the mockup's Inter-like face is approximated with the host's DejaVu
   Sans; no font is bundled.
5. **Sidebar**: the master reference uses a 52 px icon rail while other references use
   a 196 px labelled rail. The implementation defaults to the labelled rail and can
   collapse to the icon rail; both are first-class.
6. **Logo**: only the corrected folder mark is used. Mockups carrying the M monogram
   are layout-only references, as instructed.
