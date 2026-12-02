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
| MS-109 | P1 M2 | Bookmark management | Labelled/ordered persistence with v2 migration; add/rename/reorder/remove/open-in-tab; unavailable targets explained; target directory unchanged |
| MS-110 | P1 M2 | Independent sort controls | Field menu, direction toggle, folders-first toggle, visible indicator; whole-listing sort; per-pane persistence; session v3 tolerance |
| MS-111 | P1 M2 | Configurable thumbnail sizing and zoom | Editable presets incl. XXL; continuous slider, Ctrl+wheel and keyboard zoom; per-pane persistence; scale-aware native-size requests; budgets re-measured |
| MS-112 | P1 M2 | Clipboard path command set | Full path, filename, parent path and current directory; newline-separated multi-selection; no source writes; Ctrl+Shift+C validated |
| MS-113 | P1 M2 | Window placement persistence | Versioned window record; monitor/geometry/state restore; off-screen clamp; restore/primary/manager modes; Wayland policy recorded with MS-203 |
| MS-114 | P1 M2 | Configurable mouse back/forward buttons | X11 side buttons 8/9 default; Settings capture; duplicate/left-right validation; wheel behaviour preserved unless deliberately remapped |
| MS-201 | P0 M3 | Safe file operations | Plan/commit/cancel/conflict/ENOSPC/race tests; copy/move/rename; freedesktop trash engine; no source deletion on failure |
| MS-202 | P0 M3 | Desktop integration | Clipboard, drag/drop, file associations, file change notifications, scoped watches |
| MS-203 | P0 M3 | Linux window backend | Native Wayland and X11 compatibility, input, scaling, accessibility review |
| MS-204 | P0 M3 | Native archive engine and commands | Pure-Rust ZIP/TAR/tar.gz/tar.zst create/list/extract; traversal, symlink, bomb and overwrite safety; progress/cancel; conflict integration |
| MS-205 | P0 M3 | Open in Terminal | Desktop/configured terminal and login shell; argv-safe working directory; context menu, palette and shortcut; failure reporting |
| MS-206 | P0 M3 | Trash navigation and management | Sidebar Trash; original location/date/size/type; restore, restore-to, permanent delete, empty; async enumeration incl. reachable mounts |
| MS-207 | P0 M3 | Trash and deletion policy | Recoverable default, configurable Delete, permanent Shift+Delete, confirmations with counts/sizes, explicit approval when trash is unavailable, symlink semantics |
| MS-208 | P1 M3 | Network locations and browsing | Configurable Network section for mounted SMB/CIFS/NFS/GVFS and manual mount paths; no credential storage; slow-mount isolation evidence |
| MS-209 | P2 M4 | Bounded network discovery | User-initiated, time-bounded, cancellable discovery; no periodic scans; ephemeral results; manual entry retained |
| MS-210 | P2 M4 | Explicit custom actions | Argv templates with path placeholders, validation, no shell and no plugin runtime; extends MS-401 |
| MS-301 | P0 M4 | Release packaging and readiness | RPM, reproducible builds, documented dependencies, license notices, daily-driver and endurance signoff |
| MS-401 | P2 Later | Optional external actions | Explicit argv-based user action only; no plugins on browsing hot path |

## What not to do next

Do not publish packages, add a plugin framework, move to a GPU renderer without evidence,
rewrite the working parser for elegance, or add write operations before safety design.
Do not interpret M1 as an invitation to implement the entire roadmap in one agent run.

The daily-driver items MS-109..MS-113 and MS-204..MS-210 were added by the
2026-11-28 requirements reconciliation. They are proposals with acceptance
evidence below; they do not reorder M1 or approve M3 write operations.

## Daily-driver backlog detail (proposed, 2026-11-28)

Planning status only. None of these items is started, and M3 items remain blocked by
the approval rule in `AGENTS.md`. Each item is one reviewable change; acceptance
requires every bullet below plus the cross-cutting contract in
[REQUIREMENTS-RECONCILIATION.md](REQUIREMENTS-RECONCILIATION.md) §5. Evidence must
name the exact commands, fixtures, cold/warm cache state and observed output.

### MS-109 — Bookmark management (P1 M2)

- [ ] Config version 3 stores labelled, ordered bookmarks; version 2 path-only lines
      migrate with a derived label; non-UTF-8 path and label round-trip; duplicate
      paths and the 64-entry cap are enforced; corrupt lines warn and are dropped.
- [ ] Registry commands add an arbitrary directory, rename only the label, move an
      entry up/down, remove an entry, open in the active pane and open in a new tab.
      Context menu, palette and keyboard use the same commands and reasons.
      Dragging a directory onto the Bookmarks section adds it, and dragging within
      the section reorders it; neither gesture moves or modifies the source.
- [ ] Sidebar order is Places → Bookmarks → Devices. Missing targets stay visible,
      are visually distinct, expose a reason and never block the UI thread on stat.
- [ ] Tests prove add/remove/rename/reorder leaves the target directory's inode,
      mtime and contents unchanged, and that a failed navigation reports an error.
- [ ] Optional GTK/Nemo import is explicit, read-only, confirmed before saving, and
      reports “nothing found” without touching the source file.
- [ ] `docs/configuration.md` and `docs/getting-started.md` describe labels, order,
      migration and unavailable targets; a reference-host screenshot is captured.

### MS-110 — Independent sort controls (P1 M2)

- [ ] A working field menu, direction toggle and folders-first toggle replace the
      non-functional pane-header chip; the header/control always shows field and
      direction. Clicking a detailed column header still sorts and reverses.
- [ ] Name, Size, Type and Modified are selectable directly; direction and
      folders-first have explicit commands. New default chords are either validated
      against all profiles or deliberately unassigned and documented.
- [ ] Sorting covers the whole filtered listing; cursor/selection behaviour is
      unchanged for metadata-arrival re-sorts and stable for equal keys. A 100k-entry
      synthetic listing sorts without a measurable UI stall beyond the existing
      baseline (report exact timings).
- [ ] Folders-first and sort state persist per tab/pane across restart. Session
      version 3 accepts old sessions, ignores unknown lines with a warning and
      rejects newer versions cleanly; tests cover all three cases.
- [ ] Headless matrix: 4 fields × 2 directions × folders-first on/off × metadata
      loaded/unknown, plus symlinks, directories, non-UTF-8 names and ties.
- [ ] `docs/keyboard-shortcuts.md` and `docs/getting-started.md` describe the
      controls; the dead-control hover state is removed.

### MS-111 — Configurable thumbnail sizing and zoom (P1 M2)

- [ ] Five editable logical presets (Small, Medium, Large, X-Large, XXL) plus custom
      width × height; values are clamped and validated. Slider, Ctrl+wheel and
      keyboard commands change only the active pane/tab; reset restores the
      configured default preset.
- [ ] The exact logical box persists per tab and restores after restart. Changing
      text scale or density does not change thumbnail size, and changing thumbnails
      does not change typography.
- [ ] Requested decode pixels equal `round(logical × ui_scale)`; `ui_scale` is read
      from Xft.dpi or the explicit override. A test captures requested `(tw, th)` and
      proves no low-resolution image is merely upscaled; the per-request cap and its
      user-visible explanation are tested.
- [ ] Cache keys differ for each requested size; changing size regenerates entries;
      old-size entries are evicted under the existing byte budget, not aliased.
- [ ] Ctrl+wheel over a pane zooms that pane and does not scroll; unmodified wheel
      still scrolls. Two panes can hold different sizes simultaneously.
- [ ] Re-run the PERFORMANCE.md thumbnail/scroll/RSS measurements at XXL on the
      reference host (cold and warm cache, 1/2/4 panes). Record queue depth, cache
      size, application RSS and aggregate worker RSS; no bypass of scheduler caps.
- [ ] `docs/configuration.md` and `docs/keyboard-shortcuts.md` document presets,
      custom values, scale override and per-pane behaviour.

### MS-112 — Clipboard path command set (P1 M2)

- [ ] Four commands: full path, filename, parent path, current directory. All are
      in the registry, context menu and palette; `Ctrl+Shift+C` remains full-path and
      is confirmed conflict-free by the live keymap tests.
- [ ] Multi-selection produces a newline-separated list sorted by entry index; spaces,
      Unicode and leading dashes round-trip unchanged; no NUL truncation and no
      newline normalization beyond the documented limitation.
- [ ] Parent path for multiple selections is the newline-separated list of distinct
      containing directories; filename is disabled only when nothing is selected;
      current directory always means the active pane.
- [ ] Tests cover single/multiple selected items, empty selection, refresh+selection
      after the MS-031 fix, and prove no source file, mtime or transfer is touched.
- [ ] `docs/keyboard-shortcuts.md` and `docs/getting-started.md` list the commands
      and the newline limitation.

### MS-113 — Window placement persistence (P1 M2)

- [ ] A versioned `window` record stores observed normal geometry, state,
      pre-maximise geometry and monitor identity; the placement preference lives in
      `config`. Missing/corrupt/unknown-version records fall back safely with a
      message, not a crash.
- [ ] On X11, restore position, size and maximized/fullscreen state; leaving
      maximized/fullscreen returns to the saved normal geometry. `primary` and
      `manager` modes behave as documented.
- [ ] Pure geometry tests cover monitor removal, negative coordinates, a saved size
      larger than the current display and a rectangle entirely in a monitor seam:
      the result always keeps a usable titlebar area on an available display.
- [ ] No startup blocking work beyond one bounded display query and a small file
      read; no geometry write on every mouse move, only on meaningful changes/exit.
- [ ] Wayland limitations are recorded as input to MS-203; the application does not
      claim compositor-independent positioning.
- [ ] Exact `xrandr`/geometry output and restart evidence are captured on the
      reference host; `docs/configuration.md` documents the placement setting.

### MS-204 — Native archive engine and commands (P0 M3; needs MS-201 approval)

- [ ] Dependency gate first: `zip`, `tar`, `flate2` (Rust backend), `ruzstd` are
      audited for license, features, build scripts and native code; THIRD_PARTY.md
      and `deny.toml` are updated. No C/C++ backend or external `tar`/`unzip` process.
- [ ] Create/extract ZIP, TAR, tar.gz and tar.zst; extract to the current directory,
      a new directory, or a user-selected destination; list contents without
      extracting. Commands are exposed through the context menu and palette with
      configurable shortcuts subject to conflict validation. If pure-Rust tar.zst
      creation fails the gate, report extraction-only and do not substitute a native
      library.
- [ ] Extraction rejects absolute paths, `..`, NUL and platform escapes, device/FIFO
      entries, unsafe symlink/hardlink targets and setuid/setgid restoration. Entry
      count, per-entry size, total output, ratio, depth and time limits are enforced
      and reported when hit.
- [ ] Overwrites use the conflict workflow. Cancellation, ENOSPC, read-only output
      and failure leave no partially trusted destination; temporary entries are
      cleaned up. No archive I/O executes on the UI thread.
- [ ] Progress and cancellation states are visible; completion reports created or
      extracted counts and any skipped/failed entries (never only successes).
- [ ] Fixtures are synthetic and legally redistributable. Tests cover traversal,
      symlink escape, bombs, corrupt headers, unsupported compression, cancellation
      and conflict paths. Archive listing memory is bounded.
- [ ] Measured create/extract throughput and peak memory for a synthetic multi-GB
      tree are recorded; `docs/` gains an archives page.

### MS-205 — Open in Terminal (P0 M3; needs MS-202 approval)

- [ ] Terminal detection prefers `xdg-terminal-exec`, then a documented terminal
      list, then a validated user argv override. Missing terminal and spawn failure
      produce actionable errors.
- [ ] Working directory is passed via process state, never a shell string; the
      login shell is the system-configured one unless explicitly overridden. No
      password, environment secret or shell interpolation is logged.
- [ ] Command is available from context menu, palette and the configured shortcut;
      it accepts the active directory or a selected directory with defined semantics.
- [ ] A fake terminal captures argv/cwd; paths containing spaces, quotes, `$()`, `;`
      and newlines prove no shell evaluation. Tests also cover no terminal installed.
- [ ] `docs/getting-started.md`/`docs/keyboard-shortcuts.md` document detection,
      override and security behaviour.

### MS-206 — Trash navigation and management (P0 M3; needs MS-201/MS-207)

- [ ] Configurable sidebar Trash item, visible by default, with an explicit empty
      state. A synthetic trash fixture renders original location, deletion date,
      size and type without UI-thread filesystem work.
- [ ] Restore, restore-to, permanent delete and empty-trash are registry commands
      with confirmations and the standard conflict workflow; the view refreshes after
      each action.
- [ ] Enumeration and size calculation are asynchronous, bounded and cancellable.
      Unreachable mounts are reported and skipped; a delayed-mount fixture proves the
      UI and another pane stay responsive.
- [ ] Home trash and reachable per-mount trash are discovered from the freedesktop
      layout; malformed `.trashinfo`, foreign entries and symlinked trash roots are
      reported and never deleted outside the owned trash directories.
- [ ] Restoring a non-UTF-8 original path preserves raw bytes where possible and
      labels records that other file managers may not read.
- [ ] Tests include empty trash, corrupt records, restore conflict, restore-to missing
      parent and permission-denied; `docs/` gains a Trash page.

### MS-207 — Trash and deletion policy (P0 M3; engine in MS-201)

- [ ] Policy consumes the MS-201 freedesktop engine: home and per-mount trash,
      same-filesystem rename, `.trashinfo` original path/deletion date, restore, and
      refusal when no compliant trash exists. Interoperability is checked against a
      second file manager or the specification's test layout.
- [ ] Defaults: Delete = trash, Shift+Delete = permanent, operation confirmations
      off by default (`confirm_operations`, Settings → General).
      `delete_key = permanent` changes only the default map; the resulting map passes
      the conflict checker, and Shift+Delete always resolves to the permanent command.
- [ ] Confirmations, when enabled, state recoverability, item count and total size
      when known. Cancel performs no filesystem change. Emptying Trash uses the same
      setting.
- [ ] No trash available: explain why and require explicit permanent-deletion
      approval; tests prove there is no silent fallback. Read-only destinations and
      ENOSPC leave sources intact.
- [ ] Symlink trash/delete/restore operates on the link; tests prove the target is not
      followed or recursively deleted. Restore conflicts use the standard workflow.
- [ ] No deletion or trash enumeration runs on the UI thread. `docs/` documents the
      policy, confirmations and unsupported-filesystem behaviour.

### MS-208 — Network locations and browsing (P1 M3; needs MS-032/MS-040 evidence)

- [ ] Configurable Network sidebar lists existing `cifs`/`smb3`/`nfs`/`nfs4`/
      `fuse.sshfs` mounts (plus configured types) and reachable `/run/user/$UID/gvfs`
      mounts; local mounts are excluded. Manual absolute mount paths are always
      accepted, and remote locations can be bookmarked through MS-109.
- [ ] An unmounted `smb://`/`nfs://` request explains how to mount it or invokes only
      a documented, user-invoked system helper; Millscale never fabricates a
      connection.
- [ ] Credential audit: no password in `config`, argv, environment dump or logs;
      authentication is delegated to the OS/desktop stack. Tests inspect written
      configuration and spawned argv.
- [ ] Slow/unreachable mount fixture: navigation and metadata stay on workers with
      per-mount backpressure; another pane remains interactive and the affected pane
      shows stale/unavailable state. Report exact latency and the abandoned-work bound.
- [ ] Discovery is not required for this item beyond already-mounted locations;
      MS-209 owns bounded active discovery. `docs/` gains a Network page.

### MS-209 — Bounded network discovery (P2 M4)

- [ ] Discovery runs only after an explicit user action, is cancellable, respects a
      documented time bound and never repeats on a timer or in the background after
      cancel/close. Results are ephemeral until explicitly saved.
- [ ] Manual connection/location entry remains available and is never disabled by a
      discovery failure or timeout.
- [ ] Tests use a synthetic responder or mock helper and prove cancel, timeout,
      empty results and no post-cancel work. No credential is logged.
- [ ] Deferred if no bounded, dependency-compliant discovery mechanism is approved;
      the deferral is reported, not hidden.

### MS-210 — Explicit custom actions (P2 M4; extends MS-401)

- [ ] Actions are argv templates with `%f`, `%F` and `%d` placeholders; no shell is
      evaluated, no plugin runtime is introduced, and core file management never
      depends on any action being configured.
- [ ] Invalid actions are rejected at load with a warning; a failing action reports
      exit status/stderr summary without leaking secrets.
- [ ] Tests cover spaces, quotes, newline in filenames, multi-selection argv order,
      empty selection and a malicious template that would inject shell syntax.
- [ ] `docs/configuration.md` documents the format; `design/` records the argv
      contract and the explicit refusal of a plugin runtime.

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
criteria. See [REQUIREMENTS-RECONCILIATION.md](REQUIREMENTS-RECONCILIATION.md) for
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

Implementation evidence is in [`development/SESSION-04.md`](development/SESSION-04.md),
screenshots under `design/ui/implementation/session-04/`, and measurements in
[`PERFORMANCE.md`](PERFORMANCE.md). Write operations remain unapproved.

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

Evidence: [`development/SESSION-05.md`](development/SESSION-05.md),
[`PERFORMANCE.md`](PERFORMANCE.md), Session 04 captures. CI success:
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

### MS-114 — Configurable mouse back/forward buttons (P1 M2)

- [x] X11 button 8 = back and 9 = forward by default; the buttons invoke the
      central `navigation.back`/`navigation.forward` commands without changing
      wheel scrolling (4/5).
- [x] Settings → Desktop exposes back/forward assignments; clicking a row captures
      the next mouse button and persists it in `config`.
- [x] Left/right clicks are rejected; duplicate assignments swap the previous
      value, and duplicate hand-edited config is corrected with a warning.
- [x] Pure mapping tests cover defaults, custom pairs and wheel buttons;
      documentation covers capture, reserved clicks and deliberate 4/5 remapping.

## Status after Session 07 (M3 file-manager alpha)

Write operations were explicitly approved. Evidence, limitations and manual
commands are in [`development/SESSION-07.md`](development/SESSION-07.md).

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
[security/](security/README.md), the operation audit and
[development/SESSION-08.md](development/SESSION-08.md).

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
[development/SESSION-08.md](development/SESSION-08.md): Wayland backend,
external XDND, Open-With chooser, mock packaging, copy-fidelity attributes and
manual event-path captures for the new overlays.
