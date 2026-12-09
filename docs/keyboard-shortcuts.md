# Keyboard shortcuts

Millscale has one command system. The keyboard, F-key strip, main menu, context
menu, command palette and toolbar all invoke the same command implementation and
display the shortcut from the active keyboard profile.

Press `F1` at any time for the searchable **Keyboard shortcuts** reference.
Open **Settings → Keyboard Shortcuts** (`Ctrl+,`) to choose a profile, search
commands and assign or remove shortcuts.

File-changing commands are enabled, with optional confirmation, conflict handling
and background progress. `F2` rename, `F4` open with the desktop application, `F5`
copy, `F6` move, `F7` new folder, `F8`/`Delete` Trash, `Shift+Delete` permanent
delete, `Ctrl+V` paste and `Ctrl+Z` undo are active. Archive compress, browse and
extract commands are in the palette/menu. Native Wayland, external drag-and-drop and
foreign clipboard paste remain unimplemented.

## Profiles

Millscale ships three immutable built-in profiles plus a **Custom** profile:

| Profile | Character |
|---|---|
| **Millscale** (default) | Modern Linux desktop shortcuts combined with traditional commander controls. |
| **Classic Commander** | Function-key, pane-to-pane workflow; `Space`/`Insert` toggle selection, `Shift+Space` opens Quick Look. |
| **Linux Desktop** | Dolphin/GNOME Files/Thunar/Nemo conventions; `F5` and `Ctrl+R` refresh. |
| **Custom** | Your overrides, based on the built-in profile you started from. |

Changing a shortcut while a built-in profile is active switches to **Custom** and
keeps the built-in profile as its base. Built-in profiles are never mutated.
`P` in the Keyboard Shortcuts screen cycles profiles; the profile chips are also
clickable.

## Millscale default profile

### Function keys

| Key | Command |
|---|---|
| `F1` | Keyboard shortcuts / help |
| `F2` | Rename (M3-gated) |
| `F3` | Viewer |
| `F4` | Open the selected file with the desktop application |
| `F5` | Copy to destination pane (M3-gated) |
| `F6` | Move to destination pane (M3-gated) |
| `F7` | New folder (M3-gated) |
| `F8` | Move to trash (M3-gated) |
| `F9` | Open a terminal in the active or selected directory |
| `F10` | Application menu |

`F10` never quits. `Ctrl+Q` is quit.

### Navigation

| Shortcut | Command |
|---|---|
| `Enter` | Open the focused item |
| `Alt+Up` | Parent directory |
| `Alt+Left` / `Alt+Right` | Back / forward in pane history |
| `Alt+Home` | Home directory |
| `Ctrl+L` | Go to path |
| `Ctrl+R` | Refresh |
| `Ctrl+D` | Add the current folder to bookmarks |
| `Ctrl+Shift+D` | Add selected folders to bookmarks |
| `Ctrl+F` | Filter the current folder by name |
| `Ctrl+Shift+F` | Find files and folders, or search inside files |
| `↑` `↓` `←` `→` | Move the file cursor |
| `Home` / `End` | First / last item |
| `PgUp` / `PgDn` | Page within the listing |
| `Escape` | Dismiss the most immediate interaction |

Filtering (`Ctrl+F`) applies to the current directory only. Recursive search is a
separate command (`Ctrl+Shift+F`): it finds files and folders below the current
directory and can search inside file contents. See [Search](search.md).

### Archive inspector

| Key | Action |
|---|---|
| `Up` / `Down` | Select an entry |
| `Enter` | Open the selected folder |
| `Backspace` / `Left` | Go up one folder in the archive |
| `E` | Extract the selected file/folder |
| `Esc` | Close the inspector |

### File operations

| Shortcut | Command |
|---|---|
| `F2` | Rename |
| `Shift+F2` | Batch rename selected items… |
| `F5` | Copy to destination pane |
| `F6` | Move to destination pane |
| `F7` / `Ctrl+Shift+N` | New folder |
| `F8` / `Delete` | Move to Trash (or permanent when configured) |
| `Shift+Delete` | Delete permanently |
| `Ctrl+Z` | Undo the last eligible operation |
| Palette | Restore Trash item to… (Trash view) |
| `Alt+Enter` / `Ctrl+I` | Properties |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo a supported file operation |

Aliases invoke the same command. `Delete` and `F8` are the same trash command;
`Shift+Delete` is never treated as ordinary trash. The optional operation
confirmation and the safety rules are described in
[file-operations.md](file-operations.md).

### Archives

Archive commands have no default shortcuts; use the command palette or context
menu:

| Command | Behaviour |
|---|---|
| Compress to ZIP… | Create a ZIP from the selection |
| Compress to tar.gz… | Create a gzip TAR |
| Compress to tar.zst… | Create a Zstandard TAR |
| Extract archive… | Extract a ZIP/TAR/tar.gz/tar.zst/tar.bz2 or plain `.bz2` into a new folder |

### Clipboard

| Shortcut | Command |
|---|---|
| `Ctrl+C` | Put selected file URIs on the system clipboard |
| `Ctrl+X` | Put selected file URIs on the clipboard with move intent |
| `Ctrl+V` | Paste Millscale files or a `text/uri-list` from another application |
| `Ctrl+Shift+C` | Copy full paths as text |
| `Ctrl+Alt+C` | Copy filenames as text |
| `Ctrl+Alt+P` | Copy parent paths as text |
| `Ctrl+Alt+D` | Copy the active directory path as text |

`Ctrl+C` and `Ctrl+X` advertise `text/uri-list`, UTF-8 text and the GNOME
`x-special/gnome-copied-files` and KDE cut markers. They do not read or modify
file contents. The four path commands are newline-separated, deduplicate parent
directories, and never modify or transfer a source file. Invalid bytes appear as
`\xNN`; embedded newlines remain literal and are therefore ambiguous in a
multi-path list.

`F5` and `F6` are pane-to-pane operations and do not touch the clipboard.
Clipboard shortcuts respect focus: in a path or filter field, `Ctrl+C`, `Ctrl+X`,
`Ctrl+V` and `Ctrl+A` operate on the field text, not on files.

### Selection

| Shortcut | Command |
|---|---|
| `Ctrl+A` | Select all visible items |
| `Ctrl+Space` | Toggle selection of the focused item |
| `Ctrl+Shift+A` | Invert selection |
| `Shift+Arrow` | Extend selection from the anchor |
| `Ctrl+Click` / `Shift+Click` | Toggle / extend with the mouse |

`Ctrl+Shift+A` is a Millscale convention, not a universal Linux standard.
Selection never changes the destination pane.

### Preview and viewing

| Shortcut | Command |
|---|---|
| `Space` | Quick Look |
| `F3` | Native viewer |
| `F4` | Open with the desktop application |
| `Alt+Enter` / `Ctrl+I` | Properties |

`Space` opens Quick Look only when the file listing has focus; in a text field it
inserts a space. `Escape` closes Quick Look first. While Quick Look is open,
`←`/`→` step through the listing and `Enter` opens the current file externally.
In the image viewer, `+`/`-` zoom, `0` resets, `Shift`+arrows pan, `r` rotates
and `x` toggles a bounded hex dump.

### View and sorting

| Shortcut | Command |
|---|---|
| `Ctrl+1` | Thumbnail view |
| `Ctrl+2` | Detailed view |
| `Ctrl+H` | Toggle hidden files |
| `Ctrl+B` | Cycle the sidebar |
| `Ctrl+Plus` | Increase thumbnail size |
| `Ctrl+Minus` | Decrease thumbnail size |
| `Ctrl+0` | Reset thumbnail size to the configured default preset |
| `Ctrl+Alt+A` | Toggle ascending/descending sort |
| `Ctrl+Alt+F` | Toggle folders first |
| `Ctrl+Mouse wheel` | Continuously resize the pane under the pointer |

`Ctrl+Plus` accepts both the shifted `=` key and the numeric keypad. Thumbnail
size commands apply only to the active pane/tab and preserve its aspect ratio.
The pane-header sort menu chooses Name, Size, Type or Modified; its adjacent
button reverses direction. Both settings persist per tab.

### Panes and layouts

| Shortcut | Command |
|---|---|
| `Tab` / `Shift+Tab` | Next / previous visible pane |
| `Ctrl+Shift+1` | Single pane |
| `Ctrl+Shift+2` | Two panes side by side |
| `Ctrl+Shift+3` | Three panes |
| `Ctrl+Shift+4` | Four-pane grid |
| `Ctrl+Shift+5` | Two panes stacked |
| `Ctrl+U` | Swap active and destination panes |
| `Ctrl+Shift+L` | Synchronize the destination pane's directory |

Workspace commands have no default shortcuts. **Save workspace…**, **Restore
workspace…**, **Rename workspace…** and **Delete workspace…** are in the command
palette; Save and Restore are also in the application menu. Restore/Rename/Delete
open a one-field prompt.

`Tab` cycles panes only when the file listing has focus. In Settings it moves
between categories. In a text field it is reserved and never inserts whitespace;
the current single-field editors do not expose a Tab focus ring.

### Tabs and windows

| Shortcut | Command |
|---|---|
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+Shift+T` | Reopen the most recently closed tab |
| `Ctrl+N` | New window |

A pane always keeps at least one tab. Reopening a closed tab restores its
directory and supported view state. `Ctrl+N` starts a new Millscale process with
a fresh workspace.

### Tools and application

| Shortcut | Command |
|---|---|
| `Ctrl+K` | Command palette |
| `Ctrl+,` | Settings |
| `F1` / `Ctrl+?` | Keyboard shortcuts |
| `Shift+F10` / Menu key | Context menu |
| `F9` | Open a terminal here |
| `F10` | Main menu |
| `Ctrl+Q` | Quit |
| `Escape` | Dismiss |

Diagnostics has no default shortcut. It remains available from the status-bar
chip, the menu and the command palette, and can be assigned in Settings.
**About Millscale** has no default shortcut either; open it from the application
menu (`F10`) or the command palette (`Ctrl+K`). Inside About, Tab/Shift+Tab move
focus, Enter activates, Up/Down/PageUp/PageDown/Home/End scroll the crate list,
Ctrl+C copies the selected crate row, and Escape closes.

## Profile differences

### Classic Commander

Starts from Millscale and intentionally changes selection and preview:

| Shortcut | Command |
|---|---|
| `Space` / `Insert` | Toggle selection |
| `Shift+Space` | Quick Look |
| `F5` / `F6` | Copy / move to destination pane |
| `F7` / `F8` | New folder / trash |
| `Tab` / `Shift+Tab` | Next / previous pane |
| `Ctrl+U` | Swap panes |

Standard clipboard shortcuts remain available.

### Linux Desktop

Starts from Millscale and removes the commander `F5` conflict:

| Shortcut | Command |
|---|---|
| `F5` / `Ctrl+R` | Refresh |
| `Delete` | Trash |
| `Shift+Delete` | Permanently delete |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste |
| `Ctrl+Shift+N` | New folder |
| `Ctrl+L` | Go to path |
| `Alt+Enter` | Properties |
| `Ctrl+T` / `Ctrl+W` | New tab / close tab |

Copy to pane remains available from the context menu and command palette, and can
be assigned in Settings; it has no default shortcut in this profile. Move to pane
keeps `F6`.

## Multi-pane interaction

Exactly one visible pane is **active** for keyboard operations. The pane border,
tab strip and textual `ACTIVE` chip identify it without relying on colour alone.

A separate **destination** pane receives commander operations:

- **Single pane:** `F5`/`F6` require an explicit destination when file operations
  are enabled; they never silently target the same directory.
- **Two panes:** the other visible pane is the destination automatically.
- **Three or four panes:** the destination is explicit. Non-destination panes show
  a `SET TARGET` control in the tab strip; click it (or use
  **Next destination pane** in the palette) to designate one. The destination
  shows `TARGET →`. It is never inferred from historical focus.
- If a layout change removes the destination, the destination is resolved to a
  visible pane deterministically.
- Changing the layout preserves existing pane workspaces, tabs, histories, view
  modes, sorting and hidden-file preferences.

`Tab` traversal follows visual reading order: left to right, then top to bottom
(`top-left → top-right → bottom-left → bottom-right` in the four-pane grid).

`Ctrl+U` swaps complete pane workspaces (tabs, histories, view settings and
focus), not just directory paths. `Ctrl+Shift+L` navigates the destination pane to
the active directory; it never copies or moves files and does not steal focus.

## Customizing shortcuts

In **Settings → Keyboard Shortcuts**:

- Type in the search field (or press `/`) to match command names, descriptions,
  categories, stable command ids and current shortcuts.
- Filter with **All**, **Assigned**, **Unassigned** or **Modified**.
- Filter by category with the category chip or `C`; `C` cycles All → Navigation →
  File operations → … → Application → All.
- Select a command and press `Enter` to replace the selected shortcut slot.
- Press `A` to add another shortcut; `D` removes the selected shortcut.
- `R` resets the selected command to its profile defaults; `Shift+R` twice resets
  all commands (or use the **Reset all** button).
- `P` cycles profiles.
- `X` exports and `I` imports the shortcut document.
- `Escape` cancels capture. A captured shortcut never executes while it is being
  captured. **Assign Escape** is a separate control so `Escape` itself remains
  assignable.

Shortcut conflicts are never resolved silently. Millscale names the current owner
and offers **Replace assignment**, **Choose another** or **Cancel**. Invalid
imports are rejected atomically and leave the working configuration untouched.

### Import and export

Shortcuts are exported to:

```
$XDG_CONFIG_HOME/millscale/keyboard-shortcuts
```

(usually `~/.config/millscale/keyboard-shortcuts`). The format is versioned,
human-readable `key = value` text containing the profile, custom base, command
identifiers and overrides. It contains no paths, history, credentials or unrelated
settings. Use **Export** and **Import** in the Keyboard Shortcuts screen; import
validates the schema, command ids, shortcut syntax and conflicts before applying.

## Persistence and migration

The active profile, custom base, explicit overrides and explicitly unassigned
commands are stored in the main configuration file. Changes apply immediately
without a restart and are used by the help dialog, Settings, menus, context menus,
tooltips, command palette, F-key strip and key handling.

Changes apply immediately in the window where they are made. `Ctrl+N` opens a
separate process with its own window; it reads the same configuration at startup,
but existing windows are not live-synced with each other in this build.

A pre-profile configuration remains valid. Existing settings are preserved, and
users without custom shortcuts receive the revised Millscale defaults. A
hand-edited configuration whose overrides assign one chord to two commands is
refused with a warning and the active profile's defaults are restored; the
ambiguous assignment is never resolved by registry order. Because
older versions never persisted rebindings, there are no old overrides to
misinterpret. The revised view defaults are:

| Before | Now |
|---|---|
| `Ctrl+1` detailed | `Ctrl+1` thumbnails |
| `Ctrl+2` thumbnails | `Ctrl+2` details |
| `Ctrl+Shift+D` diagnostics | now adds selected folders to bookmarks; diagnostics stays unassigned |
| `Ctrl+I` properties | retained, now with `Alt+Enter` alias |

`Ctrl+Shift+L` rather than `Ctrl+Equal` synchronizes directories, avoiding a
conflict with thumbnail zoom.

## Mouse

| Interaction | Behaviour |
|---|---|
| Click | Focus a pane or select an item |
| Double-click | Open a folder or preview a file |
| `Ctrl`+click | Toggle an item in the selection |
| `Shift`+click | Extend selection from the anchor |
| Right-click | Context menu for the selection or pane |
| Wheel | Scroll the pane under the pointer |
| `Ctrl`+wheel | Continuously resize that pane's thumbnails |
| Side button 8 / 9 | Back / forward in the active pane (configurable) |
| Click sort field / direction | Choose a sort field / reverse direction |
| Drag folder rows to Bookmarks | Add those folders (source untouched) |
| Drag bookmark rows | Reorder bookmarks |
| Middle-click bookmark | Open it in a new tab |
| Side button 8 / 9 | Back / forward in the active pane (Settings → Desktop) |
| Drag divider | Resize adjacent panes |
| Click tab / `+` / `×` | Switch, create or close a tab |
| Click breadcrumb | Navigate; the current segment opens path editing |
| Click column header | Sort; click again to reverse |
| Click F-key | Run the command shown in the strip |
| Click `SET TARGET` | Designate a destination pane (three/four panes) |

## Text fields

Path, filter, palette, help-search, keyboard-search, bookmark-label, thumbnail-preset and terminal fields support printable
characters, `Backspace`, `Delete`, `←`, `→`, `Home`, `End`, `Enter` and `Escape`,
plus `Ctrl+A` select-all, `Ctrl+C` copy, `Ctrl+X` cut and `Ctrl+V` paste for the
field text. Paste always reads the system clipboard: text Millscale itself copied
is inserted immediately; otherwise the current CLIPBOARD owner is asked for
UTF-8 text and the field is updated when that reply arrives, so the UI never
blocks on another application. If no owner offers text, the status bar says so.
A path field starts with its contents selected, so typing or pasting replaces the
path. `Tab` is reserved and never inserts whitespace.

## Accessibility

- Active and destination panes carry textual chips in addition to colour.
- Every shortcut-related control is reachable from the keyboard.
- Focus is visible; dialogs return focus to the file listing on dismissal.
- The shortcut reference never grays out commands based on current selection.
- Unassigned commands are hidden from the reference but always present in
  Settings.
- Key auto-repeat cannot fire destructive commands or dialogs repeatedly.
- Modals isolate keyboard handling; destructive shortcuts cannot leak into the
  listing behind a dialog.
