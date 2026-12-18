# Getting started

Millscale opens with two independent panes. The left pane is active (orange border)
and the right pane is the default transfer target (a small `TARGET →` chip in its
tab strip; the status bar repeats the destination). `F5` copies and `F6` moves the
selection to the `TARGET →` pane.

## First window

| Region | What it does |
|---|---|
| Toolbar | Back/forward/up/home, breadcrumb/path, filter, list/grid, layout, palette, settings, menu |
| Sidebar | Places, labelled bookmarks and mounted local devices; discovery and availability are probed on a worker, so a slow mount cannot freeze the window; collapse with `Ctrl+B` |
| Pane tab strip | Independent tabs per pane; `+` creates a tab; `×` closes one |
| Pane breadcrumb | Click a segment to navigate; click the current segment or empty tail for path entry |
| Pane footer | Item count, filter state, selected count/size, current thumbnail size |
| Status bar | Focused item or message, target pane, diagnostics toggle |
| F-key strip | Ten clickable profile slots (`F1`–`F10`), compacting automatically on narrow windows; disabled commands report a reason on click |

## Finding files

`Ctrl+Shift+F` opens **Find files**. Simple mode searches the active folder (and
its subfolders by default) for names; enable **Search inside files** to match
contents as well. Advanced mode adds glob patterns, content, file types, a size
range, case sensitivity, whole-word matching and a cross-filesystem option.
Results stream in while the search runs and the interface stays interactive.
`Enter` on a result opens a folder or reveals a file in its parent. Escape closes
the overlay and cancels the work. See [Search](search.md) for the limits.

## Navigate

- Arrow keys move the cursor; `Home`/`End` and `PgUp`/`PgDn` jump.
- `Enter` enters a directory. On a file it opens the desktop-associated application by default (`activation = system`); set `activation = preview` to make Enter open the native Quick Look instead. `F3` always opens the native viewer.
  files are never launched implicitly.
- `Backspace` or `Alt+Up` goes to the parent; `Alt+Left`/`Alt+Right` walk history.
- Mouse side buttons (8/9 on X11 and `BTN_SIDE`/`BTN_EXTRA` on Wayland) navigate back/forward by default. Mouse buttons are
  configurable in Settings → Desktop: click **Mouse back button** or **Mouse
  forward button**, then press the side button. Left/right clicks stay reserved;
  button 4/5 remain wheel unless deliberately remapped.
- `Tab`/`Shift+Tab` switch panes in browse mode.
- Click a breadcrumb segment to jump; `Ctrl+L` edits the path (the old path is
  selected so typing replaces it; `Escape` cancels).
- `Ctrl+F` filters the active listing by filename. `Escape` clears the filter.
- `Ctrl+H` toggles dotfiles for every open tab.

## Recent files and favorites

The sidebar **RECENT** section lists local files from the desktop's recent-files
list; selecting one opens its parent and selects the file. The list is read-only
and never modified.

Bookmarks are also the favorites/quick-access store: `Ctrl+D` adds or removes the
active folder, and the Bookmarks section persists labels and order.

## Bookmarks

`Ctrl+D` adds the active directory. The **Bookmarks** section sits between Places
and Devices. Right-click a bookmark to rename its label, reorder it, remove it
without visiting it, or open it in a new tab. Drag folder rows from a pane onto
the Bookmarks section to add them; drag bookmark rows to reorder. **Add current
folder** is always visible at the end of the section, and
**Add selected folders to bookmarks** (`Ctrl+Shift+D`) works from the context
menu or palette. Labels are display text only: renaming or removing a bookmark
never changes the directory.

Missing or unmounted targets stay listed but dimmed. Availability is probed on a
worker and cached, so a disconnected network bookmark cannot freeze the window.
**Import bookmarks** (`Ctrl+K`) reads GTK 3/4 and Nemo bookmark files once, on
request, and adds new paths without touching the source files.

## Sorting

The sort control in each pane header is a field menu plus an adjacent
ascending/descending button. Choose Name, Size, Type or Modified; toggle
**Folders first** in the same menu or with `Ctrl+Alt+F`. The current field and
direction are always shown, and detailed column headers sort or reverse the
active column. Sorting covers the whole listing, not just visible rows, and is
remembered per tab.

## Views

- `Ctrl+2` detailed list: Name, Size, Type, Modified. Click a column header to
  sort; click again to reverse. Name sorting is case-insensitive Unicode for
  valid UTF-8 names (with a byte-wise fallback for invalid UTF-8), and RTL
  filenames are reordered for display with the Unicode Bidi Algorithm; pure
  Arabic/Hebrew names are shaped with `harfrust` using Noto Sans Arabic when
  available; Devanagari, Bengali, Tamil and Thai names use their Noto faces.
  Missing CJK/emoji glyphs fall back to Noto Sans CJK/Noto Emoji.
  Mixed-script names use bidi order without joining. Symlinks keep
  their own type; unknown metadata is shown as `…`, never as zero bytes.
- `Ctrl+1` thumbnail gallery: real image/video thumbnails with duration badges.
- Thumbnail size is continuous. Drag the per-pane footer slider, use
  `Ctrl+mouse-wheel` over a pane, or press `Ctrl+Plus`/`Ctrl+Minus`; `Ctrl+0`
  resets to the configured preset. Sizes are independent per tab and persisted.
- Settings → Thumbnails edits the Small, Medium, Large, Extra-large and XXL
  logical dimensions. Settings → Appearance selects the default preset and the
  display-scale multiplier used for physical thumbnail requests.
- Each pane keeps its own mode and size. Four panes can show four different
  thumbnail sizes and sort orders at once.
- **Tree view** (command palette: `view.tree`) flattens the current folder and
  expands directories with the chevron; `Up`/`Down` move the tree cursor,
  `Enter`/chevron toggles a folder, and `Enter` on a file opens it with the
  desktop association. Children are loaded on demand (recursive to eight levels).
- **Column view** (command palette: `view.columns`) shows the parent folder in
  up to three ancestor folders on the left and the current folder on the right.
  Click a directory in any ancestor column to navigate to it; `Left` goes to
  the parent and `Right` activates the selected entry.
- **Group by…** (command palette: `view.group_by`) cycles type, date and size
  grouping. The detailed list shows a labelled 88px section gutter; the
  thumbnail gallery starts a new row per group with a header band. The active
  sort order is preserved inside a group.
- **Preview pane** (command palette: `view.preview_pane`) toggles a persistent
  side panel for the active tab. It shows the selected item's thumbnail, name,
  type, size, modified time and path. The state is per tab and restored with the
  session; it is independent of the Quick Look overlay.

## Preview

- `Space` opens Quick Look for the selection; `F3` opens the larger viewer. Both render bounded text and support Markdown (including offline Mermaid), JSON tree/pretty/raw, JSONL and highlighted source; use the wheel/PageUp/PageDown to scroll, click-drag or Up/Down (+Shift) to select lines, Ctrl+A to select all and Ctrl+C to copy exact source.
- Command palette `app.language` cycles English, German, a pseudo-locale and
  Arabic/Hebrew RTL;
  `language = ar|he|fa|ur` in the config mirrors the sidebar, pane order and
  status chips to the right, mirrors the toolbar and brand block, and
  right-aligns file names.
  Settings category labels are translated, the rest of the UI is still English.
- Dates use the order implied by `LC_TIME`/`LANG` (Y-M-D, D.M.Y or M/D/Y), and
  en_US/en_PH locales use a 12-hour clock;
  byte-size decimals follow `LC_NUMERIC`/`LANG` (for example `1,50 K`).
- Quick Look shows a large still, name, path, size, type, dimensions, modified time,
  and for video the duration and codec when reported.
- Text files show at most 512 KiB from the head; binary files are refused as
  text but can be shown as a bounded 64 KiB hex dump with `x`.
- Image viewer: `+`/`-` zoom, `0` resets zoom and pan, `Shift`+arrows pan, `r`
  rotates a quarter turn clockwise. Zoom, pan and rotation reset when you move
  to the next file. Animated GIFs play in Quick Look/F3 (first frame in the
  thumbnail).
- `Open externally` is an explicit button in Quick Look and an `Open externally`
  command in the command palette. It uses the desktop default application and is
  never used to generate previews.

### Properties

`Ctrl+I` opens a read-only Properties dialog. For a folder, the size, entry
counts and containing-filesystem free space are computed on demand on a worker;
the dialog shows `calculating…` until the walk returns, and a partial result
names unreadable subtrees. The walk does not follow symbolic links. For a
file, press `c` in Properties to compute its SHA-256 on a worker. Ownership
shows resolved user/group names when available. **Change permissions…** in the
palette prompts for an octal mode (000–777); it is unprivileged, journaled and
never grants setuid/setgid. **Change permissions as administrator…**,
**Change owner as administrator…**, **Rename as administrator…** and
**Delete as administrator…**, **Edit ACL as administrator…** and **Edit extended
attribute…** target exactly one selected item and run fixed system tools
(`/usr/bin/chmod`, `/usr/bin/chown`, `mv --no-clobber`, `rm -f`, `setfacl`,
`setfattr`) through PolicyKit (`pkexec`); the desktop authentication agent
decides whether to authorize the change. No shell is involved. Administrator rename/delete never
overwrite or recurse: rename refuses an existing target, delete refuses
directories, and delete is permanent rather than Trash. Mode/owner/rename,
ACL, and `user.*` xattr changes are journaled as explicit admin commands and can
be reversed with `Ctrl+Z` (PolicyKit may prompt again). Capability
(`security.capability`) editing is not offered; only `user.*` attributes are
accepted.

## Open With

- Select one or more files and choose `Open with…` from the context menu or the
  command palette (`Ctrl+K`). The chooser lists installed applications from the
  standard XDG desktop-entry directories.
- The file's MIME type is detected from the shared-mime-info glob database. The
  current default is listed first and marked **Default**; applications that
  declare the type are marked **Recommended** and follow, then the rest
  alphabetically.
- Type to search by application name, generic name, desktop-file ID or command.
  `↑`/`↓` move, `Enter` opens the selection **once** with the highlighted
  application, and `Escape` closes the chooser.
- `Ctrl+D` explicitly makes the highlighted application the default for that MIME
  type. Only `$XDG_CONFIG_HOME/mimeapps.list` is rewritten (atomically, preserving
  unrelated lines); system files are never modified.
- Command expansion follows the desktop-entry rules and never involves a shell.
  A file name containing spaces, quotes, `$(…)` or backticks is passed as one
  literal argument or percent-encoded `file://` URI.
- Launching, loading desktop entries and changing the default all happen on
  background threads; the interface stays responsive on slow home directories.
- **Add custom…** (`Ctrl+N`) adds a Millscale-local choice. Choose **Application**
  to pin an installed application to the current file type (or any file), or
  choose **Command** and enter a name and command such as
  `viewer --file=%f`. The command is tokenised without a shell: quote arguments
  that contain spaces, and use `%f`/`%u` for the first selected path/URI and
  `%F`/`%U` for every selected path/URI as separate arguments. `%%` is a literal
  percent sign. A command must receive at least one file placeholder.
- **Manage…** (`Ctrl+M`) lists all custom items, including ones that apply to a
  different file type, and lets you add, edit or remove them. The same manager
  is in the command palette as **Manage custom Open With items…**. Adding from
  the manager creates an any-file item. An item's scope is fixed once created;
  remove and re-add it to apply it to a different file type. Removing an item
  does not uninstall the application or change a system default. Custom
  commands cannot be made the default.
- Adding an application item, editing a custom item or launching one never writes
  desktop entries or `mimeapps.list`. Custom items live only in Millscale and
  are stored separately from the general configuration.

## Drag and drop

- Drag selected files out of a Millscale pane onto another application. Millscale
  offers `text/uri-list` with percent-encoded `file://` URIs. On X11 it
  negotiates `XdndActionCopy` only. On Wayland it offers both Copy and Move, and
  the destination chooses.
- If a Wayland destination selects **Move**, the destination already holds its
  copy by the time Millscale hears back, so the only open question is what
  happens to your originals. They go to **Trash** by default — a drag is not an
  explicit delete, so the result stays recoverable. The disposal runs as a normal
  background file operation with progress, cancellation and `Ctrl+Z`, never
  inline in the interface. When **Settings → General → Confirm operations** is
  on, you are asked first, with the item count and the exact disposition.
- For true `mv` semantics, set **Settings → Desktop → Drag-out move** to
  **Delete permanently**. This is opt-in and sticky; the irreversible option is
  never chosen implicitly. On X11, hold `Shift` while dragging to propose Move
  (no modifier or `Ctrl` proposes Copy); a Copy, failed/cancelled drop or
  timeout leaves the originals in place.
- Drop files from another application onto a pane. The file manager negotiates
  the drop, requests the source's `text/uri-list`, and shows a confirmation with
  the item count and destination before copying. External *move* requests are
  treated as copies: dropping into Millscale never removes the source files.
- Internal drags between panes continue to copy or move (Shift) as before.
- Dragging multiple files sends one URI per file; spaces, percent signs and
  non-ASCII names are encoded reversibly.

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

## Clipboard and terminal

`Ctrl+Shift+C` copies the selected absolute paths. `Ctrl+Alt+C` copies filenames,
`Ctrl+Alt+P` copies their containing directories (distinct parents for a
multi-selection) and `Ctrl+Alt+D` copies the active pane's directory. All four are
in the context menu and palette. Multi-selection produces newline-separated text;
invalid UTF-8 bytes are shown as `\xNN` and embedded newlines stay literal, so a
filename containing a newline is inherently ambiguous in a multi-path list.

`F9` or **Open in Terminal** opens the configured/desktop terminal in the active
directory, or in the single selected directory. The working directory is passed as
process state, never through a shell. If no terminal is found, the status bar says
so; Settings → Desktop can pin an absolute terminal executable.

## About Millscale and diagnostics

**Help → About Millscale** (or the command palette, `Ctrl+K`) shows the approved
logo and tagline, the application version, the MIT license and copyright, links to
the GitHub repository and license, and the **Built with Rust** attribution list.
The list is generated from the resolved Cargo dependency graph, not maintained by
hand: 38 direct third-party runtime crates by default, or the full resolved graph
(251 crates for this build) with **Show transitive dependencies**. It reports each
crate's resolved version and SPDX license expression; click a row's open icon or
press Enter to visit its repository, homepage or crates.io page, and use
`Ctrl+C` to copy the selected row.

**Copy Info** copies a plain-text diagnostic summary: version, build revision and
channel, target, architecture, operating system, display backend (X11 or
Wayland), UI scale, theme, license and crate counts. It deliberately contains no
username, home path, hostname, address, environment variable, credential or
browsed path, so it is suitable for a GitHub issue. The footer confirms the copy.
Escape, the dialog's × and Close all dismiss the dialog without changing the
active pane, tab, history or selection. The crate list scrolls independently;
the mouse wheel over the dialog never moves the file panes.

## File operations

`F2` renames, `F7` creates a folder, `F5`/`F6` copy or move to the `TARGET →`
pane, `Ctrl+C`/`Ctrl+X`/`Ctrl+V` use the clipboard (including file URIs copied
from another application), and drag-and-drop between panes copies (hold `Shift`
to move). By default the command or the name prompt starts the operation
immediately. The optional **Settings → General → Confirm operations** dialog
summarizes the plan with item count/size before it starts (off by default).
A clean successful copy or move closes its completion report by default;
**Settings → General → Confirm closing reports** keeps it open until Close or
Esc, and failed or skipped results always remain visible. Long-running and
failed operations also post a desktop notification when
**Settings → General → Desktop notifications** is on (the default); the
in-window operation report remains authoritative for item-level results. If Millscale is killed during
an operation, the next launch reports that an operation was interrupted so it is
not mistaken for a success.

Existing destinations always produce a conflict dialog:
Replace, Skip, Keep both or Cancel. Work runs in the background with progress and
cancel; see [file-operations.md](file-operations.md).

`F8`/`Delete` moves to Trash; `Shift+Delete` permanently deletes. The sidebar
**Trash** item and `trash://` open a browseable Trash tab showing name, original
location, deletion date, size and type, with Restore (or just Enter on a row),
Restore to…, Delete permanently and Empty Trash. `Ctrl+Z` reverses the last
eligible rename/move/Trash/copy operation.

**Compress to ZIP**, **tar.gz** and **tar.zst**, and **Extract archive** are in the
context menu and palette. **Extract archive** also handles `.tar.bz2` archives and
plain `.bz2` files. Extraction rejects path traversal, links and unsafe entries
and uses a temporary destination.

## Removable devices, phones and cameras

The **Devices** sidebar section lists mounted local filesystems plus removable
media and GVFS phone/camera volumes. It is built on the auxiliary worker from
`lsblk` and `gio mount -li`, so a slow USB device cannot delay the window.

- Click a mounted device to browse it. Click an unmounted device to select it.
- Use **Mount device**, **Unmount device** and **Eject device** from the command
  palette or application menu. These run `udisksctl` (block devices) or GVFS
  (MTP/PTP) on the auxiliary worker with a 25-second deadline; PolicyKit and
  GVFS own privilege and authentication.
- MTP/PTP devices (Android phones, many cameras) appear as GVFS volumes; after
  mounting, browse them like any directory and copy with the normal operation
  pipeline.
- There is no automatic mount or continuous device polling. Reconnect the device
  or use the command that triggers a sidebar rebuild if a newly plugged device
  does not appear immediately.
- Errors name the device and reason (busy, not authorized, no filesystem, missing
  `udisksctl`/GVFS tooling) in the status line; nothing is mounted by guessing.

The manual hardware matrix is in
[`design/development/DEVICE-MATRIX.md`](../design/development/DEVICE-MATRIX.md).

## Network storage

The Network sidebar lists already-mounted SMB/CIFS, NFS, SSHFS, rclone and GVFS
locations. Existing mounts can be bookmarked and navigated like local paths.

**Connect to Server…** (command palette or application menu) opens the path bar
with an `smb://` prefix. Enter an SMB, SFTP, WebDAV (`dav://`/`davs://`) or FTP
location and press Enter. Millscale asks the desktop's GVFS layer (`gio mount`) to
create the mount; GVFS and the session secret service handle authentication and
store credentials in the desktop keyring. Millscale never receives, stores,
prints or writes a password. A URI that embeds a password (`user:secret@host`) is
rejected rather than logged. A successful mount is opened from
`/run/user/$UID/gvfs` and appears in Network.

**Disconnect from Server** unmounts the GVFS location containing the active
folder. Mount and unmount work runs on the auxiliary worker with a 25-second
deadline; a slow or unreachable server cannot freeze the UI. Errors name the
scheme/host and are shown in the status line. No background network scan is
performed by this command.

`Discover network shares…` (command palette or the application menu) performs one
user-initiated, bounded discovery pass:

- it always lists the SMB/NFS endpoints this machine already mounts and those
  configured in `/etc/fstab`, with their local mount points;
- it browses the local link for SMB hosts announced through multicast DNS
  (`avahi-browse`) and asks those hosts, plus configured SMB servers, for their
  anonymous share list (`smbclient -L`);
- it asks the NFS servers this machine already mounts or is configured to mount
  for their exports (`showmount -e`); it never sweeps an address range.

Every query has a two-second deadline, the whole pass is bounded to nine seconds,
`Escape` cancels and kills a running query, and output is capped. Only up to four
hosts are queried per pass. Results are ephemeral and are never written to disk.
No credentials are read, stored or sent: servers that require authentication are
reported as such. Choosing a mounted endpoint opens its local path; an unmounted
endpoint is explained rather than opened, because Millscale never fabricates a
GVFS mount.

## Wayland

On a Wayland session (or with `--backend wayland`) Millscale uses the native
xdg-shell/wl_shm backend; it does not require XWayland. Window lifecycle,
keyboard input, clipboard copy/paste, integer display scaling and output
information use the Wayland protocols directly. X11 remains available with
`--backend x11`. Drag-and-drop from/to other Wayland applications is implemented
but not yet verified end-to-end on the reference host; the clipboard is the
tested path. See `design/WAYLAND.md` for the exact verification status.

## Display scaling

- Millscale uses one logical coordinate space for layout, typography, icons,
  geometry, controls, dialogs, hit testing and thumbnails. Settings → Appearance
  → Display scale selects 100%–250%, or **Auto** reads `Xft.dpi` from the desktop
  (falling back to 100%). `--ui-scale N` overrides it for a run.
- At every factor the physical window keeps the requested size and the logical
  layout shrinks accordingly; fonts are rasterised at physical size and icons and
  controls scale with them. Thumbnails are requested at the physical box size,
  so a 200% display gets 2× pixels rather than an upscaled blur.
- Narrow logical panes stay readable: detail columns shrink and ellipsize instead
  of overlapping, and the tab strip and dialogs clamp safely. Screenshots at
  100%, 125%, 150%, 200% and 250% are recorded under
  `design/ui/implementation/session-09/`.
- Changing the scale immediately re-lays out the window, reloads the brand mark
  at the new physical size and invalidates thumbnail work.

## Window placement

Millscale saves the monitor identity, position, size, maximized/fullscreen state
and the normal geometry from before maximizing. Settings → Desktop chooses
**Restore previous**, **Primary display** or **Window manager**. A disconnected
monitor or changed arrangement is corrected on launch so the window cannot appear
entirely off-screen. Wayland compositors may choose position themselves; size and
state are still restored.

## Settings and session

`Ctrl+,` opens Settings. Changes are validated and saved automatically to
`$XDG_CONFIG_HOME/millscale/config`. The layout, divider ratios and every open tab
are saved on exit and restored on the next launch when Start location is **Last
session** and “Restore session” is enabled. See [workspaces.md](workspaces.md) and
[configuration.md](configuration.md).

## Safety

- File-changing commands run on background workers. The optional confirmation
  dialog can summarize a plan before it starts; temporary outputs are renamed into
  place, and a move never deletes its source before the destination has been
  committed.
- Trash is preferred. If a filesystem cannot provide a usable Trash, Millscale
  explains why and requires explicit approval before permanent deletion.
- Symlinks are handled as links; recursive deletion never follows a target.
- Copy preserves mode, timestamps, `user.*` xattrs, POSIX ACLs and hardlink
  identity within one plan. Ownership is attempted only where the kernel
  permits it, and `security.*`/`trusted.*` xattrs are never copied. The
  completion status names anything it could not preserve. Archive extraction
  skips links and refuses traversal.
- Open in Terminal is enabled but never modifies files. F4 opens the configured
  `editor`, then `$VISUAL`, then `$EDITOR`, and finally the desktop default
  application. It never evaluates shell syntax.
- The thumbnail cache is application-owned; a foreign or unwritable cache directory
  is never cleared and browsing continues without it.
- Malformed media returns a bounded error. Every decode runs in an isolated worker
  with kernel limits and a deadline; a crash or hang replaces the worker and never
  aborts the application.
