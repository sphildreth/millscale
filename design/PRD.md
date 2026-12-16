# Product requirements — Millscale v0.1.0 and beyond

Status: proposed product baseline, based on the successful PoC and product discussions.

## Vision

Millscale is a native Linux file manager for people who work with many files,
large media libraries and multiple filesystem locations. It should feel like
Midnight Commander reimagined for a modern graphical desktop: compact, keyboard
friendly, mouse friendly, and fast. Speed must coexist with file integrity and
predictable resource consumption. The core user experience must work immediately
without configuring thumbnailers, clearing caches or installing plugins.

### Primary use cases

- Browse a directory of 3,000 mixed-format, often hour-long videos with native
  representative still-frame thumbnails and metadata. The priority formats are
  MP4, MKV, AVI and WMV; success is measured by actual codec/container coverage.
- Browse 8,000 photographs without starving other applications.
- Navigate very large directories, sort, select and transfer files between locations.
- Use a Cinnamon/Fedora workstation daily, including mounted local/NAS storage.
- Organize media and development files with two, three or four independent panes.

## Product principles (normative)

- Linux-first, Rust-native application **and** content processing; no required C/C++
  codec libraries, external thumbnailers, desktop thumbnail services, FFmpeg runtime,
  webview or JS runtime. Development-only reference tools are allowed.
- Minimal justified dependencies; measure before replacing functioning code.
- Dual panes are the default, not a hard-coded architectural limit.
- First useful content appears progressively; filesystem and content work never
  block event handling. No widgets or decode jobs for every offscreen entry.
- One application-wide resource governor and caches, regardless of pane count.
- All file operations preserve data; performance never weakens validation or durability.
- Native thumbnail cache is disposable, private, versioned, bounded and automatically
  repaired. No manual cache repair as a routine workflow.
- Transparent failure: explain unsupported, inaccessible, malformed, cancelled and
  budget-limited items. No silent failures or misleading success metrics.
- No mandatory plugins; extensions are explicitly user-invoked, later if justified.

## Requirements and scope

| ID | Requirement | Milestone |
|---|---|---|
| R01 | Reproduce imported baseline; locked dependencies, CI and synthetic fixtures | M0 |
| R02 | Safe private cache and generation-aware scheduling, memory/processing limits, decoder containment | M1 |
| R03 | Robust MP4/H.264; native ASF random access; fuzz and correctness gates | M1 |
| R04 | Independent pane IDs, active pane and explicit target; dual-pane default; layout-independent state | M1 |
| R05 | Navigation, history, selection, hidden files, sorting/filtering, list/grid/preview | M1–M2 |
| R06 | MP4/HEVC, MKV/H.264, AVI/H.264/MPEG-4/MJPEG, WMV2/WMV3/VC-1/WMV1 per corpus priorities | M2 |
| R07 | Reliable metadata, thumbnails, duration, aspect/rotation, native large still previews | M1–M2 |
| R08 | Single/dual/triple/quad panes, resizable splits, saved workspaces | M2 |
| R09 | Copy/move/mkdir/rename/trash, progress, conflict resolution, cancellation and safe recovery | M3 |
| R10 | Desktop integration: associations, clipboard, drag/drop, file change notifications | M3 |
| R11 | Native Wayland backend, HiDPI and input/accessibility review; X11 remains supported | M3 |
| R12 | Native RPM, user configuration, documentation, security review | M4 |
| R13 | Optional explicit external commands and batch rename; no automatic plugin ecosystem | Later |
| R14 | One command registry; Millscale/Classic/Linux keyboard profiles; discoverable, customizable, conflict-free shortcuts; native file clipboard; deterministic multi-pane destinations | M2–M3 |
| R15 | User-managed bookmarks with display names, reorder, arbitrary-directory add, open-in-new-tab and unavailable-location feedback; no change to the target directory | M2 |
| R16 | Independent sort field, sort direction and folders-first control; working dropdown and direction toggle; whole-listing sort; per-pane persistence; visible indicator | M2 |
| R17 | Configurable thumbnail presets (Small–XXL), custom logical dimensions, continuous slider, Ctrl+wheel and keyboard zoom; per-pane persistence; display-scale-aware native-size requests; existing budgets apply | M2 |
| R18 | First-party archive create/list/extract for ZIP, TAR, tar.gz and tar.zst, plus tar.bz2 extraction/browsing and plain `.bz2` decompression, through the safe file-operation architecture; cancellation, progress, conflict handling and traversal/bomb protection | M3 |
| R19 | Open in Terminal using the desktop/default terminal and login shell with argv-safe working directory; no shell interpolation. Optional explicit argv-based custom actions; no general plugin runtime | M3–M4 |
| R20 | Persisted window monitor, position, size, state and pre-maximised geometry; off-screen protection; restore/primary/manager placement policy; X11 first, Wayland policy documented | M2–M3 |
| R21 | Copy full path, filename, parent path and current directory through the system clipboard; newline-separated multi-selection; no source writes | M2 |
| R22 | Recoverable Trash by default, configurable Delete behaviour, permanent Shift+Delete, confirmations that distinguish recoverable from irreversible, explicit approval when trash is unavailable, symlink-safe deletion | M3 |
| R23 | Trash navigation with original location, deletion date, size/type, restore/restore-to, permanent delete, empty trash, empty state and freedesktop.org interoperability, including reachable mounted filesystems | M3 |
| R24 | Configurable Network sidebar listing mounted SMB/CIFS/NFS/GVFS locations and manual mount paths; bounded user-initiated discovery; secure credential handling; slow mounts never freeze other panes | M3–M4 |
| R25 | System file-manager role: `inode/directory` and local `file://` launch, reveal/`--select`, one running instance with desktop forwarding, `org.freedesktop.FileManager1`, and handler launches that never overwrite the saved session | M4 |
| R26 | User-defined Open With items: select an installed application or provide a command template, choose all files or the current file type, manage items independently of a selection, and keep the catalogue Millscale-local with no shell and no system association changes. | M4 |

R13's batch-rename half is implemented (Session 14); explicit external commands
remain Later. R18's read-only archive browsing and selective extraction are
implemented; archive editing remains out of scope. Bzip2 support is
extraction/read-only under ADR 0020; bzip2 creation is not offered.
Daily-driver usability requirements R15–R24 are reconciled against
the existing backlog in
[REQUIREMENTS-RECONCILIATION.md](REQUIREMENTS-RECONCILIATION.md), with
the authoritative acceptance checklists in [ROADMAP.md](ROADMAP.md). They do not
authorise M3 write operations ahead of maintainer approval.

### Scope of v0.1.0

A trustworthy, read-only foundation: verified source baseline, safe resource/cache
contracts, robust MP4 + useful WMV random access, pane-model refactor, test and
benchmark gates. It must run on the target workstation. It is **not** a Nemo
replacement yet. The next milestone expands coverage and workspace UX, followed
by safe file operations. A release does not claim unsupported codecs or complete
compatibility with all Linux systems.

### UX direction

Use dense, readable typography, clear active/target indicators, familiar F-key
commands, independent view modes and status bars. Modern graphite/orange industrial
branding is the implemented direction. The keyboard model is intentional rather than
incidental: one command registry, three built-in profiles plus custom overrides, a
searchable reference, editable bindings, native file clipboard copy/cut and explicit
active/destination pane semantics. Filesystem-changing operations remain M3-gated.
No decorative animations that slow navigation. Every command shows what it acts on;
copy/move must visibly indicate the destination and require confirmation when
ambiguous. File preview is a still-image view, not a general video player.
Destructive actions name what they act on and whether the result is recoverable.
Sorting, bookmark management, thumbnail size and window placement are explicit user
controls, not hidden cycles; per-pane view state must not leak between panes.

### Non-goals

Windows/macOS, full playback/transcoding, audio decoding for video thumbnails,
search indexing daemon, mandatory plugin runtime, cloud integrations, building an
entire media framework, or speculative rewrites of the proven filesystem engine.
Mounted SMB/NFS are in scope for correct browsing; native protocol implementations
are not required. Network locations are explored through operating-system mounts
first; a general plugin runtime, credential store or unrequested network scanning is
not in scope. Archive/document/audio preview support is added only as specified by
R18 and is evaluated separately from media decoding.

## Success

Use the [performance contract](PERFORMANCE.md) and [roadmap](ROADMAP.md). The
user's real mixed-video directory must ultimately work without routine intervention.
Reliability is measured by all discovered candidate files, including failures,
not only the successfully decoded subset. Every release documents actual coverage.
