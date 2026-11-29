# Workspaces and layouts

## Layout presets

| Layout | Panes | Geometry |
|---|---|---|
| Single pane | 1 | Full workspace |
| Two panes side by side | 2 | One vertical divider (default) |
| Two panes stacked | 2 | One horizontal divider |
| Three panes | 3 | Left half, right half split horizontally |
| Four-pane grid | 4 | Two columns, each split horizontally |

Choose a layout from the layout button (menu), the command palette (`Ctrl+K`), or
Settings → Panes for the default used by new sessions. Dividers are draggable and
clamped so every visible pane stays at least 320×220 px. Divider positions are saved
with the session.

Switching to a layout with fewer panes hides the extra panes rather than destroying
their tabs. Switching back reuses them. Only visible panes are drawn or scheduled;
hidden panes and hidden tabs do no thumbnail or metadata work.

## Active pane and target

One pane is active (orange border, orange tab underline, `ACTIVE` chip). The
explicit transfer target carries a `TARGET →` chip; other panes in a three- or
four-pane layout expose `SET TARGET`. In a dual-pane layout the target is the other
visible pane and follows focus changes. A single-pane layout has no second pane:
the status bar shows `<pane> (target)` for the active pane, and transfer commands
remain disabled. Preview overlays are never destinations. The target state is real
and saved.

## Session restore

On exit, while session saving is enabled, Millscale writes
`$XDG_CONFIG_HOME/millscale/session`:

- layout preset and divider ratios,
- active and target pane,
- each pane's tabs with path, history, history position, sort field, direction,
  folders-first, mode, filter, scroll position, exact logical thumbnail box and
  detailed-column widths,
- each pane's active tab.

Selection is not persisted across restarts, but a multi-selection survives an
in-place refresh or re-sort by raw entry name. On launch, the previous session is
restored only when Start location is **Last session** and “Restore session” is
enabled. A directory that no longer exists (including a disconnected mount) is
still opened and its scan error is shown in the pane; the rest of the window stays
usable. If no session record is readable, a fresh session opens. Passing
`--left`/`--right` overrides the saved session; passing `--no-session` ignores it
for that run. Set “Start location” to Home, Last session or Current directory to
control new windows.

## Named workspaces

Named workspaces are stored in `$XDG_CONFIG_HOME/millscale/workspaces` (separate
from the automatic session). The command palette and application menu expose:

| Command | Behaviour |
|---|---|
| Save workspace… | Prompt for a name and store the current visible panes, tabs, history, layout, sort/thumbnail state and column widths |
| Restore workspace… | Prompt for a saved name and replace the current workspace with it; the status bar lists current names |
| Rename workspace… | Prompt `old=new`; the session and files are untouched |
| Delete workspace… | Prompt for a name; only the workspace record is removed |

Up to 32 named workspaces are kept; names are 1–64 characters and must not contain
control characters. Saving under an existing name updates that workspace. A
workspace record is a versioned copy of the same state as the automatic session, so
restoring one is deterministic and never reads or modifies the browsed files. A
missing directory in a restored workspace is shown as a scan error in its pane; the
rest of the workspace remains usable.

There is intentionally no always-visible workspace manager: the four commands are
discoverable in the palette/menu and keep the sidebar and pane chrome uncluttered.

## Tab lifecycle

Each pane keeps its own tab list and at least one tab. Closing the last tab reports
“A pane always keeps one tab”. Tabs are independent: different directories, filters,
sorts, modes, histories and selections. Background results are routed by stable tab
identity and generation, so changing tabs cannot paint one tab's thumbnail into
another pane.
