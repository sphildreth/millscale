# Requirements reconciliation — daily-driver capabilities

Status: planning record, 2026-11-28; implementation followed in Session 04. The
gap analysis below was correct at the time and the M2 items (MS-109..MS-113) are now
implemented; M3 items remain design-only. See `development/SESSION-04.md` and
`development/SESSION-05.md` for measured evidence and the M0/M1/M2 closure record. This record originally changed no application behaviour. It
maps each requirement onto what exists, consolidates duplicates, records the
decisions that need an ADR, and defines backlog items with measurable acceptance
evidence. The authoritative task breakdown is in [ROADMAP.md](ROADMAP.md); the
product and technical contracts are in [PRD.md](PRD.md) and [SPEC.md](SPEC.md).

The repository contract is unchanged: M3 write operations remain unapproved.
Items marked M3 below are design-only until the Maintainer approves that milestone.

## 1. Method

1. Read `README.md`, `AGENTS.md`, PRD, SPEC, IMPLEMENTATION, ROADMAP, PERFORMANCE,
   `design/keyboard.md`, the design system/UX specification, ADRs 0001–0007 and
   Session records 01–03.
2. Inspected the current implementation for every claimed capability: command
   registry, keymap, configuration/session persistence, sidebar construction,
   sorting, thumbnail sizing and requests, clipboard paths, file-operation
   availability, X11 window creation and the content scheduler/cache.
3. Classified each requirement as **exists**, **partial** or **missing**. Only
   observed code behaviour counts as evidence; the roadmap status tables and
   Session records were treated as reported until confirmed in the source.
4. Mapped partial requirements onto existing backlog items where the acceptance
   criteria already cover the work. New IDs were created only where no existing
   item could be made measurable without changing its approved scope.
5. Recorded technical decisions that constrain future implementation as ADRs
   0008–0012. Unresolved product choices are listed in §9 and are not silently
   decided.

This is a planning artifact. It must not be cited as proof that a feature exists.

## 2. Baseline actually observed

### 2.1 Capabilities that already exist

| Area | Observed implementation |
|---|---|
| Bookmarks | `Ctrl+D` adds/removes the current folder; `bookmark = <absolute path>` in `config` version 2, deduplicated and capped at 64; sidebar `BOOKMARKS` section between Places and Devices; entries are dimmed with a "This folder does not exist" tooltip when unavailable; clicking navigates the active pane. |
| Sorting | Per-tab `SortKey` (Name, Size, Type, Mtime) and `desc`, persisted in the `session` file; sorts run over the whole listing with folders first; detailed-mode column headers sort and reverse on repeat; metadata-dependent sorts are globally correct once metadata streams in; selection is preserved across a re-sort (test `selection_is_preserved_across_sort`). |
| Thumbnail sizing | Four hard-coded presets (`ThumbSize::{Small, Medium, Large, ExtraLarge}`); per-tab size persisted as a 0–3 stop in the session `cols` record; a per-pane four-stop slider exists; `ZoomIn`/`ZoomOut`/`ZoomReset` commands exist; the content engine and cache key already take an arbitrary `(tw, th)` pair. |
| Clipboard (non-file) | `clipboard.copy_path` (`Ctrl+Shift+C`) copies the selected absolute paths, newline-separated, through X11 `CLIPBOARD` text; multiple paths are sorted by entry index; no source writes. |
| Commands | One registry (`commands.rs`), one dispatcher/availability authority, three immutable keyboard profiles plus overrides, conflict detection, palette/context menus/settings surfaces. Reserved commands exist for trash, permanent delete and terminal, but they report a disabled reason; no archive command exists yet. |
| Trash | No trash implementation. `Trash`/`PermanentDelete` commands exist and are disabled with "File operations are disabled until the M3 safety milestone". |
| Network | Devices are built from `/proc/self/mounts` but only local filesystem types are admitted; network mounts are not listed and there is no Network section. |
| Window placement | X11 window is created at a fixed `48,48`; size comes from CLI defaults. No geometry persistence, no monitor detection and no maximised/fullscreen restoration. |
| HiDPI | No automatic scale factor. Text size is a manual `small/normal/large` setting; the UX specification explicitly defers automatic HiDPI/fractional scaling. |

### 2.2 Observed gaps and defects relevant to the requirements

- The pane-header sort chip is hover-styled and shows a chevron, but no click
  handler consumes `Hover::SortLabel`; it is visually a dropdown that does nothing.
  Sorting is reachable only from detailed-mode column headers and palette-only
  `SortName`/`SortSize`/`SortDate` commands. There is no sort-by-Type command, no
  direction toggle and no folders-first control.
- `ZoomIn`/`ZoomOut`/`ZoomReset` write the global `cfg.thumb_size` and
  `apply_live_settings` overwrites **every** tab in **every** pane, contradicting
  independent per-pane sizing. The per-pane slider only changes the active tab.
- Bookmarks have no display name, reorder, explicit remove/rename surface,
  drag-and-drop add, or open-in-new-tab. Removal requires navigating to the folder
  and pressing `Ctrl+D` again.
- `Cmd::CopyPath` is the only path-text command; there is no filename, parent or
  current-directory variant. Multi-selection produced by `Ctrl+A` is not preserved
  across a directory refresh (tracked as remaining work under MS-031), which would
  make a path copy of a refreshed selection silently incomplete.
- The session parser fails closed on an unknown line (`_ => return None`). Adding
  sort/thumbnail/window fields to the session format without a versioned, tolerant
  reader would discard an existing session on upgrade; it also makes downgrade
  behaviour undefined.
- `sidebar_layout` calls `Path::is_dir()` for every bookmark while rendering and
  hit-testing, i.e. a UI-thread stat on every layout pass. MS-109 must cache the
  availability state and refresh it on a bounded worker instead of statting in the
  draw/hover path. Places are statted once when built at startup, which is
  permitted startup work but must not grow into per-frame I/O.
- Archives, terminal launch, trash policy, network locations and window placement
  had no implementation and only one-line roadmap rows before this reconciliation.

## 3. Gap matrix

| Requirement | Existing item(s) | Status today | Consolidated work | Milestone |
|---|---|---|---|---|
| 1. Bookmarks management | MS-103 (sidebar), config `bookmark` | Partial: add/remove current folder, persistence, unavailable styling | **MS-109** | M2 |
| 2. Independent sort field/direction/folders-first | MS-031 (sorting correctness) | Partial: field/direction state and header sorting exist; no working dropdown, direction toggle or folders-first control; persistence incomplete | **MS-110** (correctness stays MS-031) | M2 |
| 3. Configurable thumbnail size and zoom | MS-105 (progressive display), MS-111 new | Partial: presets, per-tab persistence, engine accepts arbitrary size; global-only zoom, no custom/XXL/continuous/Ctrl+wheel, no scale factor | **MS-111** | M2 |
| 4a. Archive compress/extract/browse | MS-201 (safe file operations) | Missing; M3-gated | **MS-204** (depends on MS-201) | M3 |
| 4b. Open in Terminal | MS-202 (desktop integration) | Command reserved and disabled | **MS-205** (depends on MS-202) | M3 |
| 4c. Custom actions | R13, MS-401 | Missing; no plugin runtime by contract | **MS-210**, extends MS-401 | M4/Later |
| 5. Window placement/geometry | MS-203 (window backend) | Missing | **MS-113** (X11 + format); Wayland part in MS-203 | M2 |
| 6. Copy path variants | MS-107 (clipboard actions) | Partial: full path only | **MS-112**, extends MS-107 | M2 |
| 7. Trash and permanent deletion policy | MS-201 (file operations) | Missing; commands disabled | **MS-207** (policy/confirmations), freedesktop engine under MS-201 | M3 |
| 8. Trash navigation/management | — | Missing | **MS-206** (depends on MS-201/MS-207) | M3 |
| 9. Network exploration | MS-202 (desktop integration), PRD R10 | Missing; local mounts only | **MS-208** (mounted locations), **MS-209** (bounded discovery) | M3 / M4 |

### 3.1 Duplicate consolidation

The requirements intentionally overlap earlier roadmap rows. The following
decisions avoid two competing sources of truth:

- **Sorting:** MS-031 remains the M1 *correctness* item (raw-byte identity, stable
  selection, metadata-complete ordering). MS-110 is the M2 *control and persistence*
  item. MS-110 may not weaken or duplicate MS-031 tests; it consumes them.
- **Thumbnails:** MS-105 remains the *performance* item (progressive display, huge
  directories). MS-111 is the *sizing model and interaction* item. Both must hold
  the same scheduler/cache budgets; MS-111 acceptance includes re-running MS-105
  measurements at the new maximum size.
- **Clipboard paths:** MS-107 already promised "copy path/name". MS-112 makes the
  command set explicit (full path, filename, parent path, current directory,
  multi-selection) and records the existing `Ctrl+Shift+C` default. MS-107 remains
  the umbrella and keeps the file-URI copy/cut acceptance.
- **Trash:** MS-201 owns the filesystem primitives and the freedesktop trash engine
  because it also owns rename/unlink safety, journals and conflict handling.
  MS-207 owns the user-visible deletion policy, confirmations and the
  no-silent-fallback rule. MS-206 owns browsing/restoring/emptying the Trash.
  MS-201's acceptance criteria are extended rather than creating a second
  file-operation engine.
- **Terminal:** MS-202 owns desktop integration (associations, drag/drop, paste,
  process launching). MS-205 adds only the terminal-specific command, detection and
  argv-safety evidence.
- **Window placement:** MS-203 owns the Wayland/X11 backend abstraction. MS-113
  defines and persists placement now on X11; the Wayland restore policy is an
  MS-203 acceptance addendum.
- **Custom actions:** R13/MS-401 already forbid a plugin runtime and approve
  explicit argv-based external actions. MS-210 turns that into a concrete data
  model; no new milestone or framework is introduced.
- **Network:** PRD R10 and MS-202 cover desktop integration. PRD already says
  mounted SMB/NFS browsing is in scope while native protocol implementations are
  not required. MS-208/209 implement that boundary; no new protocol stack is
  assumed.

## 4. Requirement reconciliation

Each subsection states what is missing, the decision taken, the authoritative
backlog item, and the evidence that will close it. Exact acceptance bullet lists
live in [ROADMAP.md](ROADMAP.md) so there is one authoritative checklist.

### 4.1 Bookmarks — R15 / MS-109

Current: path-only bookmarks with toggle-by-current-folder, ordered by insertion,
up to 64, visually dimmed when missing. The sidebar position already matches the
requirement (Places → Bookmarks → Devices).

Missing: user-visible add for an arbitrary directory, display names, reorder,
remove/rename UI, drag-and-drop add/reorder, open-in-new-tab, and an import path
from GTK/Nemo bookmarks.

Decision:

- Keep `config` as the store, version 3. A bookmark becomes
  `bookmark = <escaped label> <escaped path>`; a version-2 single-token line is
  migrated to a derived label (last path component, or the path text for `/`).
  Labels never affect the path operand and are never required to be unique;
  duplicate paths are still rejected.
- Adding a bookmark never stats/writes the target directory; availability is a
  best-effort display attribute refreshed off the UI thread (MS-032 constraints).
- Opening a bookmark uses the normal navigation path; "open in new tab" uses the
  existing tab model. Unavailable bookmarks remain visible and explain themselves.
  Bookmarks are ordinary absolute paths, so local directories, mounted local
  storage and mounted network shares are supported; availability follows the mount,
  not a private bookmark type.
- Optional import is an explicit, one-shot action reading the documented GTK
  bookmarks file and Nemo's bookmark file; it only reads and proposes entries for
  confirmation. It is not part of the default startup path.
- No directory rename/removal is implied by bookmark management; a test will
  assert that bookmark rename/remove leaves the target directory's inode, mtime and
  contents unchanged.

### 4.2 Sorting — R16 / MS-110

Current: per-tab field and direction, folders always first, column-header click
sorting, whole-listing sort, global metadata-aware re-sort, persisted field and
direction.

Missing: a working field control, independent direction control, folders-first
toggle, sort-by-Type command, per-pane persistence of folders-first, and a visible
indicator. The pane-header chip currently does nothing when clicked.

Decision:

- The control is a sort-field menu plus an adjacent direction toggle and a
  "Folders first" check item. In detailed mode, column-header clicks remain the
  shortcut and reverse direction on the active column. Selection stays stable and
  the viewport is not reset on every toggle; only an explicit new sort resets the
  cursor to the top, as today.
- `Folders first` is per-tab (therefore per-pane) state persisted in the session.
  Default remains on to preserve current behaviour.
- The session record gains a version line and unknown-field tolerance. Old
  sessions load with defaults; a newer session read by an older binary must fail
  cleanly to a fresh session rather than misinterpret fields.
- Keyboard commands become explicit: set field, toggle direction, toggle folders
  first, with defaults subject to conflict detection. `SortName`/`SortSize`/
  `SortDate` stay stable registry ids; `SortType`, `ToggleSortDirection` and
  `ToggleFoldersFirst` are added.
- Sorting still applies to the entire listing, not the viewport; metadata-unknown
  ordering and raw-byte names are covered by MS-031 tests. The selectable metadata
  set is the existing Name, Size, Type and Modified; adding a new column (owner,
  permissions, path, checksum, …) is a separate measurable data/UI change, not an
  implicit part of this item.

### 4.3 Configurable thumbnails — R17 / MS-111

Current: four hard-coded presets, per-tab stop persisted, per-pane four-stop slider,
global zoom commands, engine/cache support arbitrary `(tw, th)`.

Missing: presets user-editable in logical pixels, XXL, continuous slider,
Ctrl+wheel, keyboard step/reset that affects only the active pane, per-pane
persistence of the exact size, display-scale awareness and proof that the requested
decode matches the displayed size.

Decision:

- Replace the enum-only size with a per-pane **logical thumbnail box** in DIPs
  (width × height) plus five editable presets (`small`, `medium`, `large`,
  `x-large`, `xx-large`) in configuration. Slider, Ctrl+wheel and keyboard zoom
  change the active pane's box and persist the resulting box in the session record;
  the nearest preset is displayed as the label. Reset uses the configured default
  preset.
- Request pixels are `round(dip × ui_scale)`, where `ui_scale` is derived from the
  X11 `RESOURCE_MANAGER` `Xft.dpi` value (96 = 1.0) with an explicit configuration
  override. The request is capped by the content worker's existing per-request
  bounds (8192 per side and 64 M output pixels at the time of writing) and by the
  scheduler's queue/byte permits; if a cap binds, the UI must say so rather than
  silently upscaling a smaller image. Wayland scale factors arrive with MS-203.
- Thumbnail zoom is independent of `text_scale` and density. `Ctrl+wheel` over a
  pane changes that pane only; unmodified wheel keeps scrolling. The commands
  operate on the active pane/tab, never on every pane. A global UI-scale change may
  change the requested physical pixels for the same logical box, but it must not
  rewrite the stored logical thumbnail size.
- Cache keys already include `tw`/`th` and source identity, so a size change
  regenerates entries without aliasing. Existing queue/viewport caps, cache byte
  budget and aggregate memory limits remain in force.
- See [ADR 0011](adr/0011-adaptive-thumbnail-sizing.md).

### 4.4 Built-in commands, archives and terminal — R18/R19 / MS-204, MS-205, MS-210

Current: no archive support. Terminal command exists but is explicitly disabled.
Custom actions are only a "later" roadmap line.

Decision:

- **Archives (MS-204)** are first-party and M3-only because writing/extracting
  modifies the filesystem. Use pure-Rust crates (`zip`, `tar`, `flate2` with its
  Rust backend, `ruzstd`); no FFmpeg, no external `unzip`/`tar` process, no native
  C compression backend without a new maintainer decision. The dependency audit,
  feature selection and licenses are recorded in THIRD_PARTY.md before merge.
- Format scope: ZIP create/extract, TAR create/extract, tar.gz create/extract,
  tar.zst create/extract (ruzstd provides a pure-Rust encoder; if the audited
  version cannot meet the resource or correctness gates, MS-204 records
  tar.zst *extraction only* and does not silently substitute a C backend).
  ADR 0020 extends the shipped scope with tar.bz2 extraction/browsing and plain
  `.bz2` decompression through a pure-Rust bzip2 decoder; bzip2 creation is not
  offered.
- Archive browsing reads the central directory/tar index asynchronously and does
  not extract. Extraction runs through the MS-201 plan/validate/execute/report
  pipeline, uses conflict resolution, temporary outputs and atomic commit, and is
  cancellable. Safety rules are in SPEC and [ADR 0010](adr/0010-native-archive-engine.md).
- **Terminal (MS-205)** runs only after M3 approval of external process launch.
  The working directory is passed with `Command::current_dir`, never shell
  interpolation; the command vector is fixed or comes from a validated argv list.
  Detection order and fallbacks are specified in SPEC. Failure to find a terminal
  produces an actionable message, never a silent no-op.
- **Custom actions (MS-210)** extend MS-401 at M4/Later: argv templates with
  path placeholders, no shell, no plugin runtime, and no dependency of core
  browsing on user actions.

### 4.5 Window placement — R20 / MS-113

Current: fixed `48,48`, no persistence, no monitor awareness.

Missing: all of it.

Decision:

- Persist a small versioned `window` record next to `config`: last normal
  `x/y/w/h`, window state (`normal`, `maximized`, `fullscreen`), the pre-maximise
  normal geometry, and the monitor identity (RandR output name plus geometry; no
  EDID serial). The placement preference (`restore`, `primary`, `manager`) lives in
  `config`. Keeping observed state out of `session` avoids coupling a window
  property to a layout file whose parser currently fails closed.
- X11: request the saved position through `WM_NORMAL_HINTS` (`USPosition`), then
  apply `_NET_WM_STATE_MAXIMIZED_*` / `_NET_WM_STATE_FULLSCREEN`; the window
  manager remains the final authority. Validate the saved rectangle against the
  current monitor union and clamp so a titlebar-sized area is on-screen. If the
  saved monitor is absent, use the primary/nearest output, never coordinates that
  are entirely off-screen.
- Wayland: compositors may ignore position. MS-113 restores size and state only;
  MS-203 records what each tested compositor permits. The placement setting
  `manager` is the documented way to delegate entirely.
- Multi-window `Cmd::NewWindow` uses the window manager's default placement; only
  the primary window restores. This avoids inventing window identity before the
  backend work in MS-203.
- See [ADR 0008](adr/0008-window-placement-persistence.md).

### 4.6 Clipboard path commands — R21 / MS-112

Current: full absolute paths only, newline-separated, `Ctrl+Shift+C`, UTF-8/plain
text through X11; no file writes.

Missing: filename, parent path, current-directory commands; context-menu and
palette completeness; a documented multi-selection rule; permission for the
`Ctrl+Shift+C` default against the live keymap (already the default, so no new
conflict).

Decision:

- Keep stable command id `clipboard.copy_path`, relabel to "Copy full path"; add
  `clipboard.copy_filename`, `clipboard.copy_parent`, `clipboard.copy_directory`.
  Multiple items are newline-separated; paths are inserted as text, never as
  `text/uri-list`, and never truncated at NUL.
- "Parent path" of a single selection is its containing directory; for multiple
  selections it is the newline-separated list of distinct containing directories.
  "Current directory" always refers to the active pane. Filename is disabled only
  when there is no selection.
- Filenames containing a newline make a newline-separated list ambiguous. The
  requirement mandates newline separation, so the behaviour is kept and the
  limitation is documented; a future structured clipboard format is out of scope.
- Selection integrity is a dependency: MS-031's remaining multi-selection
  persistence must be closed before MS-112 is marked accepted.

### 4.7 Trash and permanent deletion — R22 / MS-207 (engine in MS-201)

Current: no implementation; commands disabled.

Missing: freedesktop trash engine, delete-key policy, confirmations, unsupported
trash handling, symlink semantics, Trash view (MS-206).

Decision:

- MS-201 implements the freedesktop.org Trash specification: home trash under
  `$XDG_DATA_HOME/Trash` and per-mount `.Trash/$uid` / `.Trash-$uid` on the same
  filesystem, `.trashinfo` records with URL-encoded original path and deletion
  time, and restore. It uses directory-relative operations, revalidates identity
  and follows the existing plan/validate/execute/report model.
- MS-207 owns defaults: `Delete` = trash, `Shift+Delete` = permanent,
  confirmations on for trash/permanent/empty. `delete_key = trash|permanent`
  changes the *default map* for `Delete`; `Shift+Delete` always resolves to the
  permanent command. User overrides remain authoritative, and the resulting map is
  validated by the existing conflict checker — never two commands bound to one
  chord by construction.
- Confirmation surfaces show action, item count and total size when known, and
  distinguish recoverable from irreversible. Without a usable trash on the
  filesystem/mount, Millscale explains why and requires explicit approval for
  permanent deletion. It never falls back silently.
- Symlinks are handled with `lstat`/`rename`/`unlink` on the link itself; no
  recursive target traversal. Restore conflicts use the MS-201 conflict workflow.
- See [ADR 0009](adr/0009-trash-and-deletion-policy.md).

### 4.8 Trash navigation — R23 / MS-206

Current: no Trash location.

Decision:

- Add a configurable `Trash` sidebar item (visible by default) that opens a virtual
  Trash view. Columns: original location, deletion date, size, type. Actions:
  restore, restore to…, permanently delete, empty Trash. Empty state is explicit.
- Enumeration, size calculation and existence checks run asynchronously and are
  cancellable; a hung network mount must not block the view or other panes. The
  Trash view is read-only until MS-201/MS-207 are approved.
- Mounted-filesystem trash entries are included where the freedesktop layout is
  present and reachable; unreachable mounts are reported as unavailable, not
  scanned forever.
- Restoring to an occupied path enters the standard conflict workflow. Restoring a
  directory recreates its parents only when the recorded original parent still
  exists or the user chooses "restore to…".
- A trashed item's `.trashinfo` may reference a non-UTF-8 path; the original path
  is kept as raw bytes where possible and the view says when the record is not
  interoperable with other file managers.

### 4.9 Network storage — R24 / MS-208, MS-209

Current: no network section; Devices filters to local filesystem types.

Missing: discovery/connection, mount listing, manual locations, bookmarks for
remote paths, slow-mount behaviour evidence.

Decision:

- Deliver OS-mounted network browsing first: recognise `cifs`, `smb3`, `nfs`,
  `nfs4`, `fuse.sshfs` and configurable additional types from
  `/proc/self/mounts`, and include existing `/run/user/$UID/gvfs` mounts when
  present. The Network section lists these plus user-entered absolute mount paths
  and network bookmarks. This preserves the PRD boundary (mounted SMB/NFS in
  scope; no native protocol stack required).
- Connecting a new share is delegated to the operating system/desktop credential
  stack (mount helper, GVFS, kernel keyring). Millscale never stores credentials in
  `config`, never puts passwords in argv or logs, and does not bundle a credential
  helper. If a requested URI is not mounted, the UI explains how to mount it or
  offers a user-invoked system helper; failure is explicit.
- Discovery (MS-209, M4) is always user-initiated, time-bounded, cancellable and
  never periodic. Results are ephemeral and never written to configuration unless
  the user saves a location. Manual entry is always available.
- Slow/unreachable mounts: all directory/metadata work stays on the worker pools
  with per-mount backpressure and bounded abandonment; a hard NFS block in the
  kernel is reported as a stale/busy pane while other panes remain usable. MS-208
  acceptance depends on the MS-032/MS-040 isolation evidence, not on new claims.
- See [ADR 0012](adr/0012-network-storage-integration.md).

## 5. Cross-cutting acceptance contract

Every M2/M3 item above must additionally satisfy the existing project rules:

1. **Command registry:** every action is one `Cmd` entry with a stable namespaced
   id, label, description, category, contexts and discoverability flags. No menu,
   palette or context menu implements a second path.
2. **Availability:** one `command_reason` decides disabled state and shows the
   reason everywhere. No command silently does nothing (the dead sort chip is the
   counter-example this reconciliation removes).
3. **Keyboard and mouse:** both paths use the same command; new default chords are
   validated against all three built-in profiles and the user override map.
   Destructive commands never repeat on key auto-repeat.
4. **Non-blocking:** no new filesystem, network, archive or clipboard I/O on the UI
   thread. Enumeration/size work uses bounded worker pools, cancellable jobs and
   stale-generation discard. A UI-thread syscall in a steady-state path is a
   review failure.
5. **Resources:** the global scheduler, queue caps, cache byte budget, decoder
   worker limits and aggregate memory ceiling continue to apply. No feature may
   bypass `content::Engine` to decode or cache images itself.
6. **Persistence:** only validated fields are written, atomically, with versioned
   formats. New fields default safely on old files; corrupt values are ignored
   with a visible message. Personal paths are never logged or uploaded.
7. **Safety:** read-only browsing remains read-only. M3 items use the plan/
   validate/commit model, directory-relative FDs, identity revalidation and
   explicit conflict policy. No shell interpolation, credential logging or silent
   destructive fallback.
8. **Pane independence:** per-pane state (sort, thumbnail size, selection, scroll,
   Trash/Network view) is never overwritten by an action in another pane. Shared
   work goes only through the global scheduler/cache.
9. **Design system:** every new surface follows `design/ui/DESIGN-SYSTEM.md` and
   `design/ui/UX-SPEC.md`; new control patterns are added to the design documents
   before implementation rather than invented in code.
10. **Errors:** unsupported, unavailable, cancelled, denied and partially completed
   states are distinct and explained. Empty results and "nothing selected" are not
   errors.
11. **Tests:** headless unit/model tests plus a manual evidence run on the
    reference host. At least one negative/fault test per new failure mode
    (unavailable bookmark, off-screen geometry, corrupt window record, traversal
    entry, unsupported trash, cancelled archive job, slow mount). Existing tests
    must not be weakened.
12. **Performance:** re-run the applicable PERFORMANCE.md measurements before
    acceptance. Report cold/warm cache, visible-pane count and any new request
    sizes. Misses are recorded, not hidden.
13. **Documentation:** user-facing behaviour lands in `docs/` (`getting-started`,
    `configuration`, `keyboard-shortcuts`, new `trash`/`archives`/`network` pages
    as applicable); engineering contracts, ADRs and benchmark evidence land in
    `design/`. No speculative user documentation is written before the behaviour
    exists.
14. **No scope creep:** each item is one reviewable change. Deferred sub-features
    (GTK/Nemo import, tar.zst creation if blocked, network discovery) are reported
    as deferred, not silently dropped from the denominator.

## 6. Data-format and dependency decisions

### Config version 3

Additive fields, read tolerantly; version 1/2 files load with defaults:

| Field | Purpose | Default |
|---|---|---|
| `bookmark = <label> <path>` | labelled, ordered bookmarks (single token = v2 migration) | derived label |
| `delete_key = trash\|permanent` | default binding for `Delete` | `trash` |
| `confirm_trash`, `confirm_permanent`, `confirm_empty_trash` | confirmations | `true` |
| `trash_visible` | sidebar Trash item | `true` |
| `thumbnail_preset.<name> = <w>x<h>` | editable logical preset box | current preset sizes |
| `ui_scale = auto\|<factor>` | display-scale override | `auto` |
| `window_placement = restore\|primary\|manager` | placement policy | `restore` |
| `network_visible` | sidebar Network item | `true` (M4) |
| `network_fs = <type>` | additional mount types to list | empty |

The parser must reject out-of-range values with a warning and preserve the rest.
The writer continues to write the current version and only validated fields.

### Session format

Add a `version` line, a per-tab `folders_first` flag and the per-tab thumbnail box.
The reader accepts the current unversioned format as version 2 and ignores unknown
lines with a recorded warning instead of discarding the whole session. A session
written by a newer version must be rejected cleanly (fresh session) rather than
half-parsed. This change is a prerequisite for MS-110/MS-111.

### Window record

Separate versioned `window` file as described in §4.5. Rationale: it is per-window
state, not layout state, and avoids making session parsing responsible for a
second concern. A missing/corrupt record falls back to the placement policy.

### Proposed registry ids

Stable once merged; existing ids are not renamed. These are implementation
proposals for the acceptance items, not available commands today.

| Area | New ids |
|---|---|
| Bookmarks | `bookmark.rename`, `bookmark.remove`, `bookmark.move_up`, `bookmark.move_down`, `bookmark.open_in_new_tab` (existing `navigation.bookmark` toggles the current folder) |
| Sorting | `view.sort_type`, `view.sort_direction`, `view.folders_first` (existing `view.sort_name`, `view.sort_size` and `view.sort_date` stay) |
| Clipboard | `clipboard.copy_filename`, `clipboard.copy_parent`, `clipboard.copy_directory` (existing `clipboard.copy_path` keeps `Ctrl+Shift+C`) |
| Archives | `file.compress`, `file.extract`, `file.extract_to`, `file.browse_archive` |
| Trash | `trash.restore`, `trash.restore_to`, `trash.delete_permanently`, `trash.empty` |
| Network | `network.add_location`, `network.refresh`; `network.discover` only if MS-209 is approved |
| Terminal | existing `tools.terminal` is enabled, not replaced |

### Dependencies

Archives are the only feature that needs new crates. Candidates (pure Rust):
`zip`, `tar`, `flate2` with the Rust backend, `ruzstd`. They must pass `cargo deny`,
feature/feature-graph review, license review and THIRD_PARTY.md update; no default
feature may pull a C backend or a build script that compiles native code. Trash,
window placement, bookmarks, sorting, thumbnails, clipboard and network mount
listing need no new dependencies. Any proposed new crate is a maintainer decision,
not an implementation detail.

## 7. Sequencing

The requirements do not change the M1 safety/correctness order and do not authorize
M3 work. Proposed order after the current M1 gates:

1. **M2, before new UI:** MS-031 remainder (multi-selection persistence) and the
   session-format version/tolerance change. Both are prerequisites for path
   clipboard, sorting persistence and per-pane thumbnail state.
2. **M2 read-only usability:** MS-109 bookmarks → MS-110 sorting → MS-111
   thumbnails → MS-112 clipboard paths → MS-113 window placement. Independent
   enough to review separately; window placement can move earlier if it blocks
   daily use.
3. **M3, after explicit approval and MS-201:** MS-201 primitives (including the
   freedesktop trash engine) → MS-207 deletion policy and confirmations → MS-206
   Trash view → MS-205 terminal → MS-204 archives. Archive work must not start
   before MS-201's conflict/journal primitives are accepted.
4. **M4:** MS-208 network mounted locations (may be pulled into M3 if MS-032
   isolation evidence lands), MS-209 bounded discovery, MS-210 custom actions.

MS-108 (aggregate memory ceiling) is implemented under ADR 0013; its tests are
in `engine::tests` and the acceptance matrix. It is no longer an open item, and
this paragraph is retained only as the correction. MS-203 remains the
Wayland/HiDPI gate.

## 8. Risks and blockers

| Risk | Impact | Mitigation / owner |
|---|---|---|
| Wayland cannot restore absolute position | Requirement 5 is only partly satisfiable | MS-113 restores size/state; ADR 0008 documents compositor authority; `manager` mode is the explicit alternative |
| HiDPI scale unavailable on X11 without a resource-DB read | Thumbnails could be requested at the wrong pixel size | Read `RESOURCE_MANAGER` `Xft.dpi`; explicit `ui_scale` override; MS-203 covers fractional scale |
| Archive crates add a large dependency surface | Violates minimal-dependency principle if unreviewed | ADR 0010 + dependency/license/feature audit before MS-204; pure-Rust backends only |
| tar.zst creation cannot meet pure-Rust/resource gates | Requirement 4 partially unmet | Report extraction-only or defer creation; never substitute a C library silently |
| Newline-separated path lists are ambiguous for names containing `\n` | Clipboard text can be misparsed by other tools | Keep mandated format, document limitation; no new format claimed |
| Trash on CIFS/NFS is usually unavailable | Requirement 7 fallback path is common, not rare | Explicit approval dialog, never silent permanent delete; test with a no-trash mount fixture |
| Network mounts can block in the kernel (hard NFS) | UI freeze | Worker isolation + MS-032/MS-040 evidence required before MS-208 acceptance |
| Session parser fail-closed | Upgrade discards sessions | Versioned tolerant reader in §6 before MS-110/MS-111 |
| Multi-selection lost on refresh | Wrong path lists for clipboard/operations | Close MS-031 remainder before MS-112/MS-207 acceptance |
| XXL thumbnails multiply decode/cache pressure | Memory/latency regressions | Existing budgets + MS-108 ceiling; MS-111 repeats PERFORMANCE measurements |

## 9. Open decisions for the maintainer

These are deliberately not decided here:

1. Whether bookmarks should also accept non-directory locations (files) for
   "open with"; the requirement only names directories.
2. Default shortcuts for the new clipboard and sort commands (only
   `Ctrl+Shift+C` is mandated); they require conflict validation against all
   profiles.
3. Whether GTK/Nemo bookmark import is in the first MS-109 delivery or a follow-up.
4. Whether the archive commands belong in the context menu root or an "Archive"
   submenu, and whether tar.zst creation is release-blocking.
5. Which terminal detection order is authoritative on non-standard desktops, and
   whether a user-configured argv override is stored in `config` from MS-205.
6. Whether network *discovery* is in M3 or M4; this reconciliation proposes M4.
7. Whether MS-208 must offer a user-invoked mount/connection helper for unmounted
   SMB/NFS URIs, or whether the desktop/OS mount UI is the only supported path.
   ADR 0012 permits a documented helper only with maintainer approval; no
   credential handling or privileged mount is implied.
8. Whether a second window restores independent geometry or only the primary
   window does (proposed: primary only until MS-203).

## 10. Evidence limits

- No build, test, benchmark or GUI run was performed for this reconciliation; it
  is a source inspection and documentation task. Nothing here is a measurement.
- The current session/roadmap status tables were not re-validated. Where they say
  "passed", this document relies on them only for prior context, not as evidence
  for the gaps above.
- No performance claim is made about larger thumbnails, archive throughput,
  network mounts or trash enumeration. Those are acceptance evidence to produce,
  not established facts.
