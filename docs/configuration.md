# Configuration

Millscale uses the XDG base directory specification. It never writes to the browsed
filesystem and stores no network credentials.

| Path | Content |
|---|---|
| `$XDG_CONFIG_HOME/millscale/config` (or `~/.config/millscale/config`) | Validated settings, bookmarks and keyboard profile/overrides |
| `$XDG_CONFIG_HOME/millscale/session` | Last layout, divider ratios, active/target pane, tabs, history, per-tab sort/folders-first/thumbnail box and detailed-column widths |
| `$XDG_CONFIG_HOME/millscale/openwith` | Millscale-local custom Open With items (bounded catalogue, ADR 0029) |
| `$XDG_CONFIG_HOME/millscale/window` | Observed window geometry, state and monitor identity |
| `$XDG_CONFIG_HOME/millscale/workspaces` | Optional named workspace records (up to 32) |
| `$XDG_CONFIG_HOME/millscale/keyboard-shortcuts` | Optional versioned shortcut export/import document |
| `$XDG_CACHE_HOME/millscale/thumbs/` (or `~/.cache/millscale/thumbs/`) | Application-owned thumbnail cache |
| `/tmp` | Nothing by default; only scripted runs with `--cache-dir` or `--dump` |

Writes are atomic: a unique temporary file in the same directory is fsynced and
renamed. A crash or full disk leaves the previous valid file intact. Corrupt or
old settings keys are ignored with a status message; defaults are used for invalid
values. Session records with missing directories are opened anyway; the scan worker
reports the error and the pane stays interactive. A declared newer session format
is rejected as a whole, while unknown/malformed individual lines are skipped.

## `config` format

The file is a small `key = value` format. Escape sequences in bookmark paths use
`%XX` for non-printable bytes, so non-UTF-8 filenames survive a round trip.

```ini
version = 3
activation = system
theme = graphite
contrast = auto
start_location = last-session
restore_session = true
show_hidden = false
sidebar = expanded
fkey_strip = true
density = normal
text_scale = normal
thumbnail_size = medium
thumbnail_preset.small = 112x84
thumbnail_preset.medium = 150x112
thumbnail_preset.large = 186x140
thumbnail_preset.x-large = 221x166
thumbnail_preset.xx-large = 320x240
ui_scale = auto
folders_first = true
trash_visible = true
network_visible = true
delete_key_permanent = false
confirm_operations = false
confirm_operation_close = false
notifications = true
dnd_move_source = trash
window_placement = restore
mouse_back_button = 8
mouse_forward_button = 9
terminal = /usr/bin/kitty
editor = /usr/bin/vim
default_layout = dual-h
image_thumbnails = true
video_thumbnails = true
frame_pct = 15
prefetch_rows = 3
workers = 3
meta_workers = 4
worker_mem_mb = 1536
cache_mb = 256
diagnostics = false
bookmark = Pictures /home/user/Pictures
bookmark = /home/user/Downloads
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
is `small`, `medium`, `large`, `x-large` or `xx-large`; `default_layout` is
`single`, `dual-h`, `dual-v`, `triple` or `quad`; `keyboard_profile` is
`millscale`, `classic-commander`, `linux-desktop` or `custom`; `keyboard_base` is
one of the three built-in profiles. `frame_pct` is 5–90; `prefetch_rows` 0–12;
`workers` 1–8; `meta_workers` 1–16; `worker_mem_mb` 128–8192; `cache_mb` 16–4096.
`worker_mem_mb` is a hard aggregate `RLIMIT_AS` budget for all decoder workers;
the effective per-worker limit is the ceiling divided by `workers` (with a 32 MiB
worker minimum). It applies after restart. `ui_scale` is `auto` or
1.0–2.5 (`100%`–`250%`); `window_placement` is `restore`, `primary` or `manager`;
`trash_visible`, `network_visible`, `delete_key_permanent`,
`confirm_operations`, `confirm_operation_close` and `notifications` are
booleans. A permanent Delete key still leaves `Shift+Delete` permanently bound.
`confirm_operations` defaults to false: operations start as soon as the command
or name prompt is accepted. Setting it to true restores the extra summary dialog
before each file change; destination-conflict decisions still always prompt.
`confirm_operation_close` defaults to false: a copy or move in which every item
completed and nothing was skipped or failed closes its operation report
automatically, records the completion summary in the status bar and lets the
next queued operation start. Setting it to true keeps that report open until
**Close** or Esc. Failed and skipped results always retain the report regardless
of this setting. `notifications` defaults to true and sends a desktop
notification when an operation takes at least two seconds or has failed items;
it does not change the operation-report completion policy.
`dnd_move_source` is `trash` (default) or `permanent` and decides what happens
to Millscale's own files when another application accepts an outgoing drag as a
move. `trash` keeps the result recoverable; `permanent` is true `mv` semantics
and must be chosen deliberately. An unrecognised value is reported and falls
back to `trash` — it is never upgraded to the irreversible option. On X11,
holding `Shift` proposes Move while no modifier or `Ctrl` proposes Copy; a
successful finished Move is required before this setting can dispose of the
originals. On Wayland the source offers both actions and the compositor/target
selects the accepted one.
`mouse_back_button` and `mouse_forward_button` are button numbers 2–255;
defaults are 8 and 9. Wayland maps Linux `BTN_SIDE`/`BTN_EXTRA` (0x113/0x114) to
the same 8/9 defaults, and Settings captures either backend's button numbers. A
duplicate pair is corrected to forward=9 with a warning.
`contrast` is `auto`, `normal` or `high`. `auto` selects the High Contrast
palette when `GTK_THEME` contains `HighContrast` or `MILLSCALE_HIGH_CONTRAST`
is set; `normal` never overrides the selected theme. `terminal` and `editor`
are absolute executable paths. Preset dimensions are `WIDTHxHEIGHT` in logical
pixels, each 48–512. The final empty override deliberately leaves Diagnostics
unassigned. Inline comments are not supported; lines beginning with `#` are
ignored.

Unknown keys are reported, not silently guessed. A bookmark is
`bookmark = <label> <absolute path>`; the path is always the final token and
spaces inside it are `%20`-escaped. The label may contain literal spaces and is
display text only. A version 2 single-token bookmark is read as a path and gets a
derived label. Duplicate paths are rejected and the collection is limited to 64;
order is file order. Keyboard overrides are keyed by stable command id; the empty
value deliberately unbinds a command. Version 1/2 files load unchanged with safe
defaults for the new fields. A malformed line or override is ignored with a
warning and the rest of the configuration is preserved. `default_layout` is the
layout used for new sessions; changing it does not rearrange the current window.
`start_location` is authoritative when there is no explicit `--left`/`--right`:
Home opens the home directory, Last session restores the saved session (when
`restore_session` is on), and Current directory opens the directory the
application was launched from.

### Custom actions (`action =`)

A custom action is one line:

```text
action = <escaped name> <escaped program> <escaped arguments>...
```

Elements are percent-escaped like paths (a space is `%20`, a literal percent is
`%25`); the placeholders may be written as plain whole elements:

```text
action = Slideshow %F %d
action = Archive list /usr/bin/viewer --start %f
```

- `%f` — the first selected path; `%F` — every selected path, in selection
  order, one argv element each; `%d` — the active pane directory. `%f`/`%F`
  need a selection.
- A placeholder must stand alone as one element; writing `--file=%f` is
  rejected at load with a warning, because paths may contain spaces and `%`
  and are never re-parsed.
- Execution is direct `execve` of the program with the expanded argv and the
  active directory as working directory — **no shell is evaluated**, so `$()`,
  backticks, `;` and quotes are literal data, never commands.
- The program element must not contain placeholders. Actions are capped at 16
  and names at 64 characters; malformed, oversized or unsafe lines are rejected
  with a load warning and the rest of the configuration is preserved.
- Completion (or failure) reports the exit status and a bounded summary of
  stderr in the status bar. A long-running process keeps its launcher thread
  waiting; the UI is not blocked.

Open the picker from the context menu, the palette (`Run custom action…`) or
the command's configured shortcut.

### Custom Open With items

The Open With chooser writes custom items to
`$XDG_CONFIG_HOME/millscale/openwith`, separate from `config` and
`mimeapps.list`. The UI is the supported editing path. Each record is one
percent-escaped line and the file is bounded (64 KiB, 32 items, 8 KiB per
record). A version-1 line has one of these shapes:

```text
version = 1
item = id=1 kind=application application=viewer.desktop applies=mime:image%2Fpng
item = id=2 kind=command name=Slideshow command=viewer%20--slide%20%25F applies=any
```

- `kind=application` references a desktop-file ID. Millscale resolves its
  current name and `Exec` when loading; no desktop files are modified.
- `kind=command` stores a label and a command template. The template supports
  `%f`/`%u` (first selected path or URI, also inside one argument) and
  `%F`/`%U` (a whole argument expanded to every selected path or URI); `%%` is a
  literal percent sign. At least one file code is required. The command is
  tokenised without a shell, with no variable, `~` or glob expansion.
- `applies` is `any` or `mime:<escaped MIME type>`. Scope and ID are preserved
  when editing; remove and re-add an item to change its scope.

Adding from the manager has no file context, so those items apply to any file.
An item's scope is fixed once created; remove and re-add it to change scope.
Malformed, unknown, oversized or future-version content makes the catalogue
read-only with a visible warning and prevents Millscale from rewriting it. Valid
comments and unrelated records are preserved when an item is changed or removed.
Commands are run with the active pane directory as their working directory and
their spawn failures are reported in the status bar.

## `window` record

The separate `window` file stores the *observed* result, not a command:

```ini
version 1
x 3240
y 744
w 1200
h 800
state normal
normal 3240 744 1200 800
monitor DisplayPort-0
```

`state` is `normal`, `maximized` or `fullscreen`; `normal` is the geometry restored
when leaving those states. A missing, corrupt or newer record is ignored safely and
the configured placement policy is used. The application never restores entirely
off-screen: a removed monitor, negative-coordinate layout or changed arrangement is
clamped to an available display. On Wayland the compositor may choose position; size
and state are still restored. `window_placement = manager` delegates placement
entirely.

### Theme (`theme =`)

`theme` selects one of `graphite` (default), `light`, `midnight-commander`,
`breeze-dark`, `commander-classic` or `nordic`. It can also be changed live in
Settings → Appearance → Theme; see [themes.md](themes.md). Invalid values warn
and fall back to Graphite.

### File activation (`activation =`)

`activation` controls what `Enter`/double-click does to a file:

- `system` (default) — open it with the desktop's MIME association via
  `xdg-open`; directories still navigate.
- `preview` — open Millscale's native Quick Look.

`F3` always opens the native viewer and `Space` always opens Quick Look,
independent of this setting. Invalid values warn and keep the default.

## Settings that apply immediately

Mouse button assignments apply immediately after capture. Hidden files, sidebar
mode, F-key strip, density, text size, the default thumbnail
preset (applied to the active tab), display scale, image/video thumbnail toggles
(already-decoded images of a disabled class are hidden), frame position, prefetch
rows, diagnostics, bookmarks, folders-first for the active tab, terminal override,
keyboard profile and shortcut overrides apply to the running window. Editing a
preset's dimensions updates tabs that were using that exact preset; it never
rewrites an unrelated pane's continuously adjusted size. Window placement and
worker/cache limits apply after restart. The default layout applies to new
sessions; it does not rearrange the current window. The `--content-workers`, `--content-queue`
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
separately. The aggregate worker address-space ceiling is derived from
`worker_mem_mb` and is kernel-enforced through each worker's `RLIMIT_AS`; it is not
a scheduler estimate.

## Clipboard

File URI copy/cut and the four path-text commands are implemented through the X11
CLIPBOARD selection. URI copy/cut advertises `text/uri-list`, UTF-8/plain text and
the GNOME/KDE markers. Path-text commands advertise only text:

| Command | Content |
|---|---|
| Copy full path | Absolute selected paths |
| Copy filename | Bare entry names |
| Copy parent path | Distinct containing directories |
| Copy current directory path | Active pane's directory |

Multiple values are newline-separated in entry order. Valid UTF-8 is copied
literally; invalid bytes become `\xNN`; embedded newlines remain literal and are
therefore ambiguous in a multi-path list. No command reads or modifies a source
file. Paste is available for Millscale files and for external `text/uri-list`
clipboard content. External clipboard interoperability was checked with `xclip`;
drag-and-drop from other applications is not implemented in this build.

## Window, terminal and editor

The terminal is detected from `xdg-terminal-exec`, then common desktop terminals.
If `terminal` is set, that absolute executable is used. The directory is passed as
the child process's working directory; no shell command is constructed, and the
terminal starts the system-configured login shell. Missing executables and
unavailable directories are reported in the status bar.

F4 uses `editor` when it is set. Otherwise it resolves `$VISUAL`, then
`$EDITOR`, then the desktop default application. The configured value and both
environment variables are argv-safe executable names; Millscale never evaluates
shell syntax. A configured editor that is not absolute or not executable is
reported instead of silently launching something else.
