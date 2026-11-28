# Millscale UX specification — multi-pane shell

Status: v0.1.0 implementation contract. Read-only with respect to browsed files.
File operations are specified but unavailable until M3; every disabled command says why.

## 1. Window anatomy

```
┌ brand + window title ───────────────────────────────────────────────┐
│ logo Millscale  [layout] [palette] [settings]                        │
├ toolbar: ← → ↑ ⌂ | breadcrumb / path edit | filter | view | ⋮ ──────┤
│ sidebar  │ pane 1                         │ pane 2                  │
│ Places   │ tabs                          │ tabs                    │
│ Bookmarks│ breadcrumb  refresh  sort     │ breadcrumb              │
│ Devices  │ listing / grid                │ listing / grid          │
│          │ footer: items · selection     │ footer                  │
├ status: item under cursor, messages, diagnostics toggle, target ────┤
│ F1 Help F2 Rename … F10 Menu (clickable, disabled states visible)    │
└─────────────────────────────────────────────────────────────────────┘
```

Installed/window name: **Millscale**. The brand block contains only the approved
fast-folder mark and the Millscale wordmark; no edition, mode or internal design
concept is appended to the product name. The window title is `Millscale`.

## 2. State model

* `PaneId`, `TabId`, `WorkspaceId` are monotonic 64-bit identities. Async work carries
  `(tab identity, generation)`; results are routed by identity, never by array slot.
* A pane owns an ordered tab list, an independent history cursor, and a persistent
  view (sort, direction, mode, filter, thumbnail size, selection, scroll).
* A tab owns its directory listing, viewport, selection and generation.
* Exactly one active pane and one explicit transfer target. The target defaults to the
  opposite browsing pane. Preview overlays are never destinations. When fewer than two
  panes are visible, the target is the active pane and transfer commands stay disabled.
* One global content scheduler serves every visible pane; hidden tabs and hidden panes
  submit no thumbnail work.

### Layouts

| Preset | Panes | Geometry |
|---|---|---|
| Single | 1 | full workspace |
| Dual side-by-side (default) | 2 | one vertical divider |
| Dual stacked | 2 | one horizontal divider |
| Triple | 3 | left half, right half split horizontally |
| Quad | 4 | two columns, each split horizontally |

Dividers are draggable (4 px hit area, 8 px cursor band), clamped so each pane keeps
at least 320×220 px. Layout choice is persisted.

## 3. Navigation

* Back/forward per pane, history is per tab and survives a session save.
* Up navigates to the parent; Home navigates to the configured start directory.
* Breadcrumb segments are buttons. Clicking the empty tail of the breadcrumb bar or
  pressing `Ctrl+L` turns the bar into a path input (Enter commits, Escape cancels).
* Enter opens the selected directory. Double-click does the same. On a file,
  Enter/double-click opens the native Quick Look preview; files are never launched
  implicitly. `Open Externally` remains an explicit command.
* Refresh rescans, preserving the selected entry identity where possible.
* Filter (`Ctrl+F`) is a substring match over the displayed name bytes (case-folded
  ASCII, lossy UTF-8 for display only), applied to the active tab; `Escape` clears it.
* Hidden files (`Ctrl+H`) toggle dotfiles; the choice persists in settings.
* Directory errors produce a pane-local error state with the OS message.

## 4. Listing and selection

Detailed mode shows Name, Size, Type and Modified. Every column boundary is
draggable; widths are per tab and persisted in the session. Grid mode shows
thumbnails with a duration badge, name and size/dimensions. Column headers sort; a
second activation reverses. Directories sort first in both modes. Size/date sorting of very large
directories streams metadata in the background and re-sorts when the pass completes;
until then the header shows a subtle "loading" marker rather than pretending order is
final.

Pointer: single click selects, double click opens, Ctrl+click toggles an item into the
selection, Shift+click extends a range from the anchor. Wheel scrolls the pane under
the cursor. The parent row (`..`) is selectable and labelled "Parent".

Keyboard: arrows, Home/End, PgUp/PgDn, Space (Quick Look), Enter (open), Tab
(next pane in browse mode; standard traversal inside dialogs), Shift+Tab (previous).
Text fields consume their own keys. Escape closes the top overlay or cancels the active
edit before it can close the application.

Selection is preserved through refresh and sort by entry identity; filtering prunes
non-visible entries from the selection. Unknown metadata renders `…`, never `0 B`.
Symlinks show their own type (link icon and size); previews are not followed for
symlinks, avoiding cache identity and target-race ambiguity. Negative
selection is not possible.

## 5. Commands

One registry (`commands.rs`) provides id, label, description, shortcut, category and
availability. Keyboard, toolbar, F-key strip, application menu, right-click context menu and
command palette resolve through the same entries; no duplicated action logic.

| Shortcut | Command | State in v0.1.0 |
|---|---|---|
| F1 | Help | available |
| F2 | Rename | disabled (M3) |
| F3 | Native viewer | available |
| F4 | Edit | disabled (M3/external editor) |
| F5 | Copy to target | disabled (M3) |
| F6 | Move to target | disabled (M3) |
| F7 | New folder | disabled (M3) |
| F8 | Trash | disabled (M3) |
| F9 | Terminal here | disabled (external launch not approved) |
| F10 | Menu | available |
| Space | Quick Look | available |
| Enter | Open selection | available |
| Tab / Shift+Tab | Next / previous pane | available |
| Alt+Up / Alt+Left / Alt+Right | Parent / back / forward | available |
| Ctrl+1 / Ctrl+2 | Thumbnail / detailed view | available |
| Ctrl+K / Ctrl+L / Ctrl+F / Ctrl+, | Palette / path / filter / settings | available |
| Ctrl+T / Ctrl+W | New / close tab | available |
| Ctrl+A | Select all | available |
| Ctrl+H | Hidden files | available |
| Ctrl+C / Ctrl+X | File clipboard copy / cut | available (URI list + GNOME/KDE markers) |
| Ctrl+V | Paste | disabled (M3) |
| Ctrl+Shift+C | Copy path as text | available |
| Ctrl+Shift+1..5 | Single / dual horizontal / triple / quad / stacked | available |
| Ctrl+U / Ctrl+Shift+L | Swap panes / synchronize directory | available |
| Escape | Dismiss overlay/edit/filter | available |

Shortcuts are resolved from the active profile (Millscale, Classic Commander,
Linux Desktop or Custom). The reference dialog and Settings always render the
resolved assignment, never a built-in default.

Command palette: centred overlay, focus in the query field, rows show icon, label,
description, active shortcut and availability. Arrows move, Enter runs, Escape
closes, unavailable commands are listed with the reason. Matching is
case-insensitive substring over label, description, category and active shortcut.

## 6. Panes, tabs and workspaces

Tabs are created per pane (`Ctrl+T`), close with `Ctrl+W` or the tab `×`, activate by
click. Closing the last tab of a pane is refused (a pane always has one tab) with a
status message. Reordering is available by drag in a later milestone; not exposed yet.

Saving: on exit, the session records the layout, divider ratios, active pane/target,
and each pane's tabs (path, history cursor, sort, mode, filter, thumbnail size, scroll,
selection name). Missing directories are skipped with a warning on restore. Session
restore can be disabled in Settings → General. Named workspaces are modelled and
persisted but their manager UI remains disabled in v0.1.0 (marked "unsupported").

## 7. Quick Look and the native viewer

`Space` opens Quick Look for the selected entry; `F3` opens the same content in a
larger (90% window) native viewer. The overlay shows:

* large image or representative video still, aspect-preserved, no upscaling beyond 1×;
* name, parent path, size, type, dimensions, modified time;
* for video: codec, duration, timestamp of the representative frame;
* unsupported/failed content: the reason and what was attempted.

Previous/next moves through the pane selection. Escape closes. "Open Externally" is an
explicit, user-initiated `xdg-open`; it is never used to generate previews. There is no
playback, audio decode, timeline scrubber or transcoding. Text previews read at most
64 KiB from the head of the file, off the UI thread, and only when the overlay is open.

## 8. Properties

Read-only overlay with general metadata, thumbnail (when already cached/computed
through the shared scheduler), media fields, ownership/permissions, full path, and
Copy Path. Directory size and checksums are not computed speculatively; the dialog
says "not computed" and offers no fake action. No permission changes.

## 9. Settings

Full-window overlay with category navigation and working controls only:

| Category | Controls |
|---|---|
| General | start location (Home/Last session/Current directory), restore session, hidden files, sidebar, F-key strip |
| Appearance | density (compact/normal/comfortable), UI text size (small/normal/large), default thumbnail size, live token/typography preview |
| Panes | default layout, divider reset, thumbnail animation-free placeholders |
| Keyboard | searchable shortcut list (read-only reference in v0.1.0; rebinding is marked unsupported) |
| Media | image thumbnails, video thumbnails, representative frame position, prefetch rows, implemented-format summary |
| Performance | decoder workers, metadata workers, thumbnail cache budget, live cache/queue/worker-fault/aggregate-RSS card, diagnostics panel |

Values are validated and clamped against documented ranges. Settings are written to
`$XDG_CONFIG_HOME/millscale/config` with a temp file + atomic rename; corrupt records
fall back to defaults and are reported, never silently rewritten into garbage.
Changes take effect immediately where the subsystem supports it (hidden files, sidebar,
density, thumbnail size, diagnostics); scheduling limits take effect on restart and
say so. Every enabled control has real persisted behaviour; read-only information
cards are visually distinct from controls.

## 10. Sidebar

Places: Home, Desktop, Documents, Downloads, Music, Pictures, Videos, plus the current
root. Bookmarks are user-defined directories (add/remove modifies configuration only).
Devices lists mounted local filesystems from `/proc/self/mounts`, filtered to real
block-backed, user-accessible mount points; no auto-mount, no blocking probe, no
network enumeration. A missing place is shown dimmed and reports an error when opened.
The sidebar can be collapsed to a 52 px icon rail.

## 11. Decoder containment

Image and video decoding runs in Millscale-owned child processes, never in the UI or
worker threads of the application process. The child applies kernel limits before
reading media and dies with the application. The parent enforces a deadline, kills
and reaps hung/crashed workers, validates response lengths and pixel geometry, and
replaces the worker before the next request. A failed decode is never published as a
successful thumbnail. Diagnostics report worker crashes, timeouts, restarts and
aggregate application + worker RSS separately.

## 12. Status, diagnostics and feedback

* Pane footer: item count, filtered count, selected count and selected size, free space
  for the active filesystem (read once per pane navigation, cached).
* Window status bar: message line (errors, disabled-command reason, operation results),
  scheduler/diagnostics indicator, target pane cue.
* Diagnostics overlay: enumeration, metadata, cache hit/miss, queue depth, decoder
  workers, first-paint/thumbnail timings, RSS, CPU. Toggle only; no idle rendering.
* Honest states: "loading", "empty directory", "permission denied", "unsupported
  media", "cache unavailable", "budget exhausted". Never invented percentages.

## 13. Accessibility and input parity

Every pointer action has a keyboard equivalent. Focus is visible and never colour-only.
Context menus mirror keyboard commands with enabled/disabled state and reason. Text
fields support Home/End/Delete/Backspace/Left/Right, selection by drag is not required.
High contrast is inherent in the palette; display scaling follows the X11 server's DPI
for text metrics where available. Tab is never stolen from text inputs.

## 14. Implementation status (Session 02)

Implemented and exercised: multipane layouts and draggable dividers, tabs and
history, detailed and gallery views, selection modifiers, breadcrumb/path editor,
live filter, hidden files, bookmarks, command palette, context/app menus, Quick
Look, larger viewer, text previews, read-only Properties, settings persistence,
session restore, diagnostics, F-key strip, cache self-healing/ownership and ASF
WMV2 random access.

Implemented in Session 02: centralised design tokens at 14/12/11 px type,
per-pane thumbnail-size slider and list/grid selector, all-column resizing with
session persistence, per-pane thumbnail size, visible scrollbars, divider hover and
dragging, active/target textual chips, tooltips with disabled reasons, palette
enabled-state text and scroll indicator, preferences-style settings with live
information cards, Quick Look with scaled preview and metadata, OS-isolated decoder
workers with fault-injection tests, codec/duration cache identity, and new format
coverage (MKV/H.264, MKV/HEVC, AVI/H.264, AVI/MPEG-4, AVI/MJPEG, MP4/HEVC).

Deliberately unavailable and visibly disabled: all write operations, external
editor/terminal launch, generic clipboard actions beyond Copy Path, named-workspace
editing, shortcut rebinding. Not implemented but not advertised: playback/audio, recursive content
search, plugin surface, background indexing, update checks, native Wayland.

Known visual deviations: DejaVu Sans instead of the reference's Inter-like face;
Quick Look has no playback controls by design. Session 02 captures are under
`design/ui/implementation/session-02/`.

## 15. Out of scope for v0.1.0

Write operations, external editor/terminal launch, playback/audio, drag-and-drop
transfers, recursive content search, plugin/extension surface, automatic indexing,
network browsing, named-workspace editing, key rebinding, update checks, telemetry
upload.
