# Millscale design system

Status: refined through Session 07 for the file-manager alpha: Session 02
established the visual system, Session 03 added the keyboard/profile/command
surfaces, Session 04 added bookmarks/sorting/thumbnails/window controls and
Session 07 added file-operation, conflict, progress and Trash surfaces.
Derived from the approved design references. When this document and a mockup
disagree, the reconciliation notes at the end explain which one the implementation
follows.

## Design references

The approved raster references were imported at
`assets/branding/Millscale *.png` (they are design material, not application
branding assets, and were deliberately not rewritten or regenerated):

The two filenames below retain the old internal design-concept name because they are
the archived reference files as supplied; they are not product names, editions or
modes.

| File | Role |
|---|---|
| `Millscale Adaptive Commander Interface-3.png` | Master layout reference (fast-folder main window) |
| `Millscale File Manager Design System Board-2.png` | Palette, icon variants, settings/dialog anatomy |
| `Millscale Command Palette Interface-2.png` | Palette, menus, status strip |
| `Millscale Quick Preview in Graphite Orange-4.png` | Preview metadata panel, sidebar |
| `Millscale Workspace Layout Manager-5.png` | One-to-four pane layouts |
| `Millscale Transfer Queue Dashboard-6.png` | Transfer progress and queue reference (future M3) |
| `Millscale Adaptive Commander UI Showcase-1.png` | Early showcase; M-monogram era, layout only |
| `Millscale Dark UI Design Suite-1.png` | Early suite; M-monogram era, layout only |

Current README captures are under `design/ui/implementation/readme/`; Session 03
keyboard evidence is under `design/ui/implementation/session-03/`; and the Session
02 visual-refinement set remains under `design/ui/implementation/session-02/`.
Each directory has a README describing its synthetic fixtures and remaining visual
deviations. Session 01 captures are retained as historical evidence.

The approved product mark is the silver/white outlined fast-folder with three
forward-moving burnt-orange stripes (`assets/icons/png/01-primary/millscale-*.png`,
`assets/icons/svg/millscale-01-primary.svg`). It is shown at 28 px in the 44 px
toolbar next to the silver Millscale wordmark (`BRAND_SILVER`, `#D8DEE3`). The block
is compact, has no edition or mode descriptor, and the window title is exactly
`Millscale`. The M-monogram variants are not used in the application.

The in-window toolbar mark uses the primary treatment (`01-primary`). The X11
window/taskbar icon uses the orange application treatment (`06-app-orange`) and is
published through `_NET_WM_ICON` at 16, 24, 32, 48, 64, 96 and 128 px. Both marks
are compiled into the binary from the bundled 512 px PNGs; no runtime asset path or
network fetch is used.

## Palette

Flat graphite, no gradients or textures. Tokens live in `crates/millscale-gui/src/theme.rs`.

| Token | Value | Use |
|---|---|---|
| `WINDOW` | `#15181C` | Window background, chrome |
| `LOGO_PLATE` | `#14191D` | Deliberate dark presentation tile behind the silver outline brand mark (mapped per theme) |
| `PANE` | `#1C2127` | Pane surface, fields |
| `PANE_ALT` | `#1E242B` | Alternating row, pane header/footer |
| `ELEVATED` | `#252C34` | Menus, dialogs, raised cards |
| `HOVER` | `#2C343D` | Hover surface |
| `BORDER` | `#39414A` | 1 px separators, pane borders |
| `BORDER_STRONG` | `#4A545F` | Hover borders, active rules |
| `TEXT` | `#E8ECF0` | Primary text |
| `TEXT_DIM` | `#A6B0BC` | Secondary text, metadata |
| `TEXT_FAINT` | `#6E7885` | Disabled text, hints |
| `ORANGE` | `#F28C28` | Accent: active pane, focus, slider knob |
| `ORANGE_HOVER` | `#FFA34A` | Hover on accent surfaces |
| `ORANGE_TEXT` | `#FFAA5C` | Accent text on dark surfaces |
| `ORANGE_SOFT` | `#33261A` | Accent tint, selected-but-not-focused rows |
| `FOCUS` | `#FFB060` | 2 px keyboard focus ring |
| `SEL_ROW` | `#50371F` | Selected row fill, `SEL_TEXT` text |
| `SEL_TEXT` | `#F7EBDD` | Text on selected surfaces |
| `ERR` | `#E87766` | Errors |
| `WARN` | `#E0B152` | Unsupported/failed media |
| `OK` | `#7FCA99` | Ready/idle diagnostics dot |

Selection (`SEL_ROW` fill in the active pane, muted in an inactive pane, plus a
left marker rail) and keyboard focus (2 px `FOCUS` outline plus a left marker rail)
are distinct; neither relies on colour alone, and selected text switches to
`SEL_TEXT` rather than relying on contrast alone. Hover raises the surface by one
step and never changes the selection.

## Metrics

| Token | Value |
|---|---|
| Toolbar height | 44 px |
| Standard control height | 32 px |
| Sidebar width | 208 px (collapsible to 56 px icon rail) |
| Tab strip height | 36 px |
| Breadcrumb bar height | 40 px |
| Column header height | 28 px |
| Detailed rows | compact 24 / normal 30 / comfortable 36 px |
| Grid cell | small 144 / medium 184 / large 232 / extra-large 288 px wide |
| Grid image box | cell width minus 12, fixed image height per stop |
| Pane footer | 26 px |
| Status bar height | 28 px |
| F-key strip height | 48 px |
| Base radius | **4 px** for panels, dialogs, inputs, buttons, badges, tabs, thumbnails and compact controls; no rectangular radius above 4 px; circular knobs remain circles |
| Spacing | 4 / 8 / 12 / 16 / 20 px (multiples of four) |
| Font sizes | 14 px body, 12 px secondary, 11 px metadata, 18 px dialog heading |
| Icon sizes | 16 px secondary chrome, 18 px toolbar/file rows, 20 px rail |
| Focus ring | 2 px |
| Divider hit area | 8 px (2 px visible rule, orange while hovered/dragged) |
| Scrollbar | 12 px track, 8 px visible thumb, orange while hovered |

Fonts use the host's DejaVu Sans/Liberation Sans stack, with Noto Sans and FreeSans
as fallbacks and Inter/Open Sans accepted when present (fontdue rasterisation,
antialiased). No web fonts, no bundled font licence surface.

## Corners

Rounded corners are anti-aliased at the shared canvas primitive level, using
eight-by-eight coverage samples only in the corner squares. Straight runs stay
opaque and allocation-free. Fills and borders use the same radius, centre and
coverage function.

Stepped, notched, chamfered, blocky, pixelated or rectangular corner masks are
**prohibited**. Do not build a corner from stair-stepped pixel blocks, do not clip a
rounded fill with a rectangular mask, and do not draw a border separately from its
fill geometry. Where a radius cannot be represented cleanly at the target size, use
a clean square corner (`radius = 0`) instead.

Radius is a logical-pixel value. At 100% it is 4 px for all rounded controls; this
is intentionally subtle and must not be increased to compensate for the absence of
anti-aliasing. Verify controls at window sizes and text scales used by the host; do
not substitute a larger stepped radius for a smooth small one.

## Icons

Crisp, 1.5 px stroke, square caps, 16/18 px grid, drawn with the renderer's
rect/line/circle primitives so they stay sharp at any scale. Icon set implemented in
`crates/millscale-gui/src/icons.rs`: nav arrows, home, folder, folder-open, file,
image, video, music, archive, text, link, drive, star, bookmark, search, funnel,
list, grid, columns, split, palette, settings, chevron, close, plus, refresh, sort,
trash, external-link, monogram-free brand mark.

Refresh is the conventional two-arrow cycle, not a single partial arc: two
133-degree arcs with right-angle arrowheads, 180-degree rotationally symmetric and
legible from 16 px. The same glyph is used by the pane control, the F-key strip and
command icons; `icons::tests::refresh_glyph_is_a_two_arrow_cycle` guards the two-arc
topology and protruding heads.

File-type colour: folders `#E8A855` (restrained amber), images `#82BAE4`, video
`#C991E6`, audio `#84CFAF`, archives `#D1B173`, documents `#AEB6C3`, symlinks
`#92DCCF`. Colour is decoration; the type column and icon shape carry the meaning.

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

## Session 04 controls

- **Sort field + direction.** The pane-header sort chip opens a 320 px menu with
  Name/Size/Type/Modified, Ascending/Descending and Folders first. The adjacent
  direction button is a 26 px icon target with the same hover/focus treatment as
  refresh. Checked menu rows use the 12 px `Check` icon in `ORANGE_TEXT`; text
  starts after the icon column so a check never overlaps the label.
- **Bookmark rows.** Same row rhythm as Places. Unavailable entries use
  `TEXT_FAINT` for text and icon and explain themselves in the tooltip. The
  "Add current folder" row uses `Plus` and the section header uses `Bookmark`.
- **Input prompt.** 560 px centred dialog over a 110-alpha scrim: title, one-line
  explanation, 38 px focused input with a 1 px `FOCUS` caret, and an
  "Enter saves · Esc cancels" hint. Used for bookmark labels, preset dimensions
  and the terminal path.
- **Continuous thumbnail slider.** 108×16 track with a 2 px orange filled segment
  and a 6 px `TEXT` knob. The label shows the nearest preset; the tooltip shows the
  exact logical `width×height`.
- **Availability.** Never colour-only: an unavailable bookmark also carries the
  tooltip reason and remains keyboard-reachable.

## About dialog

`Help → About Millscale` (also the command palette) opens a 560 × 640 logical
overlay using the ordinary scrim, `ELEVATED` card, 4 px radius, 48 px header,
divider and 56 px footer. Anatomy:

1. **Identity.** Primary `01-primary` mark on its `LOGO_PLATE` tile, silver
   `Millscale` wordmark, approved tagline, version/build channel, copyright and
   `MIT licensed`, then three equal neutral buttons: GitHub, License, Copy Info.
2. **Built with Rust.** Section heading and one explanatory line, a direct/
   resolved count, a three-column table (Crate / Version / License) and a
   dedicated scrollbar. Rows use `TEXT`/`TEXT_DIM`; selection uses the standard
   `SEL_ROW` fill, rail and `SEL_TEXT`; focus uses the standard `FOCUS` ring.
3. **Toggle.** `Show transitive dependencies` with the standard 16 px checkbox
   and current-list count.
4. **Footer.** Short-lived copy confirmation or keyboard hint on the left, Close
   on the right. The header × is the second close affordance.

The identity block and close controls never scroll. Only the crate table scrolls.
At short heights the logo and spacing step down (84/56/36/32/24 px); the
copyright line moves to the footer when the identity block cannot carry it, so
the established statement is never omitted. The crate list keeps at least one
complete row down to a 900 × 600 window at 2.0 scale. Long crate names and SPDX
expressions are ellipsised with the shared `draw_fit` convention; the full row
is available through selection + Ctrl+C and its link opens through the shared
`xdg-open` integration. No dialog-local colour, radius, spacing or button style
is introduced.

## Layout

Window chrome: brand/toolbar, optional sidebar, pane workspace, status bar, F-key
strip. The toolbar is a single 44 px row with four groups: brand, navigation,
active-pane path field, and filter/view/layout/commands/settings/menu. Controls are
laid out from the outer edge inwards and lower-priority controls (filter first,
then the commands label, layout and view toggles) disappear before they can overlap
the path field at narrow widths. Panes have a tab strip, an independent breadcrumb
bar with per-pane list/grid selector, refresh and sort, a content region, a visible
scrollbar and a footer with item counts, selection totals, sort state in detailed
mode and the thumbnail-size slider in gallery mode.

One to four panes share one divider model with a minimum pane size of 320×220 px.
The active pane has a 2 px orange outline, an orange tab rule and a textual
`ACTIVE` chip. The transfer target has a `TARGET →` chip and an orange-tinted
status-bar cue. In a single-pane layout the tab chip reads `ACTIVE`; the status bar
shows the active pane's title followed by `(target)`, because there is no second
pane to designate. Dialogs and the palette are centred overlays with a 45 % window
scrim, never separate top-level windows.

## Reconciliation with the references

1. **Quick Look**: the mockup shows playback controls, a timeline scrubber and audio.
   The current build does not play media, so the implemented overlay shows a large
   still, metadata and Open/Close/Previous/Next only. A scrubber would imply playback.
2. **Write commands**: the mockups show Copy/Move/Rename/Delete. Those operations
   are implemented through the plan/validate/execute pipeline and the optional
   confirmation dialog (default off); Trash is recoverable by default. Buttons are
   enabled only when `command_reason` says the selection supports the command.
3. **Pane grid**: the mockup's gallery shows the same directory in both panes. The
   implementation keeps independent histories, tabs and modes per pane.
4. **Fonts**: the mockup's Inter-like face is approximated with the host's DejaVu
   Sans; no font is bundled.
5. **Sidebar**: the master reference uses a compact icon rail while other references
   use a wider labelled rail. The implementation defaults to the 208 px labelled
   rail and can collapse to a 56 px icon rail; both are first-class.
6. **Logo**: only the corrected folder mark is used. Mockups carrying the M monogram
   are layout-only references, as instructed.
