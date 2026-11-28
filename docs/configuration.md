# Configuration

Millscale uses the XDG base directory specification. It never writes to the browsed
filesystem and has no network configuration.

| Path | Content |
|---|---|
| `$XDG_CONFIG_HOME/millscale/config` (or `~/.config/millscale/config`) | Validated settings, bookmarks and keyboard profile/overrides |
| `$XDG_CONFIG_HOME/millscale/session` | Last layout, divider ratios, active/target pane, tabs, history, per-tab thumbnail size and detailed-column widths |
| `$XDG_CONFIG_HOME/millscale/keyboard-shortcuts` | Optional versioned shortcut export/import document |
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
version = 2
start_location = last-session
restore_session = true
show_hidden = false
sidebar = expanded
fkey_strip = true
density = normal
text_scale = normal
thumbnail_size = medium
default_layout = dual-h
image_thumbnails = true
video_thumbnails = true
frame_pct = 15
prefetch_rows = 3
workers = 3
meta_workers = 4
cache_mb = 256
diagnostics = false
bookmark = /home/user/Pictures
keyboard_profile = custom
keyboard_base = millscale
keyboard_override.file.rename = Ctrl+Shift+R
keyboard_override.tools.diagnostics =
```

Overrides are applied only while `keyboard_profile = custom`. A built-in profile
ignores `keyboard_override.*` lines; changing a shortcut in the application
switches to Custom automatically and keeps the selected built-in as its base.

Accepted values: `start_location` is `home`, `last-session` or `current`;
`sidebar` is `expanded`, `rail` or `hidden`; `density` is `compact`, `normal`
or `comfortable`; `text_scale` is `small`, `normal` or `large`; `thumbnail_size`
is `small`, `medium`, `large` or `extra-large`; `default_layout` is `single`,
`dual-h`, `dual-v`, `triple` or `quad`; `keyboard_profile` is `millscale`,
`classic-commander`, `linux-desktop` or `custom`; `keyboard_base` is one of the
three built-in profiles. `frame_pct` is 5–90; `prefetch_rows` 0–12; `workers`
1–8; `meta_workers` 1–16; `cache_mb` 16–4096. The final empty override
deliberately leaves Diagnostics unassigned. Inline comments are not supported;
lines beginning with `#` are ignored.

Unknown keys are reported, not silently guessed. Bookmarks are absolute paths only,
deduplicated and limited to 64. Keyboard overrides are keyed by stable command id;
the empty value deliberately unbinds a command. Version 1 files without keyboard
fields load unchanged and receive the Millscale profile defaults. A malformed
override is ignored with a warning and the rest of the configuration is preserved. `default_layout` is the layout used for new sessions;
changing it does not rearrange the current window. `start_location` is authoritative
when there is no explicit `--left`/`--right`: Home opens the home directory, Last
session restores the saved session (when `restore_session` is on), and Current
directory opens the directory the application was launched from.

## Settings that apply immediately

Hidden files, sidebar mode, F-key strip, density, text size, thumbnail size,
image/video thumbnail toggles (already-decoded images of a disabled class are
hidden), frame position, prefetch rows, diagnostics, bookmarks, keyboard profile
and shortcut overrides apply to the running window. The default layout applies to
new sessions; it does not rearrange the current window. Decoder/metadata worker
counts and the disk cache budget require a restart because their pools are created
at startup; the Settings page says so. The `--content-workers`, `--content-queue`
and `--content-mem-mb` switches override the scheduler for one run.

## Environment variables

| Variable | Effect |
|---|---|
| `XDG_CONFIG_HOME` | Base for `millscale/config` and `session` |
| `XDG_CACHE_HOME` | Base for the thumbnail cache |
| `MILLSCALE_NO_CONFIG=1` | Ignore the config and saved session, and do not write them (isolated runs) |
| `MILLSCALE_DECODER_BIN` | Override the decoder-worker executable (tests/diagnostics only) |
| `MILLSCALE_WORKER_AS_MB` | Internal worker-side address-space limit in MiB; the parent supplies it to each child (default 512) |

`MILLSCALE_NO_CONFIG` is intended for reproducible screenshots/tests.

## Thumbnail cache

- Key: source path hash, source size/mtime, source device/inode identity (when
  available), requested width/height and video frame position, with the
  decoder/cache version in the header.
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
concurrent decoder processes; the `--content-workers` switch overrides it for one
run. The content scheduler also refuses work beyond its queue and memory permits.
Diagnostics reports application RSS and aggregate application + worker RSS
separately.

## Clipboard

File URI copy/cut and path copy are implemented through the X11 CLIPBOARD
selection (`text/uri-list`, GNOME and KDE markers, and UTF-8/plain text). Paste
remains M3-gated and is disabled with that reason. Cross-application paste and
drag-and-drop are not verified in this build.
