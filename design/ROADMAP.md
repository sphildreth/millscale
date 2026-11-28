# Roadmap and initial work backlog

Proposed sequencing for the new repository; milestone dates are deliberately unset.

| Milestone | Version | Exit criteria |
|---|---|---|
| M0 — Reproducible PoC import | 0.0.1 | CI/workstation build, tests, smoke, baseline and provenance verified |
| M1 — Trustworthy foundation | 0.1.0 | Read-only, safe cache and decode limits, ASF seek, fuzz, stable pane model, performance validation |
| M2 — Media workspace alpha | 0.2.0 | Corpus-driven codec coverage, flexible panes, polished browsing, native still previews and workspaces |
| M3 — File-manager alpha | 0.3.0 | Correct copy/move/rename/trash and desktop integration, X11 and native Wayland path |
| M4 — Daily-driver beta | 0.4.0 | RPM, config, real usage, endurance, release and security review |
| Stable | 1.0.0 | Maintainer-approved usability, safety, compatibility, support and regression criteria |

## Initial backlog

All items are open at import. P0 means milestone blocker, not permission to implement
out of order. No new issue may be considered done until its acceptance evidence exists.

| ID | Priority / milestone | Work item | Acceptance evidence |
|---|---|---|---|
| MS-001 | P0 M0 | Reproduce locked workspace | Fedora + CI test/build logs; GUI smoke; exact toolchain and host metadata |
| MS-002 | P0 M0 | Provenance, dependency and license review | Confirm ownership; audit dependency source/features/build scripts, MPL obligations and synthetic fixtures; no personal assets |
| MS-003 | P0 M0 | Baseline capture | Re-run small synthetic and local media tests, aggregate metrics, separate import tag |
| MS-010 | P0 M1 | Cache trust boundary | No recursive arbitrary deletion, symlink traversal or collisions; concurrent/cache fault tests |
| MS-011 | P0 M1 | Unsafe/ABI/parser audit | FD ownership, checked bounds and malformed input tests; resolve safety defects |
| MS-012 | P0 M1 | Enforce global budgets and decoder isolation | Peak process + helper memory, queue/byte/frame/time limits; stale work discarded; crash and hung-worker recovery |
| MS-013 | P0 M1 | Fuzz parser/decoder paths | Reproducible fuzz targets and bounded runs, retained sanitized minimized regression seeds |
| MS-020 | P0 M1 | ASF indexed and unindexed random access | Long WMV2 fixtures, correct frame/PTS, no unbounded sequential decode, per-path benchmark |
| MS-021 | P0 M1 | MP4 demux and frame correctness | Independent references, sample bounds, valid padding vs truncation; 96-file MP4 regression if local corpus available |
| MS-022 | P0 M1 | Full local video inventory | Aggregate per-container/codec/profile/resolution coverage with failures in denominator |
| MS-030 | P0 M1 | Pane identity and target model | No fixed two-slot assumptions in state/scheduler; two-pane UI retained; headless state tests |
| MS-031 | P0 M1 | Navigation and sorting correctness | Raw filename identity, stable selection, globally correct eventual size/date sort, unknown metadata/symlinks |
| MS-032 | P0 M1 | Event and worker audit | No steady-state blocking FS/cache I/O on UI thread; stale generation and slow mount isolation tests |
| MS-040 | P0 M1 | Integrated reliability and performance | 30-min soak, cold/warm, cache failures, mixed-video/photo stress, full report; controlled Nemo comparison where possible |
| MS-101 | P0 M2 | Modern native video coverage | MKV/H.264, MP4/HEVC, codec-specific correctness/robustness and success rates |
| MS-102 | P0 M2 | Legacy native video coverage | AVI/H.264/MPEG-4/MJPEG; WMV3/VC-1/WMV1 per inventory, legal fixtures and tests |
| MS-103 | P0 M2 | Workspace UX and visual design | Approved layout, density, shortcuts, active/target cues; flexible 1–4 panes; shared budgets |
| MS-104 | P1 M2 | Native previews and metadata | Correct video duration and still previews, image rotation, text preview; bounded reads |
| MS-105 | P1 M2 | Progressive display and table optimization | Measured gains on huge dirs/long media, no sort/selection or safety regression |
| MS-106 | P1 M2 | Named workspaces and shortcut rebinding | Named save/restore, conflict detection, persisted bindings, headless tests |
| MS-107 | P1 M2 | Non-destructive clipboard actions | Copy path/name through X11 CLIPBOARD; no source writes; behaviour tests |
| MS-108 | P0 M1 | Machine-wide aggregate memory ceiling | One enforced cap across all decoder workers (not only per-process RLIMIT_AS); fault evidence |
| MS-201 | P0 M3 | Safe file operations | Plan/commit/cancel/conflict/ENOSPC/race tests; copy/move/rename/trash; no source deletion on failure |
| MS-202 | P0 M3 | Desktop integration | Clipboard, drag/drop, file associations, file change notifications, scoped watches |
| MS-203 | P0 M3 | Linux window backend | Native Wayland and X11 compatibility, input, scaling, accessibility review |
| MS-301 | P0 M4 | Release packaging and readiness | RPM, reproducible builds, documented dependencies, license notices, daily-driver and endurance signoff |
| MS-401 | P2 Later | Optional external actions | Explicit argv-based user action only; no plugins on browsing hot path |

## What not to do next

Do not publish packages, add a plugin framework, move to a GPU renderer without evidence,
rewrite the working parser for elegance, or add write operations before safety design.
Do not interpret M1 as an invitation to implement the entire roadmap in one agent run.

## Status after Session 01 (foundation build)

This is engineering progress, not milestone acceptance. M0/M1/M2 still need
maintainer review of the evidence in `design/development/SESSION-01.md`.

| Item | Status | Evidence / remaining work |
|---|---|---|
| M0 — baseline | passed locally (review pending) | Locked workspace builds/tests/launches on the reference host; no CI run is recorded, see Session 01 |
| MS-010 — cache trust boundary | passed | Ownership marker, foreign/symlink refusal, scoped clear, unique atomic writes, header-first bounded reads; 8 unit tests |
| MS-011 — unsafe/ABI/parser audit | partial | `unsafe` sites reviewed and documented in Session 01; one non-UTF-8 font-walk abort fixed; no external independent audit yet |
| MS-012 — global budgets / containment | partial | One global content scheduler, bounded queues/memory estimates/objects/packets, panic containment; no OS-enforced worker isolation or hang timeout yet; estimates are not hard allocation limits |
| MS-013 — fuzzing | partial/passed smoke | ASF/MP4/content/cache targets built and run 30–45 s each; two real crashes found and fixed/contained; no committed corpus automation or long campaign |
| MS-020 — ASF random access | passed | Simple Index + bounded unindexed seek, keyframe-only decode, 5 tests, FFmpeg-native YUV exact match on a 10-minute synthetic WMV2; no real-media corpus |
| MS-021 — MP4 regression | partial | Deterministic native PSNR, padding, malformed and pipeline tests pass; 96-file corpus unavailable, so the 96/96 claim is not reproduced |
| MS-022 — corpus inventory | blocked | No authorized large mixed corpus was available in this session; only synthetic fixtures inventoried |
| MS-030 — pane identity/target | passed | PaneId/TabId generations, 1–4 layouts, tabs, target model, state tests |
| MS-031 — navigation/sorting | partial | Raw-byte identity, stable cursor selection, filtering, hidden files; global size/date metadata streaming implemented but no long-run 1M sort evidence; multi-selection is not preserved across refresh |
| MS-032 — event/worker audit | partial | UI thread performs no steady-state FS/decode I/O; startup reads mounts/fonts; full slow-mount and syscall isolation evidence pending |
| MS-103 — workspace UX | passed (design review pending) | Full shell, settings, palette, context menus, screenshots; named workspaces/rebinding remain unavailable |
| MS-104 — native previews/metadata | partial | Images, video stills, duration/codec (live decode), text previews, EXIF orientation; cached entries omit codec; no playback/audio by design |
| MS-040 — integrated reliability/performance | partial | Cold/warm 72-tile, scrolling, 100k paint, 1080p/4K extraction and RSS measured; no 30-minute soak, Nemo comparison or 1M-entry run this session |
| MS-101/MS-102 — more codecs | not started | AVI/MKV/HEVC/WMV3/VC-1 remain unsupported |
| MS-201.. — writes/desktop/Wayland | not started (M3 approval required) | — |

Do not treat this table as permission to publish a release, tag, or enable write
operations.

## Status after Session 02 (read-only alpha refinement)

This remains engineering progress, not milestone acceptance. Evidence and exact
measurements are in `design/development/SESSION-02.md`.

| Item | Status | Evidence / remaining work |
|---|---|---|
| MS-010 — cache trust boundary | passed (strengthened) | Ownership, atomic writes, bounded reads, version 8 header with device/inode identity, O_NOFOLLOW worker reads, deleted-directory/write-failure/identity/stale-version tests |
| MS-011 — unsafe/ABI/parser audit | partial | New `prlimit64`/`prctl` wrappers and worker IPC reviewed; no independent external audit |
| MS-012 — budgets / containment | partial (mechanism complete) | Three isolated workers, per-worker 512 MiB/CPU/NOFILE/FSIZE limits, deadlines, kill/reap/restart, bounded IPC, 9 fault-injection tests; machine-wide aggregate hard cap remains MS-108 |
| MS-013 — fuzzing | partial | Existing ASF/MP4/content/cache targets were not rerun for the new container/codec paths |
| MS-020 — ASF random access | passed | Unchanged from Session 01 |
| MS-021 — MP4 regression | partial | Existing PSNR/padding tests pass; 96-file corpus still unavailable |
| MS-022 — corpus inventory | blocked | No authorized real-media corpus; synthetic formats only |
| MS-030 — pane identity/target | passed | Unchanged; active/target now have explicit textual chips |
| MS-031 — navigation/sorting | partial | All-column resize persisted; multi-selection still not preserved across refresh |
| MS-032 — event/worker audit | partial | Decoding off the UI thread and isolated; slow-mount evidence still absent |
| MS-040 — integrated reliability | partial | 30-minute soak complete with memory plateau and zero worker faults; no Nemo comparison or 1M-entry run; 4K/HEVC latency and >200 MiB aggregate target misses recorded |
| MS-101 — modern video | partial/passed synthetic | MKV/H.264, MP4/HEVC, MKV/HEVC synthetic tests/decodes; no real corpus |
| MS-102 — legacy video | partial | AVI/H.264, AVI/MPEG-4 and AVI/MJPEG supported with fixtures; WMV1 refused; WMV3/VC-1 untested |
| MS-103 — UX/visual design | passed (design review pending) | Session 02 refinement, screenshots, per-pane controls, tooltips, settings; named workspaces and rebinding open |
| MS-104 — previews/metadata | passed (no playback by design) | Duration and codec now cached; Quick Look uses native-size preview; EXIF orientation preserved |
| MS-106 — named workspaces/rebinding | not started | Retained |
| MS-107 — clipboard actions | partial | Copy Path via X11 CLIPBOARD verified with `xclip`; other clipboard actions open |
| MS-108 — aggregate memory ceiling | open | Per-worker limits exist; scheduler permits are estimates |
| MS-201.. — writes/desktop/Wayland | not started (M3 approval required) | — |

Do not treat this table as permission to publish a release, tag, or enable write
operations.

## Status after Session 03 (keyboard and command architecture)

Engineering progress, not milestone acceptance. Write operations remain gated by
M3 approval. Evidence is in `development/SESSION-03.md`, `keyboard.md` and ADR 0007.

| Item | Status | Evidence / remaining work |
|---|---|---|
| MS-103 — UX/visual design | passed (design review pending) | Searchable keyboard reference, Keyboard Shortcuts settings, profile selector, function-key strip that follows the active profile |
| MS-106 — rebinding | passed for shortcuts; named workspaces still open | Three immutable profiles + Custom overrides, conflict UI, import/export, versioned config, tests |
| MS-107 — clipboard actions | partial | File URI copy/cut with `text/uri-list`, GNOME and KDE markers; paste remains M3; desktop interoperability not automated |
| MS-201 — safe file operations | blocked (M3 approval required) | Commands and disabled reasons exist but no confirmation surface or filesystem change is implemented; undo/redo reports no eligible operation |
| MS-202 — desktop integration | blocked (M3 approval required) | Clipboard write path complete; paste/drag-drop/associations remain |
| MS-108 — aggregate memory ceiling | open | Unchanged |
| MS-011/MS-013/MS-022/MS-031/MS-032/MS-040/MS-101/MS-102 — media/safety items | unchanged | See Session 02 |

Do not treat this table as permission to publish a release, tag, or enable write
operations.
