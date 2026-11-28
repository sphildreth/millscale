# Millscale UX specification — Adaptive Commander shell

Status: v0.1.0 implementation contract. Read-only with respect to browsed files.
File operations are specified but unavailable until M3; every disabled command says why.

## 1. Window anatomy

```
┌ brand + window title ───────────────────────────────────────────────┐
│ logo Millscale  Adaptive Commander      [layout] [palette] [settings]│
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

Installed/window name: **Millscale**. "Adaptive Commander" is a descriptor in the
brand block, never appended to the binary name. The window title always starts with
`Millscale`.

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

Detailed mode shows Name, Size, Type and Modified. Grid mode shows thumbnails with a
duration badge, name and optional size. Column headers sort; a second activation
reverses. Directories sort first in both modes. Size/date sorting of very large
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
Symlinks show their own type (link icon and size), while a preview may follow the
link when the target is a regular file and within decoder bounds. Negative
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
| Ctrl+1 / Ctrl+2 | Detailed / grid | available |
| Ctrl+K / Ctrl+L / Ctrl+F / Ctrl+, | Palette / path / filter / settings | available |
| Ctrl+T / Ctrl+W | New / close tab | available |
| Ctrl+A | Select all | available |
| Ctrl+H | Hidden files | available |
| Escape | Dismiss overlay/edit/filter | available |

Command palette: centred overlay, focus in the query field, rows show icon, label,
description, shortcut and mouse affordance. Arrows move, Enter runs, Escape closes,
unavailable commands are listed dimmed with the reason. Matching is case-insensitive
substring over label, description and category.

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
| Appearance | density (compact/comfortable), UI text size (small/normal/large), thumbnail size, accent preview |
| Panes | default layout, divider reset, thumbnail animation-free placeholders |
| Keyboard | searchable shortcut list (read-only reference in v0.1.0; rebinding is marked unsupported) |
| Media | image thumbnails, video thumbnails, representative frame position, prefetch rows |
| Performance | decoder workers, metadata workers, thumbnail cache budget and live usage, diagnostics panel |

Values are validated and clamped against documented ranges. Settings are written to
`$XDG_CONFIG_HOME/millscale/config` with a temp file + atomic rename; corrupt records
fall back to defaults and are reported, never silently rewritten into garbage.
Changes take effect immediately where the subsystem supports it (hidden files, sidebar,
density, thumbnail size, diagnostics); scheduling limits take effect on restart and
say so.

## 10. Sidebar

Places: Home, Desktop, Documents, Downloads, Music, Pictures, Videos, plus the current
root. Bookmarks are user-defined directories (add/remove modifies configuration only).
Devices lists mounted local filesystems from `/proc/self/mounts`, filtered to real
block-backed, user-accessible mount points; no auto-mount, no blocking probe, no
network enumeration. A missing place is shown dimmed and reports an error when opened.
The sidebar can be collapsed to a 52 px icon rail.

## 11. Status, diagnostics and feedback

* Pane footer: item count, filtered count, selected count and selected size, free space
  for the active filesystem (read once per pane navigation, cached).
* Window status bar: message line (errors, disabled-command reason, operation results),
  scheduler/diagnostics indicator, target pane cue.
* Diagnostics overlay: enumeration, metadata, cache hit/miss, queue depth, decoder
  workers, first-paint/thumbnail timings, RSS, CPU. Toggle only; no idle rendering.
* Honest states: "loading", "empty directory", "permission denied", "unsupported
  media", "cache unavailable", "budget exhausted". Never invented percentages.

## 12. Accessibility and input parity

Every pointer action has a keyboard equivalent. Focus is visible and never colour-only.
Context menus mirror keyboard commands with enabled/disabled state and reason. Text
fields support Home/End/Delete/Backspace/Left/Right, selection by drag is not required.
High contrast is inherent in the palette; display scaling follows the X11 server's DPI
for text metrics where available. Tab is never stolen from text inputs.

## 13. Implementation status (Session 01)

Implemented and exercised: multipane layouts and draggable dividers, tabs and
history, detailed and gallery views, selection modifiers, breadcrumb/path editor,
live filter, hidden files, bookmarks, command palette, context/app menus, Quick
Look, larger viewer, text previews, read-only Properties, settings persistence,
session restore, diagnostics, F-key strip, cache self-healing/ownership and ASF
WMV2 random access.

Deliberately unavailable and visibly disabled: all write operations, external
editor/terminal launch, clipboard integration, named-workspace editing, shortcut
rebinding. Not implemented but not advertised: playback/audio, recursive content
search, plugin surface, background indexing, update checks, native Wayland.

Known visual deviations: DejaVu Sans instead of the reference's Inter-like face;
Quick Look has no playback controls by design; screenshots show the expanded
sidebar. See `design/ui/implementation/README.md`.

## 14. Out of scope for v0.1.0

Write operations, external editor/terminal launch, playback/audio, drag-and-drop
transfers, recursive content search, plugin/extension surface, automatic indexing,
network browsing, named-workspace editing, key rebinding, update checks, telemetry
upload.
