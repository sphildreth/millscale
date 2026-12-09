# Millscale UX specification — multi-pane shell

> **Status note (2026-12-03).** This specification records the intended UX;
> `design/development/ACCEPTANCE-MATRIX.md` is the single source of truth for
> what is verified today. Historical §14/§15 status notes below are dated
> records, not current state.

Status: implementation contract. The current development build is a file-manager
alpha: M3 write operations, Trash, archives and mounted-network browsing are
implemented on X11. Wayland and the remaining M4 work are listed in the final
section.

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

* `PaneId` and `TabId` are monotonic 64-bit identities. Async work carries
  `(tab identity, generation)`; results are routed by identity, never by array slot.
* A pane owns an ordered tab list, an independent history cursor, and a current view
  (sort, direction, mode, filter, thumbnail size, selection, scroll). Multi-selection
  is session state, not a persisted workspace record.
* A tab owns its directory listing, viewport, selection and generation.
* Exactly one active pane and one explicit transfer target. In a two-pane layout the
  target is the other visible pane; in three- or four-pane layouts it is explicit. In
  a single-pane layout the active pane is the target and the status bar shows
  `<pane> (target)`. Preview overlays are never destinations; transfer commands stay
  disabled while a valid destination is absent.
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
* Up navigates to the parent; Home navigates to `$HOME`.
* Breadcrumb segments are buttons. Clicking the empty tail of the breadcrumb bar or
  pressing `Ctrl+L` turns the bar into a path input (Enter commits, Escape cancels).
* Enter opens the selected directory. Double-click does the same. On a file,
  Enter/double-click opens the native Quick Look preview; files are never launched
  implicitly. `Open Externally` remains an explicit command.
* Refresh rescans and starts the new listing at its first row; the previous cursor
  and multi-selection are not retained across the rescan (MS-031).
* Filter (`Ctrl+F`) is a substring match over the displayed name bytes (case-folded
  ASCII, lossy UTF-8 for display only), applied to the active tab; `Escape` clears it.
* Hidden files (`Ctrl+H`) toggle dotfiles; the choice persists in settings.
* Directory errors produce a pane-local error state with the OS message.

## 4. Listing and selection

Detailed mode shows Name, Size, Type and Modified. Every column boundary is
draggable; widths are per tab and persisted in the session. Grid mode shows
thumbnails with a duration badge, name and size/dimensions. Column headers sort; a
second activation reverses. Directories sort first in ascending order. Size/date
sorting of very large directories streams metadata in the background and re-sorts as
results arrive; unknown values render `…` rather than pretending the order is final.

Pointer: single click selects, double click opens, Ctrl+click toggles an item into the
selection, Shift+click extends a range from the anchor. Wheel scrolls the pane under
the cursor. The listing has no synthetic `..` row; use `Alt+Up`, `Backspace`, the
up button or a breadcrumb segment for parent navigation.

Keyboard: arrows, Home/End, PgUp/PgDn, Space (Quick Look), Enter (open), Tab
(next pane in browse mode; next Settings category inside Settings), Shift+Tab
(previous pane/category). Text fields consume their own keys. Escape closes the top
overlay or cancels the active edit before it can close the application.

Sorting and filtering preserve the cursor and visible selection by entry identity.
A refresh starts a new scan at the first row and clears the previous selection
(MS-031). Filtering prunes non-visible entries from the selection. Unknown metadata
renders `…`, never `0 B`.
Symlinks show their own type (link icon and size); previews are not followed for
symlinks, avoiding cache identity and target-race ambiguity. Negative
selection is not possible.

## 5. Commands

One registry (`commands.rs`) provides id, label, description, per-profile shortcut
lists, category and availability. Keyboard, toolbar, F-key strip, application menu, right-click context menu and
command palette resolve through the same entries; no duplicated action logic.

| Shortcut | Command | State in v0.1.0 |
|---|---|---|
| F1 | Help | available |
| F2 | Rename | disabled (M3) |
| F3 | Native viewer | available |
| F4 | Edit | disabled (external editor not enabled) |
| F5 | Copy to target | disabled (M3) |
| F6 | Move to target | disabled (M3) |
| F7 | New folder | disabled (M3) |
| F8 | Trash | disabled (M3) |
| F9 | Terminal here | disabled (external launch not enabled) |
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
| Ctrl+Shift+N | New folder | disabled (M3) |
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
and each pane's tabs (path, history cursor, sort/direction, mode, filter, scroll,
thumbnail size, detailed-column widths and active tab). Selection is not persisted
across restarts. Missing directories are skipped per tab without a warning; if no
tab is restorable, a fresh session opens. Session restore is used only when Start
location is Last session and Restore session is enabled; `--left`/`--right` and
`--no-session` override it. Named workspaces are not implemented in this build; the
automatic session is the only workspace mechanism.

## 7. Quick Look and the native viewer

`Space` opens Quick Look for the selected entry; `F3` opens the same content in a
larger (90% window) native viewer. The overlay shows:

* large image or representative video still, aspect-preserved, no upscaling beyond 1×;
* name, parent path, size, type, dimensions, modified time;
* for video: codec, duration and the configured representative-frame position;
* unsupported/failed content: the reason and what was attempted.

Left/Right moves through the pane selection; Escape or Space closes. "Open Externally"
is an explicit, user-initiated `xdg-open`; it is never used to generate previews. There
is no playback, audio decode, timeline scrubber or transcoding. Text previews read at
most 512 KiB from the head of the file, off the UI thread, and only when the overlay is
open.

## 8. Properties

Read-only overlay with general metadata, thumbnail (when already cached/computed
through the shared scheduler), media fields, ownership/permissions and full path.
Directory size is not computed speculatively and is shown as not counted; no
checksum row is shown until a checksum can actually be computed. No permission
changes. Copy Path is a separate command in the context menu and command
palette, not a button in this dialog.

## 9. Settings

Large centred overlay with a category rail and working controls only:

| Category | Controls |
|---|---|
| General | start location (Home/Last session/Current directory), restore session, hidden files, sidebar, F-key strip |
| Appearance | density (compact/normal/comfortable), UI text size (small/normal/large), default thumbnail preset, display-scale multiplier |
| Thumbnails | editable logical `width×height` for Small, Medium, Large, Extra-large and XXL |
| Panes | default layout for new sessions, folders-first default, divider reset |
| Desktop | window placement policy (restore/primary/manager), terminal executable override |
| Keyboard Shortcuts | profile chips, search and filters, command table, shortcut capture, conflict resolution, reset command/reset all, export/import |
| Media | image thumbnails, video thumbnails, representative frame position, prefetch rows, implemented-format summary |
| Performance | decoder workers, metadata workers, thumbnail cache budget, live cache/queue/worker-fault/aggregate-RSS card, diagnostics panel |

Values are validated and clamped against documented ranges. Settings are written to
`$XDG_CONFIG_HOME/millscale/config` with a temp file + atomic rename; corrupt records
fall back to defaults and are reported, never silently rewritten into garbage.
Changes take effect immediately where the subsystem supports it (hidden files, sidebar,
density, thumbnail size, diagnostics, keyboard profile and overrides). Default layout
applies to new sessions. Decoder/metadata worker counts and the cache budget take
effect on restart and say so. Every enabled control persists; read-only information
cards are visually distinct from controls.

## 10. Sidebar

Places: Home, Desktop, Documents, Downloads, Music, Pictures and Videos. The
Bookmarks section sits between Places and Devices and is always visible: labelled
rows in user order, a dimmed "unavailable" state for disconnected targets, and an
"Add current folder" action. Right-click exposes open-in-new-tab, rename label,
move, remove and import; dragging folder rows onto the section adds them and
dragging rows reorders. Removing or renaming a bookmark never changes the folder.
Availability is a cached worker probe; the draw/hit-test path performs no
filesystem calls. Devices lists mounted filesystems with common local types from
`/proc/self/mounts`; entries whose path is not a directory are dimmed. There is no
auto-mount, blocking probe or network filesystem enumeration. The sidebar can be
collapsed to a 56 px icon rail.

## 11. Decoder containment

Image and video decoding runs in Millscale-owned child processes, never in the UI or
worker threads of the application process. The child applies kernel limits before
reading media and dies with the application. The parent enforces a deadline, kills
and reaps hung/crashed workers, validates response lengths and pixel geometry, and
replaces the worker before the next request. A failed decode is never published as a
successful thumbnail. Diagnostics report worker crashes, timeouts, restarts and
aggregate application + worker RSS separately.

## 12. Status, diagnostics and feedback

* Pane header: sort-field menu, adjacent ascending/descending button, refresh and
  view selector. The active field and direction are always readable.
* Pane footer: item count, filter state, selected count and selected size, sort state
  in detailed mode and the continuous thumbnail-size slider in gallery mode.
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
High contrast is inherent in the palette. Thumbnail decode requests honour
`Xft.dpi` or an explicit display scale, while the rest of the UI still uses logical
1× geometry; full HiDPI/fractional UI scaling is MS-203. The manual text-size
setting remains available. Tab is never stolen from text inputs.

## 14. Implementation status (Session 07)

Implemented and exercised: multipane layouts and draggable dividers, tabs and
history, detailed and gallery views, selection modifiers, breadcrumb/path editor,
live filter, hidden files, the command palette, context/app menus, Quick Look,
larger viewer, text previews, read-only Properties, diagnostics, F-key strip, cache
self-healing/ownership, ASF/WMV2 random access and the broader codec set recorded
in [`docs/supported-formats.md`](../../docs/supported-formats.md).

Session 04 added labelled/ordered bookmarks with asynchronous cached availability,
rename/remove/reorder/open-in-new-tab, internal drag-and-drop and optional GTK/Nemo
import; a working sort-field menu with an adjacent direction button and
folders-first toggle persisted per tab; five editable thumbnail presets from Small
to XXL, a continuous per-pane slider, `Ctrl+wheel`, scale-aware native-size
requests and exact per-tab persistence; X11 window placement/state persistence with
off-screen clamping and restore/primary/manager policies; the full path-text
clipboard command set; and argv-safe Open in Terminal. Config version 3 and session
version 3 migrate version 1/2 records and tolerate malformed lines.

Session 07 added safe copy/move/rename/new-folder/paste/delete, conflict policy
dialogs, progress and cancellation, freedesktop Trash and the Trash view, ZIP/TAR/
tar.gz/tar.zst archive create/extract, foreign `text/uri-list` paste, internal
drag/drop, an undo path for eligible operations, mounted-network sidebar entries
and package templates. File operations use background workers and never block the
UI thread.

Known visual deviations: DejaVu Sans instead of the reference Inter-like face;
Quick Look has no playback controls by design. Session 07 captures are under
`design/ui/implementation/session-07/`; Session 04/03/02 captures remain.

## 15. Remaining out-of-scope for this alpha

Native Wayland and full HiDPI UI scaling, external drag-and-drop from other
applications, live filesystem change notifications, foreign clipboard discovery
beyond `text/uri-list`, Trash restore-to an alternative location, network
connection/discovery UI, archive browsing without extraction, recursive content
search, plugin/extension surface, automatic indexing, update checks and telemetry
uploads. Playback/audio remains a non-goal.