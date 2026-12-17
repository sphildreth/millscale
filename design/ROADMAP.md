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

## Current status

> **This roadmap does not track status.**
> [`development/ACCEPTANCE-MATRIX.md`](development/ACCEPTANCE-MATRIX.md) is the
> living record of what is verified, with its evidence column. The dated
> per-session tables that used to live at the foot of this file are now in
> [`history/status/ROADMAP-STATUS-LOG.md`](history/status/ROADMAP-STATUS-LOG.md);
> they are historical records and several of them are already wrong about the
> code they describe. Read them as evidence of what was believed on that date,
> never as current state.

The backlog below is keyed `MS-###`; the acceptance matrix is keyed mostly `R##`.
Those two namespaces do not join on their own, so the join is recorded here. The
`R` column comes from
[`REQUIREMENTS-RECONCILIATION.md`](REQUIREMENTS-RECONCILIATION.md) §4.

| Backlog | Requirement | Status of record | Evidence checked for this table |
|---|---|---|---|
| MS-109 Bookmarks | R15 | done (Session 08 record) | `config::tests`: `version_two_bookmarks_migrate_to_labelled_entries`, `bookmark_labels_with_spaces_are_readable_in_hand_written_config`, `config_roundtrips_values_and_bookmarks`; `bookmark.rename` command; `--bookmark-add/rename/remove/move/open-tab` harness |
| MS-110 Sorting | R16 | done (Session 08 record) | commands `view.sort_name/size/type/date`, `view.sort_direction`, `view.folders_first`; `model::tests` (14) |
| MS-111 Thumbnail sizing | R17 | done (Session 08 record) | ADR 0011; `app::tests`: `physical_thumbnail_requests_follow_display_scale`, `preset_dimension_parser_accepts_box_or_single_height`, `thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale` |
| MS-112 Clipboard paths | R21 | done (Session 08 record) | commands `clipboard.copy_path/filename/parent/directory`; `--copy-path --copy-kind` harness |
| MS-113 Window placement | R20 | done (Session 08 record) | ADR 0008; matrix `MS-202b`; `window::tests` (8) |
| MS-114 Mouse back/forward | — (added after §4) | done (Session 06 record) | `config::tests::mouse_button_mapping_round_trips_and_rejects_duplicates`; `x11::tests` (3) |
| MS-115 Recursive search | — (maintainer request 2026-12-04) | done (Session 12 record) | ADR 0016; `search::tests` (18) + app tests (8); matrix row `MS-115`; `SESSION-12.md` measurements |
| MS-116 Batch rename | R13 | done (Session 14 record) | `ops::tests::batch_rename_*` (4) and `app::tests::batch_*` (4); matrix row `BR-1`; `docs/file-operations.md` |
| MS-117 Archive browsing | R18 | done (Session 14 record) | `millscale_archive::read_entry`/`extract_selected`; `ops::tests::archive_preview_*`/`extract_entries_*`; `app::tests::archive_*`; matrix row `ARCH-1`; `docs/archives.md` |
| MS-201 File operations | R22 (engine) | done, hardened | `ops::tests` (24); Session 07/08 records + 2026-11-29 operation audit F-A1..F-A9 |
| MS-202 Desktop integration | — | partial | matrix `MS-202a` (XDND) and `MS-202b` (placement) done; `openwith::tests` (12), `x11::tests` (3), `watch::tests` (3) |
| MS-203 Window backend | — | X11 done; Wayland matrix-verified, capture pending | matrix `MS-203a`–`MS-203f`; `design/WAYLAND.md` |
| MS-204 Archives | R18 | done | matrix `MS-204`; ADR 0010; `ops::tests::zip_extraction_refuses_path_traversal` |
| MS-205 Open in Terminal | R19 | done | matrix `MS-205`; `terminal::tests` (2) |
| MS-206 Trash navigation | R23 | done | `ops::tests`: `empty_home_trash_pairs_records_and_never_touched_other_children`, `empty_home_trash_refuses_symlinked_and_non_directory_children`, `restore_prefix_is_derived_for_mount_trash_roots_only`, `trash_restore_metadata_is_confined_to_its_owning_mount`; matrix `FO-06` |
| MS-207 Deletion policy | R22 | done | ADR 0009, 0014, 0015; `config::tests::operation_confirmation_is_opt_in_and_round_trips` |
| MS-208 Network locations | R24 | done for mounted | `config::tests::network_paths_roundtrip_and_reject_relative_paths`; commands `network.add/remove/discover`; `docs/getting-started.md` |
| MS-209 Bounded discovery | R24 | **shipped** — the Session 08 deferral was later reversed | matrix `MS-209` VERIFIED (fixture); `discover::tests` (8) |
| MS-210 Custom actions | R18 | done | `config::tests::custom_actions_roundtrip_and_invalid_lines_are_rejected`; `actions::tests` (4); command `file.run_action` |
| MS-301 Packaging | — | built, not published | matrix `MS-301a`–`MS-301e`; the matrix publication row is the open one |

Every test name and command id in that column was read out of the tree
(`cargo test --bin millscale -- --list`, 164 tests, and the command registry).
Where the table says "Session NN record", the status comes from that session's
document and **not** from a matrix row — those items have no matrix row, which is
itself a traceability gap recorded under "What is still open" below. This table
states what exists; it does not re-verify that it satisfies every bullet.

Two entries above are corrections, not summaries, and they matter because both
were previously recorded the wrong way:

- **MS-203 was listed "not started"** in the Session 07 record although the
  Wayland work was already merged and later evidenced as `MS-203a`–`MS-203f`.
- **MS-209 was listed "deferred to M4 by design"** in the Session 08 record, but
  bounded, cancellable, user-initiated discovery ships in `discover.rs` and the
  acceptance matrix marks it VERIFIED. Its backlog heading below still says
  "(P2 M4)"; the milestone label is stale, the code is not.

### What is still open on this roadmap

Per-bullet acceptance re-verification. The `- [ ]` boxes in the sections below
are the **acceptance definitions written when the items were proposed**. They
have not been re-walked one box at a time against the shipped tests, and this
change deliberately does **not** tick them: the item-level status of record comes
from the matrix, and flipping 67 boxes without executing their evidence would
manufacture exactly the kind of unearned green this file is being corrected for.
Closing them is a named task: walk each bullet to a named test, measurement or
artifact, tick it or annotate why it cannot be ticked, and record the pass in
`development/`.

The open engineering items are those the acceptance matrix leaves open: the
Wayland capture for `MS-203`, `F-A10` copy fidelity (owner/ACL/xattr/hardlink),
and `MS-301` publication (mock clean-chroot, reproducibility, signing, upload).

Two traceability gaps are recorded here rather than silently repaired, because
closing them needs evidence work, not editing:

- **No matrix rows for MS-109..MS-114, MS-201, MS-206, MS-207, MS-208, MS-210.**
  Ten backlog items carry a status only in a dated session document. They need
  matrix rows with an evidence column, or the session records need to be
  promoted, so that "done" is always answerable from the living record alone.
- **MS-209's third acceptance bullet was not met, and now is.** It asks for tests
  that "prove cancel, timeout, empty results and no post-cancel work" and that no
  credential is logged. On review only cancellation and missing-helper behaviour
  were covered (8 tests); timeout, empty results, post-cancel work and credential
  freedom had no test, so the item's `VERIFIED` status was overstated. Five tests
  were added (`discover::tests` 8 → 13), the three helper argv lists were extracted
  into `avahi_args`/`smbclient_args`/`showmount_args` so anonymity is asserted
  rather than commented, and writing them surfaced a real defect: `discover()`
  returned `cancelled == false` for a run cancelled before it began on a host with
  no network mounts, which reads to a user as "nothing on the network". Row
  `MS-209-GAP` records all of it. A **synthetic responder** for the live query
  paths — instead of argv and fixture assertions — is still open.
- **`check.sh` was not deterministic.** Two independent flaky tests were found and
  fixed in this pass; see row `TEST-DET`. Any "all gates passed" claim written
  before it rests on a single sample of a suite that could fail on an unchanged
  tree, and should be read accordingly.

## Initial backlog

All items were open at import; see **Current status** above for what is done now.
P0 means milestone blocker, not permission to implement out of order. No new issue may be considered done until its acceptance evidence exists.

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
| MS-204 | P0 M3 | Native archive engine and commands | Pure-Rust ZIP/TAR/tar.gz/tar.zst create/list/extract; tar.bz2 extraction/browsing and plain `.bz2` decompression (ADR 0020, no bzip2 creation); traversal, symlink, bomb and overwrite safety; progress/cancel; conflict integration |
| MS-205 | P0 M3 | Open in Terminal | Desktop/configured terminal and login shell; argv-safe working directory; context menu, palette and shortcut; failure reporting |
| MS-206 | P0 M3 | Trash navigation and management | Sidebar Trash; original location/date/size/type; restore, restore-to, permanent delete, empty; async enumeration incl. reachable mounts |
| MS-207 | P0 M3 | Trash and deletion policy | Recoverable default, configurable Delete, permanent Shift+Delete, confirmations with counts/sizes, explicit approval when trash is unavailable, symlink semantics |
| MS-208 | P1 M3 | Network locations and browsing | Configurable Network section for mounted SMB/CIFS/NFS/GVFS and manual mount paths; no credential storage; slow-mount isolation evidence |
| MS-209 | P2 M4 | Bounded network discovery | User-initiated, time-bounded, cancellable discovery; no periodic scans; ephemeral results; manual entry retained |
| MS-210 | P2 M4 | Explicit custom actions | Argv templates with path placeholders, validation, no shell and no plugin runtime; extends MS-401 |
| MS-211 | P2 M4 | Custom Open With items | Millscale-local installed-application pins and shell-free command templates; chooser add/manage, application picker, scope, atomic bounded catalogue (ADR 0029) |
| MS-212 | P2 M4 | Completed operation report policy | Auto-close clean successful copy/move reports by default; opt-in close confirmation; failures and skips always remain (ADR 0030) |
| MS-213 | P2 M4 | Input-method (IME) preedit and commit | Pure-Rust X11 IBus/XIM and Wayland `zwp_text_input_v3` support for Millscale text fields; no C libraries, no candidate-window rendering; requires its own ADR before implementation |
| MS-115 | P1 M4 | Recursive find and content search | Simple and advanced overlay; files, directories and file contents; bounded cancellable worker; measured search times; no UI-thread filesystem I/O |
| MS-301 | P0 M4 | Release packaging and readiness | RPM, reproducible builds, documented dependencies, license notices, daily-driver and endurance signoff |
| MS-401 | P2 Later | Optional external actions | Explicit argv-based user action only; no plugins on browsing hot path |

## What not to do next

Do not publish packages, add a plugin framework, move to a GPU renderer without evidence,
rewrite the working parser for elegance, or add write operations before safety design.
Do not interpret M1 as an invitation to implement the entire roadmap in one agent run.

The daily-driver items MS-109..MS-114 and MS-204..MS-210 were added by the
2026-11-28 requirements reconciliation.

## Daily-driver backlog detail (proposed 2026-11-28)

These are the acceptance **definitions** written when the items were proposed, and
they are what an item has to satisfy. They are not a status list — see **Current
status** above, whose join table gives each item's status of record and where its
evidence lives, and note that several of these headings carry a milestone or
"needs approval" annotation that the delivered work has overtaken.

Each item was landed as one reviewable change. Acceptance for an item means every
bullet below plus the cross-cutting contract in
[REQUIREMENTS-RECONCILIATION.md](REQUIREMENTS-RECONCILIATION.md) §5, with evidence
naming the exact commands, fixtures, cold/warm cache state and observed output.
The 2026-12-09 traceability pass walked all 74 bullets; see
[development/TRACEABILITY-2026-12-09.md](development/TRACEABILITY-2026-12-09.md).
Seventy are ticked against the fresh 713-test suite, matrix rows or code paths.
Four measurement/capture bullets (MS-111.6, MS-113.6, MS-204.7, MS-208.4) remain
unticked and are annotated there because this pass did not re-run them.

### MS-109 — Bookmark management (P1 M2)

- [x] Config version 3 stores labelled, ordered bookmarks; version 2 path-only lines
      migrate with a derived label; non-UTF-8 path and label round-trip; duplicate
      paths and the 64-entry cap are enforced; corrupt lines warn and are dropped.
- [x] Registry commands add an arbitrary directory, rename only the label, move an
      entry up/down, remove an entry, open in the active pane and open in a new tab.
      Context menu, palette and keyboard use the same commands and reasons.
      Dragging a directory onto the Bookmarks section adds it, and dragging within
      the section reorders it; neither gesture moves or modifies the source.
- [x] Sidebar order is Places → Bookmarks → Devices. Missing targets stay visible,
      are visually distinct, expose a reason and never block the UI thread on stat.
- [x] Tests prove add/remove/rename/reorder leaves the target directory's inode,
      mtime and contents unchanged, and that a failed navigation reports an error.
- [x] Optional GTK/Nemo import is explicit, read-only, confirmed before saving, and
      reports “nothing found” without touching the source file.
- [x] `docs/configuration.md` and `docs/getting-started.md` describe labels, order,
      migration and unavailable targets; a reference-host screenshot is captured.

### MS-110 — Independent sort controls (P1 M2)

- [x] A working field menu, direction toggle and folders-first toggle replace the
      non-functional pane-header chip; the header/control always shows field and
      direction. Clicking a detailed column header still sorts and reverses.
- [x] Name, Size, Type and Modified are selectable directly; direction and
      folders-first have explicit commands. New default chords are either validated
      against all profiles or deliberately unassigned and documented.
- [x] Sorting covers the whole filtered listing; cursor/selection behaviour is
      unchanged for metadata-arrival re-sorts and stable for equal keys. A 100k-entry
      synthetic listing sorts without a measurable UI stall beyond the existing
      baseline (report exact timings).
- [x] Folders-first and sort state persist per tab/pane across restart. Session
      version 3 accepts old sessions, ignores unknown lines with a warning and
      rejects newer versions cleanly; tests cover all three cases.
- [x] Headless matrix: 4 fields × 2 directions × folders-first on/off × metadata
      loaded/unknown, plus symlinks, directories, non-UTF-8 names and ties.
- [x] `docs/keyboard-shortcuts.md` and `docs/getting-started.md` describe the
      controls; the dead-control hover state is removed.

### MS-111 — Configurable thumbnail sizing and zoom (P1 M2)

- [x] Five editable logical presets (Small, Medium, Large, X-Large, XXL) plus custom
      width × height; values are clamped and validated. Slider, Ctrl+wheel and
      keyboard commands change only the active pane/tab; reset restores the
      configured default preset.
- [x] The exact logical box persists per tab and restores after restart. Changing
      text scale or density does not change thumbnail size, and changing thumbnails
      does not change typography.
- [x] Requested decode pixels equal `round(logical × ui_scale)`; `ui_scale` is read
      from Xft.dpi or the explicit override. A test captures requested `(tw, th)` and
      proves no low-resolution image is merely upscaled; the per-request cap and its
      user-visible explanation are tested.
- [x] Cache keys differ for each requested size; changing size regenerates entries;
      old-size entries are evicted under the existing byte budget, not aliased.
- [x] Ctrl+wheel over a pane zooms that pane and does not scroll; unmodified wheel
      still scrolls. Two panes can hold different sizes simultaneously.
- [ ] Re-run the PERFORMANCE.md thumbnail/scroll/RSS measurements at XXL on the
      reference host (cold and warm cache, 1/2/4 panes). Record queue depth, cache
      size, application RSS and aggregate worker RSS; no bypass of scheduler caps.
- [x] `docs/configuration.md` and `docs/keyboard-shortcuts.md` document presets,
      custom values, scale override and per-pane behaviour.

### MS-112 — Clipboard path command set (P1 M2)

- [x] Four commands: full path, filename, parent path, current directory. All are
      in the registry, context menu and palette; `Ctrl+Shift+C` remains full-path and
      is confirmed conflict-free by the live keymap tests.
- [x] Multi-selection produces a newline-separated list sorted by entry index; spaces,
      Unicode and leading dashes round-trip unchanged; no NUL truncation and no
      newline normalization beyond the documented limitation.
- [x] Parent path for multiple selections is the newline-separated list of distinct
      containing directories; filename is disabled only when nothing is selected;
      current directory always means the active pane.
- [x] Tests cover single/multiple selected items, empty selection, refresh+selection
      after the MS-031 fix, and prove no source file, mtime or transfer is touched.
- [x] `docs/keyboard-shortcuts.md` and `docs/getting-started.md` list the commands
      and the newline limitation.

### MS-113 — Window placement persistence (P1 M2)

- [x] A versioned `window` record stores observed normal geometry, state,
      pre-maximise geometry and monitor identity; the placement preference lives in
      `config`. Missing/corrupt/unknown-version records fall back safely with a
      message, not a crash.
- [x] On X11, restore position, size and maximized/fullscreen state; leaving
      maximized/fullscreen returns to the saved normal geometry. `primary` and
      `manager` modes behave as documented.
- [x] Pure geometry tests cover monitor removal, negative coordinates, a saved size
      larger than the current display and a rectangle entirely in a monitor seam:
      the result always keeps a usable titlebar area on an available display.
- [x] No startup blocking work beyond one bounded display query and a small file
      read; no geometry write on every mouse move, only on meaningful changes/exit.
- [x] Wayland limitations are recorded as input to MS-203; the application does not
      claim compositor-independent positioning.
- [ ] Exact `xrandr`/geometry output and restart evidence are captured on the
      reference host; `docs/configuration.md` documents the placement setting.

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

### MS-204 — Native archive engine and commands (P0 M3; needs MS-201 approval)

- [x] Dependency gate first: `zip`, `tar`, `flate2` (Rust backend), `ruzstd` are
      audited for license, features, build scripts and native code; THIRD_PARTY.md
      and `deny.toml` are updated. No C/C++ backend or external `tar`/`unzip` process.
- [x] Create/extract ZIP, TAR, tar.gz and tar.zst; extract tar.bz2 and plain `.bz2`
      (ADR 0020; bzip2 creation is not offered); extract to the current directory,
      a new directory, or a user-selected destination; list contents without
      extracting. Commands are exposed through the context menu and palette with
      configurable shortcuts subject to conflict validation. If pure-Rust tar.zst
      creation fails the gate, report extraction-only and do not substitute a native
      library.
- [x] Extraction rejects absolute paths, `..`, NUL and platform escapes, device/FIFO
      entries, unsafe symlink/hardlink targets and setuid/setgid restoration. Entry
      count, per-entry size, total output, ratio, depth and time limits are enforced
      and reported when hit.
- [x] Overwrites use the conflict workflow. Cancellation, ENOSPC, read-only output
      and failure leave no partially trusted destination; temporary entries are
      cleaned up. No archive I/O executes on the UI thread.
- [x] Progress and cancellation states are visible; completion reports created or
      extracted counts and any skipped/failed entries (never only successes).
- [x] Fixtures are synthetic and legally redistributable. Tests cover traversal,
      symlink escape, bombs, corrupt headers, unsupported compression, cancellation
      and conflict paths. Archive listing memory is bounded.
- [ ] Measured create/extract throughput and peak memory for a synthetic multi-GB
      tree are recorded; `docs/` gains an archives page.

### MS-205 — Open in Terminal (P0 M3; needs MS-202 approval)

- [x] Terminal detection prefers `xdg-terminal-exec`, then a documented terminal
      list, then a validated user argv override. Missing terminal and spawn failure
      produce actionable errors.
- [x] Working directory is passed via process state, never a shell string; the
      login shell is the system-configured one unless explicitly overridden. No
      password, environment secret or shell interpolation is logged.
- [x] Command is available from context menu, palette and the configured shortcut;
      it accepts the active directory or a selected directory with defined semantics.
- [x] A fake terminal captures argv/cwd; paths containing spaces, quotes, `$()`, `;`
      and newlines prove no shell evaluation. Tests also cover no terminal installed.
- [x] `docs/getting-started.md`/`docs/keyboard-shortcuts.md` document detection,
      override and security behaviour.

### MS-206 — Trash navigation and management (P0 M3; needs MS-201/MS-207)

- [x] Configurable sidebar Trash item, visible by default, with an explicit empty
      state. A synthetic trash fixture renders original location, deletion date,
      size and type without UI-thread filesystem work.
- [x] Restore, restore-to, permanent delete and empty-trash are registry commands
      with confirmations and the standard conflict workflow; the view refreshes after
      each action.
- [x] Enumeration and size calculation are asynchronous, bounded and cancellable.
      Unreachable mounts are reported and skipped; a delayed-mount fixture proves the
      UI and another pane stay responsive.
- [x] Home trash and reachable per-mount trash are discovered from the freedesktop
      layout; malformed `.trashinfo`, foreign entries and symlinked trash roots are
      reported and never deleted outside the owned trash directories.
- [x] Restoring a non-UTF-8 original path preserves raw bytes where possible and
      labels records that other file managers may not read.
- [x] Tests include empty trash, corrupt records, restore conflict, restore-to missing
      parent and permission-denied; `docs/` gains a Trash page.

### MS-207 — Trash and deletion policy (P0 M3; engine in MS-201)

- [x] Policy consumes the MS-201 freedesktop engine: home and per-mount trash,
      same-filesystem rename, `.trashinfo` original path/deletion date, restore, and
      refusal when no compliant trash exists. Interoperability is checked against a
      second file manager or the specification's test layout.
- [x] Defaults: Delete = trash, Shift+Delete = permanent, operation confirmations
      off by default (`confirm_operations`, Settings → General).
      `delete_key = permanent` changes only the default map; the resulting map passes
      the conflict checker, and Shift+Delete always resolves to the permanent command.
- [x] Confirmations, when enabled, state recoverability, item count and total size
      when known. Cancel performs no filesystem change. Emptying Trash uses the same
      setting.
- [x] No trash available: explain why and require explicit permanent-deletion
      approval; tests prove there is no silent fallback. Read-only destinations and
      ENOSPC leave sources intact.
- [x] Symlink trash/delete/restore operates on the link; tests prove the target is not
      followed or recursively deleted. Restore conflicts use the standard workflow.
- [x] No deletion or trash enumeration runs on the UI thread. `docs/` documents the
      policy, confirmations and unsupported-filesystem behaviour.

### MS-208 — Network locations and browsing (P1 M3; needs MS-032/MS-040 evidence)

- [x] Configurable Network sidebar lists existing `cifs`/`smb3`/`nfs`/`nfs4`/
      `fuse.sshfs` mounts (plus configured types) and reachable `/run/user/$UID/gvfs`
      mounts; local mounts are excluded. Manual absolute mount paths are always
      accepted, and remote locations can be bookmarked through MS-109.
- [x] An unmounted `smb://`/`nfs://` request explains how to mount it or invokes only
      a documented, user-invoked system helper; Millscale never fabricates a
      connection.
- [x] Credential audit: no password in `config`, argv, environment dump or logs;
      authentication is delegated to the OS/desktop stack. Tests inspect written
      configuration and spawned argv.
- [ ] Slow/unreachable mount fixture: navigation and metadata stay on workers with
      per-mount backpressure; another pane remains interactive and the affected pane
      shows stale/unavailable state. Report exact latency and the abandoned-work bound.
- [x] Discovery is not required for this item beyond already-mounted locations;
      MS-209 owns bounded active discovery. `docs/` gains a Network page.

### MS-209 — Bounded network discovery (was P2 M4; shipped in the M3 window)

- [x] Discovery runs only after an explicit user action, is cancellable, respects a
      documented time bound and never repeats on a timer or in the background after
      cancel/close. Results are ephemeral until explicitly saved.
- [x] Manual connection/location entry remains available and is never disabled by a
      discovery failure or timeout.
- [x] Tests use a synthetic responder or mock helper and prove cancel, timeout,
      empty results and no post-cancel work. No credential is logged.
- [x] Deferred if no bounded, dependency-compliant discovery mechanism is approved;
      the deferral is reported, not hidden.

### MS-210 — Explicit custom actions (P2 M4; extends MS-401)

- [x] Actions are argv templates with `%f`, `%F` and `%d` placeholders; no shell is
      evaluated, no plugin runtime is introduced, and core file management never
      depends on any action being configured.
- [x] Invalid actions are rejected at load with a warning; a failing action reports
      exit status/stderr summary without leaking secrets.
- [x] Tests cover spaces, quotes, newline in filenames, multi-selection argv order,
      empty selection and a malicious template that would inject shell syntax.
- [x] `docs/configuration.md` documents the format; `design/` records the argv
      contract and the explicit refusal of a plugin runtime.

### MS-115 — Recursive find and content search (P1 M4; maintainer request 2026-12-04)

- [x] A registry command (`search.find`, `Ctrl+Shift+F` in the built-in profiles),
      application menu entry, command-palette entry and a toolbar button where the
      toolbar has room open one Search overlay. Simple mode has one query field,
      subfolder/contact options and a **Search inside files** toggle; Advanced mode
      adds name, content, extension, size and option criteria. Both are reachable
      from the same overlay and share one result list.
- [x] The overlay finds files **and** directories by name or path and searches
      inside regular files. Results stream while the walk runs; the status line
      distinguishes searching, complete, cancelled, failed and capped, and reports
      visited/skipped/error counts.
- [x] Everything runs on the `ms-search` worker. The UI thread performs no
      `read_dir`, `stat`, `open` or file read for the search; the event loop is
      woken by the worker and drains bounded batches. Closing the overlay cancels
      and exits the worker.
- [x] Hard bounds are enforced and tested: 5,000 retained hits, 2,000,000 visited
      entries, 60 s wall clock, depth 64, 8 MiB content cap (64 MiB advanced
      maximum), 64 KiB chunks, 4 KiB snippet, 20 reported lines per file. Unreadable
      entries are counted and skipped. Symlinks are never followed. The walk stays
      on the starting filesystem unless explicitly told otherwise.
- [x] Activating a directory result navigates to it; activating a file result
      navigates to its parent and selects the file by raw name bytes. Search never
      copies, moves, renames or deletes anything and writes no configuration,
      cache or log entry.
- [x] Unit tests cover case-insensitive/glob/whole-word matching, binary and
      oversized file skipping, hidden/dir/extension/size filters, non-UTF-8 names,
      symlink cycles, cancellation, result caps, unreadable directories and batch
      streaming. App tests cover command entry, overlay key routing, batch
      application and reveal-in-pane. A scripted UI run asserts the overlay,
      result count and reveal; measured timings for name and content searches are
      recorded in `development/SESSION-12.md`.
- [x] `docs/search.md` documents simple and advanced use, activation, privacy and
      every bound/limit; `docs/keyboard-shortcuts.md`, `docs/getting-started.md`
      and the README no longer claim that no recursive search exists.

### MS-213 — Input-method (IME) preedit and commit (P2 M4; proposed follow-up)

- [ ] X11 text fields use a pure-Rust IME path (preferably an IBus D-Bus input
      context through the existing `zbus`, or XIM if a compatibility review selects
      it), with preedit/commit display, cursor-rectangle updates and enable/disable
      tied to text-field focus. No C/C++ IM library or FFI wrapper.
- [ ] Wayland text fields bind `zwp_text_input_manager_v3`/`zwp_text_input_v3`
      through `smithay-client-toolkit`/wayland-protocols and handle enable/disable,
      preedit, commit, surrounding-text deletion and cursor-rectangle events.
- [ ] Behaviour covers path entry, rename/new-name fields, searches, dialogs and
      text editors. Preedit is never committed to configuration or treated as
      file identity; shortcuts do not steal IME keys; a missing/failed IME path
      falls back to ordinary key input and reports without blocking the UI thread.
- [ ] Candidate-window rendering/positioning, IME configuration UI, full bidi
      editing and changes to the existing shaping/localization are out of scope for
      this item.
- [ ] A separate ADR is required before implementation because this adds a platform
      input interface and changes the text-field event architecture. The exact
      scope and current absence are recorded in
      [`development/SESSION-15.md`](development/SESSION-15.md); the `TEXT-*` matrix
      rows remain partial until the work is implemented and verified.
