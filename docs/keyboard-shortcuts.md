# Keyboard shortcuts

Shortcuts are consistent across the toolbar, F-key strip, menu, context menu and
command palette. F1–F10 are also shown as clickable buttons at the bottom of the
window. Disabled commands display a reason instead of silently doing nothing.

## General

| Shortcut | Action |
|---|---|
| `F1` | Help / shortcut reference |
| `F10` or `Ctrl+K` | Menu / command palette |
| `Ctrl+,` | Settings |
| `Ctrl+Q` | Quit (window close also saves) |
| `Escape` | Close the top overlay; cancel path/palette editing; clear a filter |

## Navigation

| Shortcut | Action |
|---|---|
| `↑` `↓` | Move the selection |
| `←` `→` | Move by one item (grid: previous/next cell) |
| `Shift` + arrows | Extend the selection from the anchor |
| `Home` / `End` | First / last item |
| `PgUp` / `PgDn` | Page up / down |
| `Enter` | Enter directory; open Quick Look for a file |
| `Alt+Up` / `Backspace` | Parent directory |
| `Alt+Left` / `Alt+Right` | Back / forward in pane history |
| `Tab` / `Shift+Tab` | Next / previous pane (browse mode) |
| `Ctrl+L` | Edit the current path; Enter navigates, Escape cancels |
| `Ctrl+F` | Filter the active listing |
| `Ctrl+H` | Show/hide dotfiles |
| `Ctrl+R` | Rescan the active directory |
| `Ctrl+Shift+C` | Copy the selected path to the clipboard |

## Views and selection

| Shortcut | Action |
|---|---|
| `Ctrl+1` | Detailed list |
| `Ctrl+2` | Thumbnail gallery |
| `Ctrl+A` | Select all visible items |
| `Escape` | Clear the filter (when no overlay is open) |
| `Space` | Quick Look |
| `F3` | Larger native viewer |

## Tabs

| Shortcut | Action |
|---|---|
| `Ctrl+T` | New tab in the active pane |
| `Ctrl+W` | Close the active tab (a pane keeps at least one) |

## Panels and diagnostics

| Shortcut | Action |
|---|---|
| `Ctrl+B` | Cycle sidebar: expanded → icon rail → hidden |
| `Ctrl+D` | Add/remove the current folder as a bookmark |
| `Ctrl+I` | Read-only Properties |
| `Ctrl+Shift+D` | Toggle the measured diagnostics panel |

## Disabled in this build

These keys are reserved and report why:

| Shortcut | Command | Reason |
|---|---|---|
| `F2` | Rename | File operations await M3 approval |
| `F4` | Edit | External editor launch is not enabled |
| `F5` / `F6` | Copy / Move to target | File operations await M3 approval |
| `F7` | New folder | File operations await M3 approval |
| `F8` | Trash | File operations await M3 approval |
| `F9` | Terminal here | External terminal launch is not enabled |

## Mouse

| Action | Result |
|---|---|
| Click | Select item / focus pane / activate control |
| Double-click | Enter directory; Quick Look for a file |
| `Ctrl`+click | Toggle an item in the multi-selection |
| `Shift`+click | Extend selection from the anchor |
| Right-click | Context menu for the selection or pane |
| Wheel | Scroll the pane under the pointer |
| Drag divider | Resize adjacent panes |
| Click tab / `×` / `+` | Switch / close / create a tab |
| Click breadcrumb | Navigate to that segment; current segment opens path editing |
| Click column header | Sort by that column; click again to reverse |
| Drag the Name/Size boundary | Resize the detailed name column |
| Click F-key | Run the command (disabled buttons show a reason) |

## Text fields

Path, filter and palette fields support printable characters, `Backspace`,
`Delete`, `←`, `→`, `Home`, `End`, `Enter` (commit) and `Escape` (cancel). A path
field starts with its contents selected, so typing replaces the path. `Tab` is left
for focus traversal and does not insert whitespace.
