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
  `catch_unwind`, is the containment boundary. Enforce hard limits and safe worker
  recovery before claiming hostile-input safety.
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

## Security, privacy, telemetry

No privileged operation, unexpected network traffic, telemetry uploads, private media
in repo, or shell-interpolated arguments. Diagnostics remain local and redact paths
unless user explicitly exports them. Distinguish logical reads, physical reads,
application frame processing, compositor presentation and actual input latency.
Follow [PERFORMANCE.md](PERFORMANCE.md) and [ADR records](adr/README.md).
