# File operations

Millscale performs file changes on background workers. The UI never blocks on a
rename, copy, move, Trash move, archive operation or recursive delete.

## Commands

| Shortcut | Command | Notes |
|---|---|---|
| `F2` | Rename | Prompts for a new name; the extra confirmation is opt-in |
| `F5` | Copy to destination pane | Destination is the `TARGET →` pane |
| `F6` | Move to destination pane | Source is removed only after the destination is committed |
| `F7` / `Ctrl+Shift+N` | New folder | Creates in the active directory; the extra confirmation is opt-in |
| Palette | New file… | Creates an empty file in the active directory |
| Palette | Duplicate | Copies the selection in place with a collision-safe name |
| Palette | Create link… | Creates a symbolic link; the target may be absolute or relative |
| Palette | Change permissions… | Sets 000–777 mode bits; ownership, setuid and setgid are not changed |
| Palette | Change permissions/owner as administrator… | One item; runs `/usr/bin/chmod` or `/usr/bin/chown` through PolicyKit; no shell; journaled |
| Palette | Rename/Delete as administrator… | One item; `mv --no-clobber` / `rm -f` through PolicyKit; delete is permanent and refuses directories; rename journaled |
| Palette | Edit ACL / extended attribute… | One item; `setfacl -m` / `setfattr` for `user.*` through PolicyKit; old ACL/xattr captured for undo; capabilities not offered |
| `F8` / `Delete` | Move to Trash, or permanent if configured | Recoverable by default; Settings → General can make Delete permanent |
| `Shift+Delete` | Delete permanently | Explicit irreversible action |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste | Internal files or a foreign `text/uri-list`; paste targets the active pane |
| `Ctrl+Z` | Undo | Reverses the last eligible rename/move/Trash/copy operation |
| Palette / Enter in Trash | Restore from Trash | Restores the selected Trash entries to their original paths, with the conflict workflow |
| Palette | Restore Trash item to… | Restores the selected Trash item into a chosen directory |

| Drag out → *Move* (accepted by target) | Finish drag as move | Originals go to Trash by default; **Settings → Desktop → Drag-out move** can make this permanent |

Drag a row onto another pane to copy it; hold `Shift` while dropping to move it.
Dragging a directory onto the Bookmarks section still adds a bookmark.

When another application accepts an outgoing drag as a **move**, Millscale has
already handed over its copy, so finishing the gesture means getting rid of the
originals. That disposal is an ordinary background file operation with progress,
cancellation and undo — Trash by default, permanent only if you set
**Settings → Desktop → Drag-out move** to **Delete permanently**. On X11, hold
`Shift` while dragging to propose Move (no modifier or `Ctrl` proposes Copy);
the target's successful `XdndFinished` action is authoritative. Copy, failed or
cancelled drops and timeouts leave the originals untouched.

The context menu and command palette expose the same commands. Settings → General
controls whether the Delete key moves to Trash or deletes permanently, and whether
Trash/Network appear in the sidebar; `Shift+Delete` is always permanent.

Opening a directory (or pressing refresh) selects the first row of the sorted
view, including when folders are listed first. A later background refresh (a
file appearing or changing in the directory) keeps the **whole multi-selection**.
Batch commands such as `F8`/Delete, Copy, Move and archive creation act on every
selected item, not only the cursor.

## Confirmations and conflicts

Starting a command, or supplying the name in a rename/new-folder/archive prompt,
is the confirmation in the default flow: the operation starts immediately.

The optional second dialog is enabled by **Settings → General → Confirm
operations** (`confirm_operations` in the config file, off by default). When it
is on, every plan is summarized before it starts: action, item count, total size
when known, and the destination. Cancel is always available and performs no
filesystem change. The same setting covers every operation, including Move to
Trash, `Shift+Delete`, Empty Trash and Delete from Trash.

Destination conflicts always ask for a decision, whichever way the setting is
set. Copy/move never silently overwrites. In the conflict dialog, `Shift+R`,
`Shift+S` and `Shift+K` apply Replace, Skip or Keep both to every remaining
conflict in the operation; plain `R`/`S`/`K` apply to the current one only.

When a destination already exists, Millscale asks for a decision:

- **Replace** — remove the existing destination and commit the new item.
- **Skip** — leave the destination and skip that item.
- **Keep both** — create a unique name such as `photo (1).jpg`.
- **Cancel** — stop further work.

The worker asks as conflicts are encountered. Earlier completed items remain
completed; the final status reports completed, skipped and failed work. A
cancelled move does not delete a source that has not been committed.

## Operation queue and report

While one operation runs, a new plan is queued instead of replacing it (at most
eight waiting entries; overflow is refused with a message). When the active
operation finishes, the queue is shown as a per-item report: completed, skipped
and failed rows with a reason. `Retry failed` starts a new plan containing only
the failed copy/move items; completed items are not repeated. Closing the report
starts the next queued operation.

A copy or move where every item completed and none was skipped or failed closes
its report automatically by default, records the completion summary in the
status bar and lets the next queued operation start. Enable **Settings → General
→ Confirm closing reports** (`confirm_operation_close = true`) to keep the report
open until **Close** or Esc. Failures and skipped results always remain visible,
whatever this setting is.

The report is process-local: a crash loses queued entries, and the existing
staging rules still guarantee that no partial destination is published.

## Safety rules

- Copy and cross-filesystem move write to a unique temporary sibling and rename
  into place; a partial file is never published under the final name.
- Same-filesystem move uses `rename`; a source is removed only after a
  cross-filesystem copy has been committed.
- Symlinks are copied/deleted/moved as links. Recursive delete does not follow a
  symlink target.
- Non-UTF-8 names are passed through as raw path bytes.
- Copied files and directories preserve mode bits, access and modification
  times, `user.*` extended attributes, POSIX ACLs and hardlink identity within
  one copy plan. Ownership is preserved only where the kernel permits `chown`;
  the completion status reports ownership it could not preserve. `security.*`,
  `trusted.*` and unknown `system.*` xattrs are never copied, and the skipped
  count is reported.
- A copy into the source tree itself is refused.
- Trash uses the freedesktop layout. Home-filesystem items use
  `$XDG_DATA_HOME/Trash`; other local mounts use `.Trash-$uid` on the mount. If a
  filesystem cannot provide a same-filesystem Trash, Millscale explains the
  limitation and requires an explicit permanent-delete confirmation. It never
  silently falls back to permanent deletion.
- A read-only mount cannot provide a Trash and cannot be modified. F8/Delete
  reports the mount and moves nothing; a multi-selection is refused before the
  first rename instead of being partly trashed. A writable mount without a usable
  Trash root is reported with that root and the OS error, again with no partial
  move; `Shift+Delete` is the explicit permanent action when it is appropriate.
- Trash records include the original path and a deletion timestamp in local
  wall-clock time (`YYYY-MM-DDThh:mm:ss`), and the Trash view displays and
  sorts that local date. Millscale
  refuses to treat a foreign directory as its Trash. **Empty Trash clears the
  home Trash only**; mounted Trash entries are browsable and must be deleted
  individually. Emptying removes each item together with its `.trashinfo`
  record (the record only after the item is gone), then removes leftover
  orphan records. If the home Trash `files` or `info` entry is missing, is
  not a directory, or is a symbolic link, Empty Trash refuses with an error
  rather than follow the link into an arbitrary tree.

## Undo

Undo reverses **one operation group** — the most recent eligible command, not
everything done since launch. Repeated `Ctrl+Z` walks backward one group at a
time. `Ctrl+Shift+Z` redoes the group most recently undone.

- rename → rename back, and redo renames it again
- move → move back, and redo moves it again
- Trash → restore from Trash, and redo trashes it again (a new `.trashinfo`
  record and deletion date are written)
- new folder → remove if still empty, and redo recreates the empty folder
- copy/archive extraction → remove the copied item if still present

Copy, archive creation and archive extraction are undo-only in this version:
redo is deliberately not offered because replaying them would re-read sources
that may have changed. The status line says so when such a group is undone.
Permanent deletion and merged-directory moves are not claimed as reversible.
Undo history is bounded (32 groups / 8192 actions); a very old group is forgotten
rather than growing memory forever. A partial failure reports how many actions
were reversed and does not pretend the whole group succeeded.

## Batch rename

Select two or more items and run **Batch rename…** (`Shift+F2`, the context menu
or the palette). The form shows a live old → new preview and refuses to commit
until every row is valid.

- Pattern tokens: `{name}` (name without extension), `{ext}` (extension without
  the dot) and `{n}` (sequence number). Literal braces are written `{{` and `}}`.
  Example: `{name}-{n}` turns `photo.jpg` and `sea.jpg` into `photo-1.jpg` and
  `sea-2.jpg`.
- **Keep original extension** appends the original extension when the pattern
  does not contain `{ext}`.
- Duplicate targets, names that already exist, empty names, `/` and `.`/`..`
  are shown before commit and block it. A swap such as `a` → `b` and `b` → `a`
  is allowed because every source is staged through a temporary name first.
- Batch rename never overwrites an existing item and never moves between
  folders. UTF-8 names only; the form reports non-UTF-8 selections instead of
  renaming them lossily.
- The whole batch is one undo group. Copy/archive undo rules apply as described
  above.

## Archives

| Command | Behaviour |
|---|---|
| Compress to ZIP… | Selected files/directories → `.zip` |
| Compress to tar.gz… | Selected files/directories → `.tar.gz` |
| Compress to tar.zst… | Selected files/directories → `.tar.zst` |
| Extract archive… | Selected ZIP/TAR/tar.gz/tar.zst/tar.bz2, or a plain `.bz2` file → new folder |
| Inspect archive… | Browses the selected ZIP/TAR/tar.gz/tar.zst/tar.bz2 without extracting |
| Extract selected | From the inspector, extracts one file/folder (and descendants) to a new folder |

Extraction refuses absolute paths, `..`, NUL and escaping entries. Ordinary
mode bits and mtimes are restored; setuid/setgid are stripped. Internal
symlinks and hardlinks are recreated after lexical containment checks, while
absolute or escaping links, devices and FIFOs are skipped and reported in the
completion status alongside the extracted counts. Entry count, per-entry size
and total output bytes are bounded. Extraction occurs in a temporary directory and is renamed
into place; cancellation or failure removes the temporary tree. Archive
creation skips symlinks in this build and reports completion.

**Inspect archive…** lists entries from the central directory (ZIP) or headers
(TAR) without extracting anything, then lets you navigate folders and preview
the selected file. Listing is bounded to 10,000 entries; preview and selective
extraction have their own byte and pixel caps. A plain `.bz2` has no entry
index, so it is extract-only. See [Archives](archives.md) for the keys, preview
limits, bzip2 behavior and the archive-change refusal.

## File change notifications

The browser keeps scoped inotify watches on the directories the visible panes
are showing (bounded to 32 watches; never a recursive subtree). Creation,
deletion, rename and completed-write events are coalesced per directory over a
350 ms window and refresh affected tabs automatically. Directories that cannot
be watched are skipped quietly — a manual refresh (`Ctrl+R`) always works.
Network filesystems do not report changes made by other hosts through inotify,
and NFS attribute caching can delay them further; press `Ctrl+R` to re-read the
directory.

## Network storage

The Network sidebar lists already-mounted SMB/CIFS, NFS, SSHFS, rclone and GVFS
locations. Millscale does not mount shares itself, store credentials, or perform
background network discovery. Use the desktop/OS mount UI. Slow or disconnected
mounts run on workers; other panes remain usable.

**Manual locations**: `Add network location…` (context menu, palette) stores an
already-mounted absolute path in `config` (`network_path = …`) and pins it to
the top of the Network section; duplicates are ignored and the list is capped at
16. `Remove network location` removes the manual entry last clicked; discovered
mounts cannot be removed from the list.

**Unmounted remote locations are never fabricated**: navigating to `smb://`,
`nfs://` or similar schemes explains that the share must be mounted first and
points at the usual absolute paths (e.g. `/run/user/$UID/gvfs` or a manual
mount point) instead of pretending to browse it.
