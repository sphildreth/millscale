# Getting started

Millscale opens with two independent panes. The left pane is active (orange border)
and the right pane is the default transfer target (a small `TARGET →` chip in its
tab strip; the status bar repeats the destination). The target concept is visible
now but transfer commands remain disabled until M3.

## First window

| Region | What it does |
|---|---|
| Toolbar | Back/forward/up/home, breadcrumb/path, filter, list/grid, layout, palette, settings, menu |
| Sidebar | Places, bookmarks and mounted local devices; collapse with `Ctrl+B` |
| Pane tab strip | Independent tabs per pane; `+` creates a tab; `×` closes one |
| Pane breadcrumb | Click a segment to navigate; click the current segment or empty tail for path entry |
| Pane footer | Item count, filter state, selected count/size, current thumbnail size |
| Status bar | Focused item or message, target pane, diagnostics toggle |
| F-key strip | Clickable profile slots (eight on narrow windows, ten when width allows); disabled commands report a reason on click |

## Navigate

- Arrow keys move the cursor; `Home`/`End` and `PgUp`/`PgDn` jump.
- `Enter` enters a directory. On a file it opens the native Quick Look preview;
  files are never launched implicitly.
- `Backspace` or `Alt+Up` goes to the parent; `Alt+Left`/`Alt+Right` walk history.
- `Tab`/`Shift+Tab` switch panes in browse mode.
- Click a breadcrumb segment to jump; `Ctrl+L` edits the path (the old path is
  selected so typing replaces it; `Escape` cancels).
- `Ctrl+F` filters the active listing by filename. `Escape` clears the filter.
- `Ctrl+H` toggles dotfiles for every open tab.

## Views

- `Ctrl+2` detailed list: Name, Size, Type, Modified. Click a column header to
  sort; click again to reverse. Symlinks keep their own type; unknown metadata is
  shown as `…`, never as zero bytes.
- `Ctrl+1` thumbnail gallery: real image/video thumbnails with duration badges.
  `Ctrl+Plus`/`Ctrl+Minus` adjust the size; `Ctrl+0` resets it.
- Each pane keeps its own mode. A second pane can stay in detailed mode while the
  first browses a gallery.

## Preview

- `Space` opens Quick Look for the selection; `F3` opens the larger viewer.
- Quick Look shows a large still, name, path, size, type, dimensions, modified time,
  and for video the duration and codec when reported.
- Text files show at most 64 KiB from the head; binary files are refused.
- `Open externally` is an explicit button in Quick Look and an `Open externally`
  command in the command palette. It uses the desktop default application and is
  never used to generate previews.
- There is no playback, audio decode, timeline scrubber or transcoding.

## Tabs and panes

- `Ctrl+T` opens a tab in the active pane; `Ctrl+W` closes it. A pane always keeps
  one tab.
- Use the layout button or `Ctrl+K` → “Single pane”, “Two panes side by side”,
  “Two panes stacked”, “Three panes”, “Four-pane grid”.
- Drag a pane divider to resize. Minimum pane size is 320×220 px.
- Hidden tabs and hidden panes do no thumbnail work.

## Command palette

`Ctrl+K` lists the palette commands with their descriptions, shortcuts,
availability and reason when disabled. Type to filter, use `↑`/`↓`, `Enter` to
run, `Escape` to close. Many commands are also reachable from the F-key strip,
the menu and the right-click context menu where a surface lists them.

## Settings and session

`Ctrl+,` opens Settings. Changes are validated and saved automatically to
`$XDG_CONFIG_HOME/millscale/config`. The layout, divider ratios and every open tab
are saved on exit and restored on the next launch when Start location is **Last
session** and “Restore session” is enabled. See [workspaces.md](workspaces.md) and
[configuration.md](configuration.md).

## Safety

- Browsing is read-only. No source file is modified.
- Rename, Edit, Copy, Move, New folder, Trash, Terminal, permanent delete, paste and
  undo/redo are disabled and say why.
- The thumbnail cache is application-owned; a foreign or unwritable cache directory
  is never cleared and browsing continues without it.
- Malformed media returns a bounded error. Every decode runs in an isolated worker
  with kernel limits and a deadline; a crash or hang replaces the worker and never
  aborts the application.
