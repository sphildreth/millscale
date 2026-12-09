# Troubleshooting

## Millscale exits immediately

- Run from a terminal and read stderr.
- Ensure `DISPLAY` points at a reachable X11 server (`xdpyinfo` should succeed).
  Native Wayland is not supported in this build; an XWayland session may work.
- Ensure a TTF font exists under `/usr/share/fonts`, `/usr/local/share/fonts`,
  `$XDG_DATA_HOME/fonts`, `~/.local/share/fonts` or `~/.fonts`. DejaVu, Liberation,
  Noto and FreeSans are recognised first; Inter and Open Sans are also accepted.
  A corrupt candidate is skipped; if no face can be parsed, startup prints the
  reason instead of panicking.
- Window placement is restored from `millscale/window` when the placement policy
  is **Restore previous**. A disconnected monitor, changed arrangement or negative
  coordinates are clamped to an available display; use Settings → Desktop →
  Window placement = **Primary display** or **Window manager** to change the policy.

## The window is blank or content does not appear

- Expose events repaint the window. Try resizing it or pressing `Ctrl+R`.
- A location that cannot be read shows a pane-local error with the OS message
  (“Cannot open this location”). Permission errors are not empty directories.
- Very large directories enumerate first and paint the visible rows; wait for the
  pane footer to report the item count.

## Mouse side buttons do not navigate

- Millscale enables X11 buttons 8 and 9 as back/forward by default. Check the
  actual number with Settings → Desktop: click **Mouse back button**, press the
  side button, and the displayed number is saved. Do the same for forward.
- Left and right clicks are reserved and cannot be assigned. Buttons 4/5 are
  vertical wheel; assigning them deliberately replaces wheel-up/down for history
  navigation.
- Buttons 1–7 are also used by the window manager/desktop in some sessions. If the
  desktop consumes a side button first, configure the button in the desktop's
  input settings or choose another side button.

## Text or controls are too small on a HiDPI display

The X11 renderer does not yet scale the whole UI automatically. Thumbnail decode
requests do honour `Xft.dpi` (or Settings → Appearance → Display scale), so large
thumbnails stay sharp; text and control geometry still use logical 1× sizes. Use
**Text size** (small/normal/large) or the display server's own scaling. Full HiDPI
UI scaling and Wayland scaling are later milestones. Larger thumbnail presets are
independently configurable under Settings → Thumbnails.

## Thumbnails are missing

1. The placeholder label says why: “Decoding…”, “Unavailable”, “File”, “Thumbnails
   off”, or a reason in Quick Look.
2. Check Settings → Media: image and video thumbnail toggles are on.
3. Check the status bar for a cache warning. A foreign or unwritable cache directory
   disables persistence; thumbnails still decode in memory.
4. Open Diagnostics from the status-bar chip or the command palette to see queue
   depth, decode errors and cache hit rate. It has no default shortcut; assign one
   in Settings → Keyboard Shortcuts if you want one.
5. WMV1 keyframes are supported (P pictures and multi-slice/AIC streams are refused); WMV3/VC-1 keyframes are verified, but 10-bit and 4:2:2/4:4:4 video is refused.
   Fragmented MP4, MOV, WebM/VPx and MPEG-TS are not supported. These report an
   explicit reason rather than a fake thumbnail.

## Quick Look says “No preview available”

- Text: the file may be binary (NUL bytes), a directory, or unreadable.
- Media: the decoder refused it (unsupported container/codec, dimensions too large,
  malformed data). The reason under the path is the decoder's bounded error.
- If the file is a symlink, the preview target is not followed; its type is shown
  instead. (Properties still reports the link's own metadata.)
- If the file is not a regular file (FIFO, socket, device), opening is refused.

## A file operation was refused or failed

- Read the status line: it contains the OS error and whether the source was
  preserved. Copy/move never removes a source after a failed destination commit.
- Conflicts are normal. Choose Replace, Skip, Keep both or Cancel in the dialog.
  “Keep both” appends a number before the extension.
- A read-only destination, full filesystem, permission error or vanished source
  is reported; nothing is silently retried forever.
- If a directory move was merged and some children were skipped, the source is
  kept and the operation reports failure rather than deleting remaining data.
- Trash requires a same-filesystem freedesktop Trash. On an unsupported mount,
  Millscale explains the limitation and will not permanently delete without
  explicit approval.
- On a **read-only mount** (a server share or removable medium mounted `ro`),
  Trash cannot change anything. The status names the mount and confirms that no
  files were moved; nothing is partially trashed. Remount read-write or delete
  on the server if the change is intended.
- If the mount is writable but has no usable Trash root, the status names the
  root and the OS error, and still moves nothing. `Shift+Delete` remains the
  explicit permanent action when that is what you want.
- Permanent deletion cannot be undone. Undo covers rename, move, Trash, new folder
  and copy results where still safe. Redo covers rename, move, Trash and new
  folder; copy/archive results must be re-run manually.

## Archive preview is unavailable or too large

Archive browsing reads only the selected entry. Text previews stop at 512 KiB;
images stop at 8 MiB compressed and 8,000,000 pixels, and a decoder allocation
limit applies. The inspector labels anything larger instead of rendering it.
If the archive changed after it was listed, preview and extraction refuse rather
than use stale entry indices; reopen the inspector.

## Archive extraction refused an entry

Millscale rejects absolute paths, `..` traversal, NUL, escaping entries and
symlinks/hardlinks/devices/FIFOs. Entry count, per-entry size and total output
are bounded. Create a new archive or extract with a trusted tool after reviewing
the warning; do not disable the checks.

## A file operation dialog is blocking the window

The dialog is modal until you confirm, cancel or resolve a conflict. Progress
operations can be cancelled with `Esc`. No filesystem work runs on the UI thread,
so the process remains responsive even when the dialog is open.

## Settings or session did not persist

- Confirm `$XDG_CONFIG_HOME/millscale/` is writable. The status bar reports a save
  failure.
- Confirm `MILLSCALE_NO_CONFIG` is not set; it deliberately disables configuration
  and session writes for isolated runs.
- Settings are written atomically; a full disk leaves the previous file intact.
- If the session references directories that were removed or a disconnected mount,
  the tab is still restored and the scan worker reports the error; the rest of the
  window stays usable.
- Session restore requires `restore_session = true` **and** Start location = Last
  session. `--no-session` overrides both for a single run.
- Window geometry/state lives in `millscale/window`, separately from the session.
  A corrupt or newer record is ignored; placement falls back safely.

## Cache warnings

“Thumbnail cache is unavailable (not a Millscale-owned directory)” means the cache
path existed and contained unrelated data. Millscale will not adopt, sweep or clear
it. Point `--cache-dir` at a fresh directory or remove the old Millscale cache
directory yourself while the application is not running. `--clear-cache` is only
effective on a Millscale-owned cache.

## A bookmark is missing or has the wrong label

- Missing or disconnected targets remain in the list but are dimmed; availability
  is checked on a worker and may update a moment after startup.
- Rename or remove a bookmark from its right-click menu. This changes only the
  label/list entry; the directory is never renamed or deleted.
- If you hand-edit `config`, the path is the final token. Escape spaces in the path
  as `%20`; the label before it may contain ordinary spaces.
- Import reads GTK 3/4 and Nemo bookmark files once. If no file exists, the status
  line says nothing was found and no configuration is changed.

## Open in Terminal does nothing

- The status bar reports a missing terminal or a spawn error. Install
  `xdg-terminal-exec` or a common desktop terminal, or set an absolute executable
  in Settings → Desktop.
- The command requires an existing directory. A stale network path fails with the
  OS error instead of opening a shell in the wrong place.
- The terminal inherits the directory as process state; no shell command is built.
  If your terminal ignores its inherited working directory, use the configured
  override or report the terminal name and version.

## A removable device does not appear or will not mount

- The Devices section is a snapshot from `lsblk`/GVFS; reconnect the device or
  invoke a device command to rebuild the sidebar. There is no continuous poll.
- **Mount device** reports a missing `udisksctl`/GVFS helper or the PolicyKit
  error. Install `udisks2` and the matching GVFS backend; authentication is
  handled by the desktop, not by Millscale.
- "Device is busy" means a process still has files open. Close it and retry;
  Millscale never force-unmounts or powers off a busy device.
- Phones/cameras need their MTP/PTP mode enabled and the GVFS MTP backend
  installed. Unlocking the device is often required before it appears.
- A mount that cannot complete within 25 seconds is cancelled and reported as a
  timeout; the worker is not left running.

## Connect to Server fails or hangs

- The status line reports the GVFS error when authentication, DNS or the server
  fails. SMB/SFTP/WebDAV/FTP support comes from the installed GVFS backends; a
  minimal install may need the matching `gvfs-*` package.
- If the `gio` command is missing, Millscale reports that GVFS tools are not
  installed instead of pretending the location is a local directory.
- A credential prompt is handled by the desktop GVFS agent and stored in the
  session keyring. Millscale rejects a password embedded in the location string
  and never writes credentials to its config or logs.
- A connection that cannot start within 25 seconds is cancelled and reported as
  a timeout; the worker is not left running. Retry after the network or the
  credential dialog is available.
- `Disconnect from Server` only applies when the active folder is a GVFS mount
  under `/run/user/$UID/gvfs`; a manual `/mnt` mount is unmounted with the OS
  tools that created it.

## An administrator change is not authorized

- The administrator mode/owner commands run a fixed system tool through
  `pkexec`, so the desktop PolicyKit agent must be available and the user must
  authorize the prompt. Dismissing it changes nothing.
- The mode accepts only three octal digits (000–777); setuid/setgid/sticky are
  deliberately not offered. The owner field is `user` or `user:group`.
- These commands target exactly one item. The ordinary journaled
  **Change permissions…** path remains the default for files you own.
- Administrator rename refuses an existing target and delete refuses
  directories; delete is permanent and never uses Trash. Undo of an admin
  mode/owner/rename/ACL/xattr may prompt for PolicyKit authorization again.
- Only `user.*` extended attributes are accepted; capability
  (`security.capability`) editing is deliberately not offered.
- No password is read by Millscale; the PolicyKit agent owns authentication.

## No desktop notification appears

- Notifications are on by default; check **Settings → General → Desktop
  notifications**. Short successful operations deliberately do not notify.
- A notification requires a session bus (`DBUS_SESSION_BUS_ADDRESS`) and a
  notification daemon. Without one, the operation report and status line still
  show the result; nothing is lost.
- The notification repeats only the summary the in-window report already shows;
  it never contains file contents.

## Startup says a previous operation was interrupted

- This is the crash marker: the process ended before an operation reached a
  terminal result. The affected files may be partially changed; review them and
  use the operations report/undo where available.
- The marker contains only the operation kind, item count and pid; it is removed
  after it is reported. If you see it repeatedly, keep the terminal output and
  report the operation and filesystem.

## Performance looks wrong

- Use Diagnostics (status-bar chip or command palette) or `--dump FILE` for measured
  data: enumeration, listing paint, first thumbnail, viewport completion, frame
  p50/p95/p99, decode times, cache hit rate, RSS and CPU.
- Report cold source cache, cold thumbnail cache and warm cache separately.
- A first visit to a large directory performs enumeration; later visits are warm.
- With 3 decoder workers on a 3000-item mixed gallery, cold generation is expected
  to use multiple CPU cores. Idle settled CPU should return to near zero.
- Diagnostics reports application RSS and aggregate application + worker RSS
  separately; a worker has a hard 512 MiB address-space limit by default.
- Worker crashes, timeouts and restarts are counted in the diagnostics panel. A
  single fault should recover on the next request; repeated restarts indicate a
  poisoned file or a missing `decoder-worker` binary.
- The F-key strip, diagnostics sampling and sidebar devices do not poll the
  filesystem continuously; there is no background indexer.

## Stale temporary files

An interrupted copy, archive write or batch rename can leave a hidden
`.name.millscale-PID-N.tmp` or `.millscale-rename-PID-...` sibling. Run
**Clean temporary files…** from the command palette or the File menu on the
affected folder. Millscale only considers regular files owned by you, older
than an hour, whose recorded process is gone; it never follows symlinks, scans
one directory at a time, and always asks before the permanent delete.

## A background worker failed

Directory scans, metadata batches, previews and file operations run on
GUI-owned threads. A panic in one of those threads is caught and reported in
the status bar; it does not abort the process, and the pool's remaining workers
keep serving requests. A request that stays inside the kernel for more than
five minutes is reported as stalled instead of waiting silently. Linux cannot
preempt a blocked syscall, so closing and reopening the tab (or restarting
Millscale) is the recovery path if every worker is stuck.

This is containment for programming faults, not a hostile-input boundary.
Untrusted media still runs in the isolated decoder process described below.

## A worker was terminated / restarted

Decoding runs in an isolated child process. A malformed or hostile file that hangs,
aborts or exhausts the worker's address space is reported as a bounded decode error;
the worker is killed and replaced before the next request. The application itself
stays up. Worker crashes, timeouts and restarts are visible in diagnostics.

If every decode fails with “decoder worker unavailable”, rebuild the workspace
(`cargo build --release --bins`). The application also re-executes itself with
`--decoder-worker`, so `cargo run --release` works without a separately installed
helper. A stale sibling worker older than the application binary is ignored.

## A panic message appeared on stderr

A contained decoder panic is reported as a decode error; it is a defect worth
reporting with the file's format and the exact message. Do not upload personal media;
reproduce with a synthetic file if possible.

## Reporting a problem

Include:

- Millscale commit and `rustc -Vv` / `cargo -V`,
- kernel and display server (`echo $DISPLAY`, `xdpyinfo`),
- exact command and steps,
- whether source and thumbnail caches were cold or warm,
- the diagnostics panel contents or `--dump` JSON with personal paths redacted.

Never attach personal media, unredacted directory listings or extracted thumbnails.
