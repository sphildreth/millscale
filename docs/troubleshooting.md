# Troubleshooting

## Millscale exits immediately

- Run from a terminal and read stderr.
- Ensure `DISPLAY` points at a reachable X11 server (`xdpyinfo` should succeed).
  Native Wayland is not supported in this build; an XWayland session may work.
- Ensure a TTF font exists under `/usr/share/fonts`, `/usr/local/share/fonts`,
  `$XDG_DATA_HOME/fonts`, `~/.local/share/fonts` or `~/.fonts`. DejaVu, Liberation,
  Noto and FreeSans are recognised first; Inter and Open Sans are also accepted.
- If the window opens off-screen, use your window manager to move it; Millscale
  requests a 900×600 minimum and restores the previous session layout.

## The window is blank or content does not appear

- Expose events repaint the window. Try resizing it or pressing `Ctrl+R`.
- A location that cannot be read shows a pane-local error with the OS message
  (“Cannot open this location”). Permission errors are not empty directories.
- Very large directories enumerate first and paint the visible rows; wait for the
  pane footer to report the item count.

## Text or controls are too small on a HiDPI display

The X11 renderer assumes 100% logical scale and does not implement automatic
HiDPI or fractional scaling. Use **Settings → Appearance → Text size**
(small/normal/large) or the display server's own 1×/2× mode. Native HiDPI and
Wayland scaling are later milestones.

## Thumbnails are missing

1. The placeholder label says why: “Decoding…”, “Unavailable”, “File”, “Thumbnails
   off”, or a reason in Quick Look.
2. Check Settings → Media: image and video thumbnail toggles are on.
3. Check the status bar for a cache warning. A foreign or unwritable cache directory
   disables persistence; thumbnails still decode in memory.
4. Open Diagnostics from the status-bar chip or the command palette to see queue
   depth, decode errors and cache hit rate. It has no default shortcut; assign one
   in Settings → Keyboard Shortcuts if you want one.
5. `WMV1`, WMV3 and VC-1 are not claimed; 10-bit and 4:2:2/4:4:4 video is refused.
   Fragmented MP4, MOV, WebM/VPx and MPEG-TS are not supported. These report an
   explicit reason rather than a fake thumbnail.

## Quick Look says “No preview available”

- Text: the file may be binary (NUL bytes), a directory, or unreadable.
- Media: the decoder refused it (unsupported container/codec, dimensions too large,
  malformed data). The reason under the path is the decoder's bounded error.
- If the file is a symlink, the preview target is not followed; its type is shown
  instead. (Properties still reports the link's own metadata.)
- If the file is not a regular file (FIFO, socket, device), opening is refused.

## “File operations are disabled until the M3 safety milestone”

This is intentional. Rename, copy, move, mkdir, trash, permanent delete, paste and
undo/redo are reserved but disabled in this build. No source file is modified.
External editor (`F4`) and terminal (`F9`) launch are also disabled, with their own
reasons: they are not M3 file operations. Do not work around this with a modified
build unless you have reviewed and approved the M3 safety model.

## Settings or session did not persist

- Confirm `$XDG_CONFIG_HOME/millscale/` is writable. The status bar reports a save
  failure.
- Confirm `MILLSCALE_NO_CONFIG` is not set; it deliberately disables configuration
  and session writes for isolated runs.
- Settings are written atomically; a full disk leaves the previous file intact.
- If the session references directories that were removed, those tabs are skipped.
- Session restore requires `restore_session = true` **and** Start location = Last
  session. `--no-session` overrides both for a single run.

## Cache warnings

“Thumbnail cache is unavailable (not a Millscale-owned directory)” means the cache
path existed and contained unrelated data. Millscale will not adopt, sweep or clear
it. Point `--cache-dir` at a fresh directory or remove the old Millscale cache
directory yourself while the application is not running. `--clear-cache` is only
effective on a Millscale-owned cache.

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
