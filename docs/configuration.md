# Configuration

Millscale uses the XDG base directory specification. It never writes to the browsed
filesystem and has no network configuration.

| Path | Content |
|---|---|
| `$XDG_CONFIG_HOME/millscale/config` (or `~/.config/millscale/config`) | Validated settings and bookmarks |
| `$XDG_CONFIG_HOME/millscale/session` | Last layout, divider ratios, active/target pane, tabs and history |
| `$XDG_CACHE_HOME/millscale/thumbs/` (or `~/.cache/millscale/thumbs/`) | Application-owned thumbnail cache |
| `/tmp` | Nothing by default; only scripted runs with `--cache-dir` or `--dump` |

Writes are atomic: a unique temporary file in the same directory is fsynced and
renamed. A crash or full disk leaves the previous valid file intact. Corrupt or
old settings keys are ignored with a status message; defaults are used for invalid
values. Session records with missing directories skip those tabs, and fall back to a
fresh session if nothing is restorable.

## `config` format

The file is a small `key = value` format. Escape sequences in bookmark paths use
`%XX` for non-printable bytes, so non-UTF-8 filenames survive a round trip.

```ini
version = 1
start_location = last-session   # home | last-session | current
restore_session = true
show_hidden = false
sidebar = expanded              # expanded | rail | hidden
fkey_strip = true
density = normal                # compact | normal | comfortable
text_scale = normal             # small | normal | large
thumbnail_size = medium         # small | medium | large | extra-large
default_layout = dual-h         # single | dual-h | dual-v | triple | quad
image_thumbnails = true
video_thumbnails = true
frame_pct = 15                  # 5..90; representative video frame
prefetch_rows = 3               # 0..12
workers = 3                     # 1..8; applies after restart
meta_workers = 4                # 1..16; applies after restart
cache_mb = 256                  # 16..4096; applies after restart
diagnostics = false
bookmark = /home/user/Pictures
```

Unknown keys are reported, not silently guessed. Bookmarks are absolute paths only,
deduplicated and limited to 64. `default_layout` is the layout used for new sessions;
changing it does not rearrange the current window. `start_location` is authoritative
when there is no explicit `--left`/`--right`: Home opens the home directory, Last
session restores the saved session (when `restore_session` is on), and Current
directory opens the directory the application was launched from.

## Settings that apply immediately

Hidden files, sidebar mode, F-key strip, density, text size, thumbnail size,
image/video thumbnail toggles (already-decoded images of a disabled class are
hidden), frame position, prefetch rows, diagnostics, bookmarks and the session
layout apply to the running window. Decoder/metadata worker counts
and the disk cache budget require a restart because their pools are created at
startup; the Settings page says so.

## Environment variables

| Variable | Effect |
|---|---|
| `XDG_CONFIG_HOME` | Base for `millscale/config` and `session` |
| `XDG_CACHE_HOME` | Base for the thumbnail cache |
| `MILLSCALE_NO_CONFIG=1` | Ignore the config and saved session, and do not write them (isolated runs) |
| `MILLSCALE_DECODER_BIN` | Override the decoder-worker executable (tests/diagnostics only) |
| `MILLSCALE_WORKER_AS_MB` | Per-worker address-space limit in MiB (default 512; children only) |

`MILLSCALE_NO_CONFIG` is intended for reproducible screenshots/tests.

## Thumbnail cache

- Key: source path hash, source size/mtime, requested width/height and video frame
  position, with the decoder/cache version in the header.
- Validation: magic, version, header CRC over every header field (including codec,
  kind, duration and source dimensions), payload length, stored dimensions, payload
  CRC and source identity.
- Entry metadata: kind, duration, source dimensions and codec text are reused on a
  warm hit, so cached Quick Look metadata matches a fresh decode.
- Self-healing: corrupt, stale or incompatible entries are deleted and regenerated.
- Bounded: a byte budget with LRU eviction; one entry larger than the budget is not
  cached. Reads validate the header before allocating or reading the payload.
- Ownership: the cache root carries a `.millscale-cache` marker. Millscale refuses
  to sweep, evict or clear a directory without the marker (except a legacy directory
  that exactly matches the shard layout, which is adopted explicitly). Files and
  symlinks that are not Millscale cache entries are never touched.
- Multi-instance: unique `O_EXCL` temporary files and atomic rename; concurrent
  instances cannot observe partial entries.

An unwritable or foreign cache disables caching with a status message; browsing,
thumbnails in memory and previews continue to work. Use `--no-cache` to disable it
explicitly, and `--clear-cache` only with an application-owned directory. Deleting the
cache directory is always safe: entries miss and are regenerated; a new cache instance
recreates an owned directory.

## Decoder workers

Each decode runs in a Millscale-owned child process with kernel limits: 512 MiB
address space, 30/35 s CPU, no file writes, no core dumps and a 32-fd ceiling. The
parent enforces a 20 s wall-clock deadline, kills and reaps a hung or crashed worker,
and starts a fresh one for the next request. `workers` is the maximum number of
concurrent decoder processes; the content scheduler also refuses work beyond its
queue and memory permits. Diagnostics reports application RSS and aggregate
application + worker RSS separately.

## Clipboard

Clipboard integration is not implemented in this build. “Copy path” is disabled
with that reason rather than pretending to work.
