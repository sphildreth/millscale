# Roadmap status log — dated records

These are the per-session status tables formerly kept inline in
[`design/ROADMAP.md`](../../ROADMAP.md). They are **dated historical records**,
kept as evidence of what was believed and evidenced at the time, exactly like the
rest of `design/history`. They are not current state and must not be used to
decide what is or is not implemented.

For current per-requirement status use
[`design/development/ACCEPTANCE-MATRIX.md`](../../development/ACCEPTANCE-MATRIX.md).

Where a record here contradicts a later one, the later one wins. Note in
particular that the "Status after Session 07" table lists *MS-203 — Linux window
backend: not started*, which had already been overtaken by the Wayland work
recorded as MS-203a/203b/203c/203d/203e/203f — the clearest illustration of why
these tables were moved out of the roadmap.

---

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
| MS-102 — legacy video | partial | AVI/H.264, AVI/MPEG-4 and AVI/MJPEG supported; WMV3 and VC-1 keyframe extraction verified against FFmpeg on real public samples (50.91/50.08 dB); WMV1 keyframes supported through a dedicated header path (50.2 dB vs FFmpeg on the committed synthetic fixture) |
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

## Status after requirements reconciliation (planning only, 2026-11-28)

No code was changed and no evidence was produced by this reconciliation. The table
records only that the requirements now have owners and measurable acceptance
criteria. See [REQUIREMENTS-RECONCILIATION.md](../../REQUIREMENTS-RECONCILIATION.md) for
the gap matrix, observed baseline and open decisions.

| Item | Status | Prerequisite / gate |
|---|---|---|
| MS-109 — bookmarks | proposed (M2) | Config v3; no M3 dependency |
| MS-110 — sort controls | proposed (M2) | MS-031 multi-selection remainder; session v3 |
| MS-111 — thumbnail sizing | proposed (M2) | MS-108 memory ceiling; MS-105 re-measurement |
| MS-112 — clipboard paths | proposed (M2) | MS-031 multi-selection remainder |
| MS-113 — window placement | proposed (M2) | X11 only; Wayland addendum in MS-203 |
| MS-204 — archives | proposed (M3) | MS-201 approval and primitives; dependency audit |
| MS-205 — terminal | proposed (M3) | MS-202 approval |
| MS-206 — Trash view | proposed (M3) | MS-201 + MS-207 |
| MS-207 — deletion policy | proposed (M3) | MS-201 trash engine |
| MS-208 — network locations | proposed (M3) | MS-032/MS-040 isolation evidence |
| MS-209 — network discovery | proposed (M4) | Approved bounded mechanism |
| MS-210 — custom actions | proposed (M4) | MS-401 decision |

Do not treat this table as permission to publish a release, tag, or enable write
operations.

## Status after Session 04 (everyday usability implementation)

Implementation evidence is in [`development/SESSION-04.md`](../../development/SESSION-04.md),
screenshots under `design/ui/implementation/session-04/`, and measurements in
[`PERFORMANCE.md`](../../PERFORMANCE.md). Write operations remain unapproved.

| Item | Status | Evidence / remaining work |
|---|---|---|
| MS-109 — bookmarks | passed | Config v3 labels/order migration, async cached availability, add/rename/remove/reorder/open-tab/import, internal drag-and-drop; external XDND not implemented |
| MS-110 — sort controls | passed | Working field menu, adjacent direction button, folders-first, matrix and 100k-entry tests, per-tab session persistence |
| MS-111 — thumbnail sizing | passed (UI scaling partial) | Five editable presets, continuous slider, Ctrl+wheel, keyboard reset, per-tab boxes, scale-aware requests; 4K measurements recorded; full UI HiDPI remains MS-203 |
| MS-112 — clipboard paths | passed | Four commands, context/palette/shortcuts, multi-selection preservation and `xclip` interoperability; newline ambiguity documented |
| MS-113 — window placement | passed for X11 | Versioned window record, restore/primary/manager, maximize/fullscreen and off-screen tests; Wayland positioning remains MS-203 |
| MS-107 — clipboard actions | partial (extended) | Six text commands and URI copy/cut verified; paste remains M3 |
| MS-031 — navigation/sorting | partial (improved) | Multi-selection survives refresh/re-sort; remaining metadata/slow-mount evidence unchanged |
| MS-108 — aggregate memory ceiling | open | 4K XXL cold aggregate 339.1 MiB; MS-108 still required |
| MS-204..MS-210 — archives/trash/network/custom actions | not started | M3/M4 gates unchanged |

Do not treat this table as permission to publish a release, tag, or enable write
operations.

## Status after Session 05 (M0/M1/M2 evidence closure)

Evidence: [`development/SESSION-05.md`](../../development/SESSION-05.md),
[`PERFORMANCE.md`](../../PERFORMANCE.md), Session 04 captures. CI success:
[`46209839834`](https://github.com/sphildreth/millscale/actions/runs/46209839834)
on `174711d`; `v0.0.1` tag on the CI-green pre-Session-04 tree (`1a4f832`).
`v0.0.1-import` preserves the historical import commit `48759f6`; its CI run failed
on the old workflow's missing `libxcb`, remediated by `1d5c41e` and documented.

| Item | Status | Evidence / residual |
|---|---|---|
| M0 — reproducible baseline | closed with documented historical CI link failure | local reproduction; CI success on the pre-Session-04 tree; `v0.0.1`; `cargo deny check` passes with reviewed `ttf-parser` exception |
| M1 — trustworthy foundation | closed on synthetic/legal evidence | MS-010/012/013/020/021/030/031/032/040/108 evidence below; real-media corpus and external audit replaced by maintainer-accepted synthetic evidence/internal review |
| M2 — media workspace alpha | closed for supported format matrix | named workspaces, usability, previews, sorting; WMV1 unsupported and WMV3/VC-1 unverified are explicitly outside claimed coverage |
| MS-011 — unsafe/ABI/parser audit | passed internally (maintainer-accepted) | Session 01/02 audits plus Session 05 review; no independent external auditor for a single-maintainer project |
| MS-013 — fuzzing | passed bounded campaign | 4 targets × 120 s, 0 crashes, new units retained |
| MS-021 — MP4 regression | passed on synthetic 96-file corpus | 96/96 probe and decode; existing PSNR/padding gates |
| MS-022 — codec inventory | passed on synthetic matrix | 18/18 probe; AVI/MKV inventory support added; no real corpus |
| MS-031 — navigation/sorting | passed | 1M entries: 243.6 ms enumeration, 742.7 ms first listing paint, pending 0 |
| MS-032 — slow mount isolation | passed | FUSE/SFTP + 300 ms delay: first UI paint 12.9 ms while slow pane listing took 2.42 s |
| MS-040 — reliability/performance | passed for final photo/navigation soak | 1800 s: app peak 132.4 MiB, aggregate 153.0 MiB, CPU 3.15%, 0 faults; 4K/HEVC/12 MP target miss retained |
| MS-108 — aggregate memory ceiling | passed | `worker_mem_mb` divides a hard `RLIMIT_AS` budget; kernel-limit and fault tests |
| MS-101/MS-102 — codec coverage | passed for supported synthetic matrix; WMV3/VC-1 unverified, WMV1 unsupported | generated MP4/HEVC/MKV/AVI/WMV2 matrix; no legal WMV3/VC1 sample |
| MS-104/105/107/109–113 | passed (Session 02–04 evidence) | previews, 1M/8k measurements, clipboard, bookmarks, sorting, thumbnails, window placement |
| MS-114 — mouse back/forward | passed (Session 06) | X11 8/9 defaults, Settings capture, custom 6/7 and default 8 event-path tests; wheel behaviour retained unless remapped |

Milestone closure means the engineering gates and available evidence are
recorded. It is not a claim of real-world format coverage for WMV1/WMV3/VC-1 or
the <200 MiB integrated process target; both residuals remain visible above.

## Status after Session 07 (M3 file-manager alpha)

Write operations were explicitly approved. Evidence, limitations and manual
commands are in [`development/SESSION-07.md`](../../development/SESSION-07.md).

| Item | Status | Evidence / remaining work |
|---|---|---|
| MS-201 — safe file operations | passed for core operations | copy/move/rename/new-folder/paste/delete; temp+atomic commit; conflict policy; cancellation; source-preservation, symlink, ENOSPC/read-only and stale-view tests |
| MS-202 — desktop integration | partial | foreign `text/uri-list` paste, internal pane drag/drop, terminal and desktop open; external DnD, associations and change watches remain |
| MS-203 — Linux window backend | not started | native Wayland and full HiDPI scaling remain |
| MS-204 — archives | passed for ZIP/TAR/tar.gz/tar.zst create/extract | pure-Rust crates; traversal/link/size guards; archive browsing without extraction remains |
| MS-205 — Open in Terminal | passed | argv-safe cwd and terminal detection |
| MS-206 — Trash view | passed | home + local mounted Trash list, restore, restore-to, delete, empty, empty state |
| MS-207 — deletion policy | passed | Trash default, permanent Shift+Delete, confirmations, no-trash refusal and configurable Delete key |
| MS-208 — network locations | partial | mounted SMB/CIFS/NFS/SSHFS/rclone/GVFS sidebar; manual connection/discovery and credential UI remain |
| MS-103/104/105/107/109–114 | passed | earlier Session 02–06 evidence retained |
| M4 — daily-driver beta | not started (templates only) | `contrib/millscale.desktop` and untested `contrib/millscale.spec`; no package build |

The application is now usable for local file management, Trash, archives and
mounted NAS browsing on X11. M3/M4 are not claimed fully complete while Wayland,
external DnD/watches, restore-to, network discovery and packaging acceptance remain.

## Status after Session 08 (incident remediation + outstanding-work pass)

This session began with the mounted-Trash sweep incident and its mandated
investigation; evidence and hardening are in
[security/](../../security/README.md), the operation audit and
[development/SESSION-08.md](../../development/SESSION-08.md).

| Item | Status | Evidence / remaining work |
|---|---|---|
| Safety incident 2026-11-29 | remediated, documented | `94fa32d` + `4feac9e` hardening with regression tests; incident record under `design/security/`; recovery is a manual maintainer decision, none attempted |
| MS-201 | passed (hardened) | 2026-11-29 operation audit closed F-A1..F-A7; F-A8/F-A9 accepted residual risk; F-A10 (ownership/ACL/xattr/hardlink) tracked |
| MS-202 | partial (notifications done) | scoped inotify watches shipped (`84fda7b`, kernel-level test); **external XDND drag-out and Open-With chooser remain open** with a stated blocker |
| MS-204 | passed incl. list-without-extract | bounded inspector `213e64b`; truncation/cancellation/refusal tests; MS-301 dependency gate unaffected (`cargo deny` ok) |
| MS-206 | passed | home-only Empty Trash documented and guarded; malformed-record reporting and non-UTF-8 labels shipped `625217d`; per-root empty button is covered by the home-only policy decision |
| MS-207 | passed | unchanged + hardened engine |
| MS-208 | passed for mounted locations | manual `network_path` entries, removal, unmounted-scheme explanation shipped `2ee0335`; **bounded discovery (MS-209) deferred to M4 by design** |
| MS-210 | passed | argv-only custom actions with no-shell evidence and load-validation tests `678889a` |
| MS-301 | partial, evidence growing | local `rpmbuild -bb` produces installable RPMs (`f9226b8`); mock clean-chroot and reproducible-build evidence remain open |

The remaining open items are exactly those listed at the end of
[development/SESSION-08.md](../../development/SESSION-08.md): Wayland backend,
external XDND, Open-With chooser, mock packaging, copy-fidelity attributes and
manual event-path captures for the new overlays.
