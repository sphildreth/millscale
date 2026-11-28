# Troubleshooting

## Millscale exits immediately

- Run from a terminal and read stderr.
- Ensure `DISPLAY` points at a reachable X11 server (`xdpyinfo` should succeed).
  Native Wayland is not supported in this build; an XWayland session may work.
- Ensure a TTF font exists under `/usr/share/fonts`, `~/.fonts` or
  `~/.local/share/fonts`. DejaVu, Liberation, Noto and FreeSans are recognised.
- If the window opens off-screen, use your window manager to move it; Millscale
  requests a 900×600 minimum and restores the previous session layout.

## The window is blank or content does not appear

- Expose events repaint the window. Try resizing it or pressing `Ctrl+R`.
- A location that cannot be read shows a pane-local error with the OS message
  (“Cannot open this location”). Permission errors are not empty directories.
- Very large directories enumerate first and paint the visible rows; wait for the
  pane footer to report the item count.

## Thumbnails are missing

1. The placeholder label says why: “Decoding…”, “Unavailable”, “File”, “Thumbnails
   off”, or a reason in Quick Look.
2. Check Settings → Media: image and video thumbnail toggles are on.
3. Check the status bar for a cache warning. A foreign or unwritable cache directory
   disables persistence; thumbnails still decode in memory.
4. Run with the status/diagnostics panel (`Ctrl+Shift+D`) to see queue depth, decode
   errors and cache hit rate.
5. `WMV1`, `WMV3`, VC-1, HEVC, AVI and MKV are not supported and will report an
   unavailable state rather than fake a thumbnail.

## Quick Look says “No preview available”

- Text: the file may be binary (NUL bytes), a directory, or unreadable.
- Media: the decoder refused it (unsupported container/codec, dimensions too large,
  malformed data). The reason under the path is the decoder's bounded error.
- If the file is a symlink, the preview target is not followed; its type is shown
  instead. (Properties still reports the link's own metadata.)
- If the file is not a regular file (FIFO, socket, device), opening is refused.

## “File operations are disabled until the M3 safety milestone”

This is intentional. Rename, copy, move, mkdir, trash, edit and terminal commands are
reserved but disabled in this build. No source file is modified. Do not work around
this with a modified build unless you have reviewed and approved the M3 safety model.

## Settings or session did not persist

- Confirm `$XDG_CONFIG_HOME/millscale/` is writable. The status bar reports a save
  failure.
- Settings are written atomically; a full disk leaves the previous file intact.
- If the session references directories that were removed, those tabs are skipped.
- `restore_session = false` disables restoration; `--no-session` overrides it for a
  single run.

## Cache warnings

“Thumbnail cache is unavailable (not a Millscale-owned directory)” means the cache
path existed and contained unrelated data. Millscale will not adopt, sweep or clear
it. Point `--cache-dir` at a fresh directory or remove the old Millscale cache
directory yourself while the application is not running. `--clear-cache` is only
effective on a Millscale-owned cache.

## Performance looks wrong

- Use `Ctrl+Shift+D` or `--dump FILE` for measured data: enumeration, listing paint,
  first thumbnail, viewport completion, frame p50/p95/p99, decode times, cache hit
  rate, RSS and CPU.
- Report cold source cache, cold thumbnail cache and warm cache separately.
- A first visit to a large directory performs enumeration; later visits are warm.
- With 3 decoder workers on a 3000-item mixed gallery, cold generation is expected
  to use multiple CPU cores. Idle settled CPU should return to near zero.
- The F-key strip, diagnostics sampling and sidebar devices do not poll the
  filesystem continuously; there is no background indexer.

## A panic message appeared on stderr

Decoder panics are contained and reported as decode errors. The application prints
at most a few internal-panic diagnostics per run. A contained decoder panic is not a
crash, but it is a defect worth reporting with the file's format and the exact
message. Do not upload personal media; reproduce with a synthetic file if possible.

## Reporting a problem

Include:

- Millscale commit and `rustc -Vv` / `cargo -V`,
- kernel and display server (`echo $DISPLAY`, `xdpyinfo`),
- exact command and steps,
- whether source and thumbnail caches were cold or warm,
- the diagnostics panel contents or `--dump` JSON with personal paths redacted.

Never attach personal media, unredacted directory listings or extracted thumbnails.
