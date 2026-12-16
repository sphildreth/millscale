# Technical specification — product foundation

This supersedes the early PoC SPEC as the proposed product contract. Existing code
is an experimental baseline, not evidence that every contract below is implemented.

## Architecture

```mermaid
flowchart TD
  UI[Commander UI and pane layout] --> APP[Application state and commands]
  UI --> BACKEND[Window and render backend: X11 first]
  APP --> IO[Filesystem and metadata workers]
  APP --> CONTENT[Shared content scheduler]
  IO --> SYS[Linux syscall boundary]
  IO --> IDX[Directory index and snapshots]
  CONTENT --> CACHE[Private thumbnail cache]
  CONTENT --> IMG[Native image decoders]
  CONTENT --> MEDIA[Native media engine]
  CONTENT --> GOV[Global budget and cancellation]
  MEDIA --> DEMUX[Selective container parsers]
  DEMUX --> DEC[Pure Rust picture decoders]
  DEC --> SCALE[Scale YUV then convert]
  APP --> OPS[Future safe file operations]
  OPS --> IO
```

| Imported component | Decision |
|---|---|
| `millscale-sys` | Keep measured syscall layer; audit unsafe contracts, EINTR, ABI and FD ownership. Linux x86_64 initially. Compare against safe std/rustix only if justified. |
| `millscale-io` | Keep enumeration/statx/walk and experimental copy primitives; no destructive UI until M3. |
| `millscale-index` | Keep arenas and virtualization; validate sort correctness and non-UTF-8 identity. |
| `millscale-media` | Retain independent library; current custom MP4 parser and Rust codecs. No GUI or FFmpeg types in public API. |
| `millscale-content` | Own scheduling, cache, decode admission and diagnostics across all panes. |
| `millscale-gui` | Retain X11/software renderer and event loop initially; separate portable state from backend. |
| `millscale-bench` | Keep repeatable benchmarks and synthetic fixtures. Not a production dependency. |

The workspace root currently builds both GUI and content library. Do not reorganize
Cargo packages, editions or dependencies until M0 succeeds; extract explicit crate
boundaries incrementally only when a measurable/testability need exists. The
standalone media crate is a good future library candidate; do not split repositories
or publish crates during foundation work.

## Pane and navigation contracts

- Stable `PaneId`, `TabId`/workspace IDs when needed, independent navigation generation,
  selected entry identities, sort/filter, view mode, viewport and history. Never use a
  UI position as identity. Default two panes; state supports one to four.
- One active pane receives keyboard input. Explicit target pane is independent of
  focus; in two-pane mode default to the opposite browsing pane. If missing or
  ambiguous, prompt before writes. Preview panes are not transfer targets.
- Recursive horizontal/vertical split model or equally simple fixed layout model;
  choose during M1. Cap at four visible panes initially. Hidden panes/tabs request no
  thumbnails. Stable selection across refresh and sorting.
- Metadata arrives asynchronously. Name sort can render immediately; size/date sort
  is globally correct only once relevant metadata is loaded. Label partial sorting
  and avoid jumping the selection. Treat unknown `d_type` and symlinks correctly.
- Preserve raw Unix pathname bytes end to end. A lossy rendering label must never
  become the identity or a file-operation operand.

## Content and scheduling contracts

- Snapshot identity: source path bytes + verified file identity/version (device,
  inode, size, high-resolution mtime/ctime as applicable), dimensions, orientation,
  decoder/cache schema and frame-selection policy. Do not rely solely on path hash.
- Distinguish file metadata (`statx`) from content header probes, cached thumbnails
  and cold decoding. Probe only on demand, with bounded reads. No audio decoding.
- Visible requests precede bounded directional prefetch; explicit preview priority
  must not starve other panes. Cancel queued jobs and discard results from stale
  generations; never claim an in-flight syscall or decoder was cancelled unless it was.
- One global queue, worker pool, cache budget and resident memory policy. Budget
  reservations are not hard memory limits. Count decoded pixels, parser tables,
  scratch memory, queued/in-flight/returned results, render buffers and cache overhead.
- Decode untrusted media within actual byte/frame/dimension/time limits. Image and
  video decodes run in a same-binary Rust worker process with kernel limits, a
  wall-clock deadline, bounded IPC and kill/reap/restart recovery; no separately
  installed tools. The release profile uses `panic=unwind`; process isolation, not
  `catch_unwind`, is the containment boundary for untrusted media. GUI-owned
  scan/metadata/preview/operation threads are a separate boundary: they catch
  panics, tolerate poisoned channels and report a stall, but a blocked kernel call
  is not preempted. Enforce hard limits and safe worker recovery before claiming
  hostile-input safety.
- Missing/unsupported/corrupt/budget-limited/cancelled/transient are distinct states.
  Retry transient failures with bounded backoff. Never retry indefinitely at idle.

## Native video

Keep `millscale-media::thumbnail` independent of the UI. Select a video track and a
representative random-access picture near the requested position; use codec init
metadata and decode all slices and required reference pictures. Prefer bounded
positional I/O. Scale planes before RGB conversion when valid. Honor color metadata,
range, chroma geometry, crop, sample aspect and rotation. A black-frame retry is
bounded. Preserve real timestamps and duration. No claim that all I pictures are
independently decodable.

MP4: current parser skips unrelated tracks, uses compact tables, and explicitly
rejects fragmented MP4. Validate offsets, counts, arithmetic and sample bounds.
Memory still scales with sample count; stream tables/compact further if measured.
ASF: index-based seek, bounded fallback for absent/bad indexes, packet reassembly,
preroll and timestamp semantics are required; no unbounded linear decoding. MKV/AVI
and new codecs are added according to inventory. Use FFmpeg only as dev oracle.

## Cache safety and reliability

Use a private app-specific XDG cache directory; never treat a user-supplied directory
as disposable. Avoid shared `/tmp` fallback without secure per-user ownership.
Validate owned cache namespace, strict filename grammar, file type, symlinks, sizes,
all header fields and payload checksum before trusting/deleting. Writes use exclusive
unique temporaries and atomic rename; protect concurrent instances. No recursive
clearing of arbitrary trees. Eviction tracks complete keys including dimensions;
cache must not exceed configured limits except documented bounded in-flight overhead.
No routine fsync of disposable cache entries unless justified; regeneration is safe.
Read-only sources, write failures degrade to memory, cache loss triggers rebuild.
Tests include symlink/path attacks, same-size replacement, corrupted lengths, concurrent
writers, multi-size keys, eviction, version mismatch and unwritable directories.

## Platform and I/O

Linux x86_64/X11 is the first validated target. Keep X11 and software damage rendering
until benchmarks justify changes. UI events and presentation are permitted; no
potentially blocking filesystem, font discovery, telemetry or cache I/O in steady
state on the UI thread. Audit startup work separately. Provide a Wayland backend
later; no renderer/framework rewrite merely for style. Font discovery must be portable.

Mounted NFS/SMB need isolation and per-mount backpressure. Do not prescribe unsafe
cache or soft-mount settings; `AT_STATX_DONT_SYNC` may be useful for display, not for
fresh destructive checks. A timed-out hard NFS operation can remain blocked in the
kernel. Bound abandoned workers and keep other panes operational; show errors/stale state.

## Command and keyboard contracts

`commands.rs` is the single command registry; `App::run_command` is the single
dispatcher and `App::command_reason` the single availability authority. `keymap.rs`
normalises X11 key events into profile-independent chords, resolves them through an
index rebuilt only on configuration change, and isolates text/modal contexts before
dispatch. Built-in profiles are immutable; user overrides are stored separately and
keyed by stable command id. Conflicts are detected, never silently resolved. Config
version 2 persists profile, custom base and overrides; version 1 loads with the
Millscale defaults. The help reference and Settings resolve the live map, so no
surface owns a second shortcut list. File clipboard copy/cut advertise
`text/uri-list` plus GNOME/KDE markers without reading file content. Pane
active/destination roles are explicit and textual; two-pane destination is implicit,
three/four-pane destination is user-designated. See [`keyboard.md`](keyboard.md) and
[ADR 0007](adr/0007-command-registry-and-keyboard-profiles.md).

## File operations (design only until M3)

Separate plan, validate, execute and report. Use directory-relative FDs, safe traversal,
identity revalidation and explicit conflict policy. Same-fs rename when semantically
valid; copy ladder probe per mount/source/destination, handle short writes, sparse
files, xattrs/ACLs, hardlinks, symlinks, ENOSPC, cancellation and races. Temporary
output + atomic commit where possible. Cross-device move deletes source only after
verified destination success/durability. Trash per applicable spec, no implicit permanent
delete. Fail closed on ambiguity. Explicit safety tests and review before enabling UI.

## Daily-driver feature contracts (R15–R24)

Status: M2 contracts are implemented. M3 core file operations, Trash, archives and
mounted-network browsing are implemented in Session 07; Wayland, external
drag-and-drop, watches, restore-to and network discovery remain open. Archive, trash and network
contracts remain proposed and do not enable M3 operations. Reconciliation,
current-state evidence and sequencing are in
[REQUIREMENTS-RECONCILIATION.md](REQUIREMENTS-RECONCILIATION.md).

### Bookmarks and sidebar locations

- A bookmark is `{label, path}`. The path is the only navigation operand; the
  label is display text and is never passed to a file operation. Paths keep raw
  bytes end to end and survive the `%XX` config escaping.
- Config version 3 stores `bookmark = <escaped label> <escaped path>`. A version-2
  single-token line is a path and receives a derived label. Duplicate paths are
  rejected, labels need not be unique, and the 64-entry bound remains.
- Bookmarks occupy the sidebar between Places and Devices. Missing targets remain
  visible, are visually distinct and explain themselves; availability is never a
  blocking `stat` on the UI thread. Opening in a new tab uses the tab model.
- Bookmark rename/remove/reorder never modifies the target directory. Optional
  GTK/Nemo import is explicit, read-only and confirmed by the user before saving.

### Sorting and per-pane view state

- Sort field, direction and folders-first are independent. Folders-first defaults
  on and is per-tab (therefore per-pane). The control is a field menu plus a
  direction toggle and a folders-first item; detailed-mode column headers sort and
  reverse the active column. The active field and direction are always indicated.
- Sorting applies to the complete filtered listing, never only the viewport.
  Stable selection identity and metadata-arrival re-sorts follow MS-031. Sort
  changes do not silently move the active pane or write to the browsed directory.
- Sort state and folders-first persist in the session record. The session format
  is versioned; the reader accepts version 2 and ignores unknown fields with a
  warning. A newer version is rejected as a whole, never half-interpreted.

### Thumbnail sizing and zoom

- Each tab owns a logical thumbnail box in device-independent pixels, stored as
  width × height. Presets `small`, `medium`, `large`, `x-large` and `xx-large` are
  editable logical boxes in configuration; a continuous slider, Ctrl+wheel over a
  pane and keyboard commands change only the active pane's box. The resulting box
  persists; the nearest preset is shown as the label. Hovering a pane never
  changes another pane.
- The decoded request size is `round(logical × ui_scale)`, clamped to the content
  worker's existing per-request bounds (8192 per side and 64 M output pixels at the
  time of writing; MS-111 keeps them documented and tested) and to scheduler
  queue/byte permits. `ui_scale` is derived from the X11 `RESOURCE_MANAGER`
  `Xft.dpi` resource (96 = 1.0) or an explicit setting; Wayland scale arrives with
  MS-203. A cap that prevents native-size display is reported, not hidden by
  upscaling.
- Thumbnail size is independent of `text_scale` and density. Cache keys include
  the requested width/height and source identity; changing size invalidates the
  affected entries without aliasing. Viewport scheduling, prefetch caps, cache
  byte budget, decoder limits and the aggregate memory ceiling apply unchanged.
- See [ADR 0011](adr/0011-adaptive-thumbnail-sizing.md).

### Clipboard path commands

- `clipboard.copy_path` (full path), `clipboard.copy_filename`,
  `clipboard.copy_parent` and `clipboard.copy_directory` are distinct registry
  commands available from context menus and the palette. `Ctrl+Shift+C` remains the
  default for full path and is subject to normal conflict validation.
- Clipboard text contains absolute paths for full path/parent/current-directory
  and bare names for filename, newline-separated for multiple selected entries and
  sorted by entry index. For multiple selections, parent path is the newline-
  separated list of distinct containing directories. No NUL truncation, no shell
  quoting, no source writes and no `text/uri-list` for text-only commands. Filename
  is disabled only when the selection is empty; ambiguity is explained rather than
  truncated.
- Filenames containing a newline make newline-separated lists ambiguous. This is
  documented; no different wire format is claimed.

### Window placement

- Persist the placement mode in configuration and the last normal geometry,
  window state, pre-maximise geometry and monitor identity in a separate versioned
  `window` record. Missing or invalid records fall back to the placement mode.
- On `restore`, apply the saved rectangle only if it intersects a currently
  available monitor with enough titlebar visible; otherwise reposition to the
  primary/nearest display. The application must never restore entirely off-screen.
- X11 requests position through `WM_NORMAL_HINTS` (`USPosition`) and state through
  EWMH; the window manager remains authoritative. Wayland compositors may ignore
  position: restore size/state only and document the behaviour. `manager` is the
  explicit delegation mode.
- See [ADR 0008](adr/0008-window-placement-persistence.md).

### Trash and deletion

- Implement the freedesktop.org Trash specification: `$XDG_DATA_HOME/Trash` for
  the home filesystem and `.Trash/$uid` or `.Trash-$uid` on other mounts, with
  `.trashinfo` records containing the URL-encoded original path and deletion date.
  Millscale must interoperate with other compliant file managers.
- Safe operations use directory-relative FDs, identity revalidation, atomic commit
  where possible and the MS-201 conflict workflow. Trash moves must be same-
  filesystem renames; there is no copy-and-delete fallback. Restore never
  overwrites without the conflict workflow.
- `Delete` defaults to trash; `Shift+Delete` always resolves to the permanent
  command. The delete-key setting changes the default binding only and the result
  is validated by the keymap conflict checker. The extra operation-confirmation
  dialog is opt-in (`confirm_operations`, default off) and, when enabled, states
  recoverability, item count and total size when known. Destination conflicts
  always prompt regardless of the setting. A copy or move with all items
  completed and none skipped or failed closes its completion report by default;
  `confirm_operation_close = true` retains the report until Close or Esc. Failed
  and skipped outcomes always retain it (ADR 0030).
- If no compliant trash exists for the source, the operation stops and explains
  why; permanent deletion requires explicit approval. Symbolic links are operated
  on as links (`lstat`/`rename`/`unlink`), never by following or recursively
  deleting their targets. See [ADR 0009](adr/0009-trash-and-deletion-policy.md).

### Trash view

- A configurable sidebar `Trash` item (default visible) opens a virtual listing of
  home and reachable mounted-filesystem trash entries. It shows original location,
  deletion date, size and type, and offers restore, restore-to, permanent delete
  and empty-trash through the standard commands and conflict workflow.
- Enumeration, size calculation and mount probing are asynchronous, bounded and
  cancellable. An unreachable mount is reported as unavailable; it is not scanned
  indefinitely and it never blocks the UI thread or other panes. Empty Trash is an
  explicit state, not an error.

### Archives

- Archive support is first-party and runs through the MS-201 plan/validate/execute/
  report pipeline. ZIP create/extract, TAR create/extract, tar.gz create/extract and
  tar.zst create/extract are the target set. ADR 0020 adds tar.bz2
  extraction/browsing and plain `.bz2` decompression; bzip2 creation is not
  offered. A format that cannot meet the pure-Rust/resource gates is documented
  as unsupported rather than delegated to an external tool.
- Extraction rejects absolute paths, `..` traversal, NUL and platform-specific
  path escapes; it does not create device nodes or FIFOs, does not restore
  setuid/setgid bits, restores ordinary mode bits and mtimes, and validates
  symlink/hardlink targets before creating anything. A link whose target leaves
  the extraction root is skipped and counted. Entry count, per-entry size, total uncompressed bytes, compression
  ratio, path depth and time are bounded. Limits are reported when hit.
- Overwrites use the conflict workflow. Output uses unique temporary entries plus
  atomic commit/rename so cancellation or failure leaves no partially trusted
  result. User-visible progress and cancellation state are explicit; no archive
  I/O runs on the UI thread. Browsing reads the index/central directory without
  extracting and keeps memory bounded.
- New crates are admitted only by the dependency policy: pure Rust, no native C/
  C++ codec or compression backend via default features, license/feature/build-
  script audit and THIRD_PARTY.md update. See [ADR 0010](adr/0010-native-archive-engine.md).

### Terminal and custom actions

- Open in Terminal resolves a terminal emulator without shell interpolation.
  Detection prefers `xdg-terminal-exec`, then a documented list of common
  terminals; an explicit user-configured argv list overrides detection. The
  working directory is passed as process state (`Command::current_dir`), never as
  a shell-quoted string. The terminal launches the system-configured login shell
  unless the user overrides it. Missing terminals and launch failures are
  reported.
- Custom actions are explicit user-defined argv templates with path placeholders
  (`%f` one path, `%F` all selected paths as separate argv entries, `%d` active
  directory). No shell evaluation, no plugin runtime, no dependency of core file
  management on user actions. Invalid actions are rejected at load time with a
  warning. See R13/MS-401/MS-210.

### Open With custom items

- The Open With chooser can add Millscale-local items from an installed
  application or a named command template. An item applies to all files or the
  detected MIME type of the file from which it was created. A matching installed
  application pin replaces the ordinary row and retains its default/recommended
  meaning; commands are additional rows.
- The manager is available from the chooser and the command palette. It can add,
  edit and remove items without a current file selection. Changing applicability
  requires removing and re-adding the item. Removal never removes an installed
  application or changes a system default.
- The catalogue lives at `$XDG_CONFIG_HOME/millscale/openwith`, separate from
  `mimeapps.list` and the general Millscale config. Writes are atomic, bounded
  and preserve comments and unrelated records; unparseable, oversized or
  future-version files are read-only. Installed-application references follow
  the current desktop entry and are unavailable when it disappears.
- Command templates use argv quoting, not a shell. `%f`/`%u` are the first path
  or URI and may appear within an argument; `%F`/`%U` occupy a whole argument
  and fan out; `%%` is a percent sign. At least one file code is required.
  Unknown field codes, empty programs and missing file arguments are rejected.
  Commands run with the active pane directory as working directory and report
  spawn failures in Millscale. See ADR 0029.

### Network locations

- Initial scope is operating-system-mounted storage. The Network sidebar lists
  existing `cifs`/`smb3`/`nfs`/`nfs4`/`fuse.sshfs` (and configurable additional)
  mounts plus reachable `/run/user/$UID/gvfs` mounts and user-entered absolute
  mount paths. Manual entry is always available.
- **Connect to Server** submits `smb://`, `sftp://`, `dav://`, `davs://` or
  `ftp://` to the desktop GVFS layer (`gio mount`) on the auxiliary worker.
  Authentication and credential storage are owned by GVFS and the session secret
  service; Millscale never stores a credential in configuration, never places one
  in argv or logs, and rejects a URI that embeds a password. A failed or timed-out
  connection is explained, not fabricated as a local directory. **Disconnect
  from Server** unmounts the GVFS mount containing the active folder.
- Discovery is user-initiated, bounded, cancellable and never periodic or
  continuous. Results are ephemeral until the user saves a location. Slow or
  unreachable mounts run on isolated workers with per-mount backpressure; other
  panes and the UI remain usable, and a kernel-blocked mount is reported as stale/
  unavailable rather than freezing the application.
- See [ADR 0012](adr/0012-network-storage-integration.md).

### Named workspaces

- A named workspace is a versioned copy of the session record stored in
  `$XDG_CONFIG_HOME/millscale/workspaces`; it never contains file contents.
  The store is bounded (32 records, names 1–64 characters, no control
  characters) and parsed line-tolerantly with a newer-version whole-file reject.
- Save/Restore/Rename/Delete commands use the central registry and a one-field
  prompt. Restore replaces the current panes/tabs/view state and starts fresh
  scans; a missing path becomes a pane error, not a crash. No filesystem object
  is modified.
- Automatic session save stays independent; saving a named workspace never
  overwrites the automatic session.

### Worker aggregate ceiling

- `worker_mem_mb` is a hard aggregate address-space budget for all decoder worker
  processes. Each worker's `RLIMIT_AS` is the budget divided by the worker count,
  clamped to 32 MiB–`worker_as_mb`; therefore `workers × per_worker ≤ effective
  aggregate`. The 32 MiB floor is explicit and raises a too-small configured
  budget rather than silently exceeding it.
- Scheduler permits remain estimates. Exceeding the kernel limit aborts only the
  child; the engine reports a contained failure and replaces the worker. See
  [ADR 0013](adr/0013-worker-aggregate-ceiling.md).

### Configuration and session versions

- Config version 3 adds labelled bookmarks, deletion policy/confirmations, Trash
  and Network visibility, editable thumbnail presets, display-scale override and
  window placement mode. Readers remain tolerant of older versions and unknown
  keys; writers emit validated values only.
- Session version 3 adds folders-first and the logical thumbnail box. The reader
  accepts the unversioned format as version 2, warns on unknown lines, and rejects
  a newer version as a whole. The `window` record is versioned separately.

## Security, privacy, telemetry

No privileged operation, unexpected network traffic, telemetry uploads, private media
in repo, or shell-interpolated arguments. Diagnostics remain local and redact paths
unless user explicitly exports them. Distinguish logical reads, physical reads,
application frame processing, compositor presentation and actual input latency.
Follow [PERFORMANCE.md](PERFORMANCE.md) and [ADR records](adr/README.md).
