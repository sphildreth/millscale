# Implementation plan — where to start

> Session 03 status: the read-only alpha now has a centralized command registry,
> profile-driven keyboard resolution (Millscale, Classic Commander, Linux Desktop,
> Custom), a searchable categorized shortcut reference, an editable Keyboard
> Shortcuts settings screen, URI clipboard copy/cut, deterministic multi-pane
> destination selection and layout shortcuts. Write operations remain unapproved:
> paste, rename, copy/move to pane, new folder, trash, permanent delete and
> undo/redo are present but disabled with an explicit reason. External editor and
> terminal launch are also disabled. See
> [`development/SESSION-03.md`](development/SESSION-03.md) and
> [`keyboard.md`](keyboard.md); Session 02 remains the previous record.
>
> Reconciliation status: the maintainer's daily-driver requirements were mapped to
> the existing backlog on 2026-11-28. No behaviour was implemented. New items
> MS-109..MS-113 and MS-204..MS-210 have measurable acceptance checklists in
> [ROADMAP.md](ROADMAP.md); gaps, decisions and open questions are in
> [REQUIREMENTS-RECONCILIATION.md](REQUIREMENTS-RECONCILIATION.md).
>
> Session 02 status: the read-only alpha had a refined multi-pane shell,
> OS-isolated decoder workers, codec/duration cache identity, a 30-minute soak and
> extended format coverage. Write operations remain unapproved.

## M0 — import and verify (first session)

1. Import this source tree into the empty repository. Keep version 0.0.1 until the
   baseline is reproduced; commit the import separately from later changes.
2. Run `./scripts/check.sh` on Fedora 45/x86_64 and in GitHub CI. Record exact `rustc -Vv`,
   `cargo -V`, kernel, display session and locked dependency tree. Confirm all media
   correctness tests (11 at import, 22 after Session 02) and workspace targets. Fix
   only import/build blockers.
3. Launch `cargo run --locked --release -- --no-cache` with synthetic fixtures; verify
   independent panes, listing/thumbnail/preview navigation, telemetry, clean exit.
   Test a new private temporary cache separately. No destructive source operations.
4. Check fixture provenance, notices, licenses and local-only benchmark data; review
   `design/IMPORT.md`. Record a baseline commit/hash and tag `v0.0.1` only after validation.
5. Reproduce a small synthetic benchmark and a local media benchmark (do not upload
   paths, source data, thumbnails or unredacted logs). Treat historical results as
   reported, not measurements of this imported build.

Gate: build/test/launch reproducible; clean repository; baseline commit recorded;
no feature implementation. M0 was reproduced on the reference host in Session 01.
The CI workflow exists; no CI run is recorded in this repository, so the local gates
remain the evidence of record.

## M1 — trustworthy read-only foundation (v0.1.0)

Work one item at a time, each with a separate commit and tests. The ordering is
intentional; safety defects precede new media formats and additional panes. Do not
silently defer the ASF work again. See backlog IDs in [ROADMAP.md](ROADMAP.md).

### M1.1 — safety and correctness audit (MS-010..013)

- Independently audit cache path ownership, symlinks, arbitrary directory clearing,
  cache key collisions/multiple sizes and CRC coverage. Replace unsafe cache clearing
  and startup sweep, use unique atomic writes, enforce limits. Fault tests use only
  fresh disposable dirs. Keep production browsing source read-only.
- Audit raw syscall wrappers, FD lifecycle, bounds, errors and media parser/decode
  assumptions. Audit `unsafe`, overflow and the panic/containment policy. Add
  negative test fixtures.
- Measure actual scheduler memory, bound all queues and returned buffers; introduce
  containment for unsafe/hostile decoding if needed. Prove budgets with forced failures.
- Add and run bounded fuzz targets for MP4, ASF and decoder boundaries; record seeds,
  runtime and crashes. Gate on no known reproducible crashes or out-of-bounds access.

Gate: no known arbitrary cache deletion or source modification; malformed content
fails safely without crashing/hanging UI; all tests and explicit limits demonstrated.

### M1.2 — ASF random access and MP4 correctness (MS-020..022)

- Implement ASF Simple Index access and bounded unindexed seek, reassembly and
  keyframe validation. Demonstrate long real WMV2 sample extraction near requested
  position, with no linear traversal of the entire timeline. Add legally shareable
  synthetic and reference fixtures, preserve independent same-frame oracle comparison.
- Close MP4 validation gaps: sample offsets/size, arithmetic, trailing padding vs
  truncation, supported sample descriptions, multiple slices, color/rotation policy.
- Inventory actual large mixed-video directories locally; report aggregate counts only.
  Distinguish unsupported containers/codecs and file failures. Do not optimize for the
  97-file H.264-heavy sample alone.

Gate: MP4 regression suite passes; indexed/unindexed ASF benchmarks and tests;
coverage report includes every discovered candidate. If ASF cannot be completed,
record exact blocker and evidence; no success claim or silent scope change.

### M1.3 — pane architecture and responsive browsing (MS-030..032)

- Extract stable pane IDs and active/target state from fixed arrays, including
  telemetry, worker messages and cancellation generations. Keep the visible dual-pane
  layout while refactoring; do not implement an elaborate tiling manager yet.
- Correct selection persistence, raw filenames, hidden files, unknown metadata and
  global size/date sorting. Preserve virtualization; benchmark regressions.
- Define backend-independent event and rendering interfaces without adding a
  heavyweight UI framework. Audit steady-state blocking calls and network-mount
  isolation; move telemetry/cache I/O off the UI path.

Gate: headless pane/state tests cover pane removal, reorder, stale messages and target
ambiguity; GUI retains the baseline experience. No file-operation UI yet.

### M1.4 — integrated gate (MS-040)

- Test cold/warm local media, actual mixed directories, 8k photos, large directory
  fixtures, 30-minute endurance, cache recovery and two visible panes.
- Compare with baseline and, in an isolated session, Nemo using equivalent work.
- Document passed/missed targets and limits. Release v0.1.0 only when mandatory
  M1 safety and correctness gates are met; performance misses require explicit
  maintainer disposition, never hidden regression. Update README support matrix.

## After the foundation

M2: expand native codecs and one-to-four-pane UI, design-approved styling, navigation
and workspace polish. M3: implement safe file operations, desktop integration,
Wayland, change monitoring. M4: package a daily-driver beta after reliability and
performance acceptance. Details and backlog in [ROADMAP.md](ROADMAP.md).

## Session 03 — keyboard, commands and usability (KB-01..KB-12)

| Package | Status | Evidence |
|---|---|---|
| KB-01 audit/baseline | complete | Registry/keyboard inventory in `keyboard.md`; baseline tests and launch recorded in `development/SESSION-03.md` |
| KB-02 command architecture | complete | `commands.rs` registry; `App::run_command`/`command_reason` dispatcher |
| KB-03 resolution/context | complete | `keymap.rs`; text/modal isolation, repeat suppression, conflict detection |
| KB-04 default bindings | complete for read-only commands; write commands reserved and disabled | `Command.shortcuts`, help/settings resolve live map |
| KB-05 clipboard/file operations | partial: URI copy/cut complete; paste and write operations blocked by M3 | `x11.rs` URI tests; disabled reasons in `command_reason` |
| KB-06 multi-pane interaction | complete for navigation/destination/swap/sync/layout state; file operations blocked | pane model tests, screenshots 12–13 |
| KB-07 profiles/persistence/migration | complete | config version 2 tests; export/import tests |
| KB-08 help redesign | complete | categorized/searchable/keycap reference; screenshots 01–03 |
| KB-09 shortcuts settings | complete | profile chips, search/filter/category, capture, conflict, reset, import/export; screenshots 04–08 |
| KB-10 application integration | complete | menu/context/palette/tooltips/F-key strip derive from `Keymap` |
| KB-11 testing/accessibility | partial | resolver/config/clipboard/model tests; real desktop clipboard interoperability not automated |
| KB-12 documentation/verification | complete except M3-dependent claims | `docs/keyboard-shortcuts.md`, `design/keyboard.md`, ADR 0007, screenshots |

Undo/redo is intentionally not simulated. No filesystem-changing operation can
succeed in this build, so no eligible journal entry exists; the commands report
that state instead of offering a fake reversal.

## Session 04 planning — daily-driver requirements (no implementation)

The 2026-11-28 reconciliation adds no code and does not change milestone gates.
It defines the order below so the new requirements do not displace M1 work or
enable M3 writes. Full acceptance criteria are in [ROADMAP.md](ROADMAP.md); the
gap matrix and rationale are in
[REQUIREMENTS-RECONCILIATION.md](REQUIREMENTS-RECONCILIATION.md).

### Prerequisites (before new usability UI)

1. Close the MS-031 remainder: multi-selection must survive refresh. Both path
   clipboard and destructive operations otherwise act on a silently incomplete
   selection.
2. Introduce session format version 3 with unknown-line tolerance. Without it,
   folding sort/thumbnail state into the session discards existing sessions and
   leaves downgrade behaviour undefined.
3. Keep MS-108 (aggregate memory ceiling) on the M1 critical path; XXL thumbnails
   and up to four panes must not be the first workload to exceed the budget.

### M2 read-only usability order

| Step | Item | Gate before moving on |
|---|---|---|
| 1 | MS-109 bookmarks | Config v3 migration tests; target directory untouched; unavailable targets explained |
| 2 | MS-110 sort controls | Dead chip removed; headless sort matrix; session persistence |
| 3 | MS-111 thumbnail sizing | Requested-pixel proof; per-pane isolation; PERFORMANCE re-run at XXL |
| 4 | MS-112 clipboard paths | Exact output fixtures; selection-integrity dependency closed |
| 5 | MS-113 window placement | Geometry clamp tests; monitor-removal evidence; Wayland limitations recorded |

### M3 (design only until approval)

1. MS-201 must land first (safe primitives, journal/conflict model, freedesktop
   trash engine). MS-207 then adds the delete-key policy, confirmations and the
   explicit-approval path for filesystems without a usable trash.
2. MS-206 adds the Trash view only after MS-201's engine and MS-207's restore/
   policy semantics are accepted. Async enumeration uses the existing worker/
   backpressure model.
3. MS-205 terminal launch follows MS-202's process-launch and desktop-integration
   decision; argv-only, no shell.
4. MS-204 archives come last in M3 because they need MS-201's plan/commit model and
   a new dependency audit. Dependency approval precedes implementation.

### M4

- MS-208 may be pulled into M3 if slow-mount isolation evidence is accepted; it
  is OS-mount based and needs no protocol stack.
- MS-209 discovery and MS-210 custom actions remain later. Neither may become a
  dependency of core browsing or of any file operation.

### Evidence rule for these items

Every item must produce the commands run, fixture provenance, headless tests,
manual reference-host evidence, cold/warm cache state, peak RSS/queue/cache figures
where relevant, changed files and unresolved limitations. A partial format (for
example tar.zst extraction without creation, or import without Nemo installed) is
reported as partial; it is not omitted from the denominator.

## Session 04 — everyday usability implementation

Status: implemented and verified on the reference host. Evidence, commands and
measured values are in [`development/SESSION-04.md`](development/SESSION-04.md);
screenshots are in `design/ui/implementation/session-04/`. Write operations remain
unapproved.

| Package | Status | Evidence |
|---|---|---|
| US-01 config/session v3 migration | complete | Labelled bookmark and window/session migration tests; malformed/older/newer records; preserving existing settings |
| US-02 asynchronous sidebar availability | complete | No layout/render/hover filesystem calls; probe worker with cached result and bounded pending queue |
| US-03 bookmarks management | complete | Ctrl+D, selected folders, internal drag/drop reorder/add, labels, rename/remove/move, open in new tab, GTK/Nemo import; target directory untouched |
| US-04 sort field/direction/folders-first | complete | Working menu and adjacent direction button; column-header parity; per-tab session persistence; 4×2×2 matrix and 100k-entry tests |
| US-05 continuous thumbnail sizing | complete | Five editable presets, exact per-tab logical box, slider/Ctrl+wheel/keyboard, scale-aware physical requests, cache-key reuse; 4K measurements |
| US-06 X11 window placement | complete (Wayland pending) | Versioned `window` record; restore/primary/manager; observed state; off-screen/monitor-removal tests; maximize evidence |
| US-07 path clipboard commands | complete | Full path/filename/parent/current directory; multi-selection preservation; `xclip` interop; documented newline/non-UTF-8 representation |
| US-08 Open in Terminal | complete | Detection/override, argv-safe working directory, worker launch, error reporting, fake-terminal test |
| US-09 UI/interaction fixes | complete | Dead sort chip removed, direction/check states, prompt dialog, tooltips, settings categories, per-pane isolation |

Deliberately not implemented in this session: external drag-and-drop sources,
archive/trash/network operations, paste and all source-modifying commands, native
Wayland positioning and full UI HiDPI scaling. These remain M3/Phase-2 items with
explicit owners; no fake controls were added.

## Session 05 — M0/M1/M2 closure

Status: engineering evidence recorded in
[`development/SESSION-05.md`](development/SESSION-05.md). `v0.0.1` points at the
CI-green pre-Session-04 tree; `v0.0.1-import` preserves the imported baseline.
`cargo deny check` now passes with a documented `ttf-parser` advisory exception.

| Package | Status | Evidence |
|---|---|---|
| CE-01 aggregate worker ceiling | complete | `worker_mem_mb` divided into per-worker `RLIMIT_AS`; unit, kernel-limit and OOM tests |
| CE-02 named workspaces | complete | Separate bounded store; save/restore/rename/delete prompts; round-trip and bounds tests |
| CE-03 1M/8k/legacy corpus | complete on synthetic evidence | 1M sort/paint, 8k gallery, 96 MP4 decode, 18-file codec matrix; AVI/MKV inventory added |
| CE-04 slow-mount isolation | complete | FUSE/SFTP 300 ms delay; UI paints while listing is pending |
| CE-05 fuzz/soak/Nemo | complete/pending append | 4×120 s fuzz, Nemo observation, final 30-minute soak |
| CE-06 M0 CI/tag/audit | complete with historical failure note | CI success on pre-Session-04 tree and current tree; baseline link failure documented |

Residual limits are explicit: WMV1 keyframes are supported through a dedicated header/MS-MPEG4-v3 block path (P pictures, multi-slice and Advanced Intra Coding streams are refused); WMV3/VC-1 keyframe extraction is verified against FFmpeg on real public samples (Session 09 evidence); other limits remain for lack of
legal samples, and the old <200 MiB integrated memory/4K frame targets remain
measured misses. These are not silently included as passes.

## Session 07 — M3 file-manager alpha

M3 write operations were approved. Status and evidence are in
[`development/SESSION-07.md`](development/SESSION-07.md).

| Package | Status | Evidence |
|---|---|---|
| FO-01 operation plan/worker | complete | dedicated background worker, progress, cancellation, conflict responder, no UI-thread filesystem work |
| FO-02 copy/move/rename/new folder/paste/delete | complete, F-A10 fidelity verified | temp+rename commit, source preservation, merge/skip/keep-both/replace; ownership/mode/nanosecond-time/xattr/ACL/hardlink/sparse/symlink preservation with an explicit security policy (`design/security/METADATA-FIDELITY.md`); cross-filesystem move keeps the source on failure |
| FO-03 Trash | complete for home/local mounts | freedesktop info, home and `.Trash-uid`, list/restore/delete/empty, network roots not probed |
| FO-04 archives | complete for ZIP/TAR/tar.gz/tar.zst create/extract/browse and tar.bz2/plain `.bz2` extraction (ADR 0020) | pure-Rust deps, traversal/link/size guards, atomic staging; read-only browser with bounded text/image preview and selective extraction; bzip2 creation not offered |
| FO-05 clipboard/desktop | complete | foreign URI-list paste; text-field paste of an external UTF-8 selection through a non-blocking CLIPBOARD request (X11 verified with an independent owner; Wayland implemented, not yet run on a live compositor); internal drag/drop; XDG `Open with…` chooser (search, recommended/default, open-once, explicit default change, shell-free Exec expansion); Millscale-local custom Open With items (installed-application pins, shell-free command templates, application picker, manager, bounded catalogue); bidirectional XDND v5 source and target (Enter/Position/Status/Drop/Finished, `text/uri-list`, percent-encoded URIs, TARGETS negotiation, third-party requestor isolation, 3 s drop timeout), verified with an independent Rust client |
| FO-06 undo/redo | complete | bounded operation-scoped journal (ADR 0017); undo rename/move/Trash/new-folder/copy/extract, redo rename/move/Trash/new-folder; copy/archive redo deliberately not offered; partial failures reported; tests |
| FO-09 batch rename | complete | pattern tokens `{name}`/`{ext}`/`{n}`, live collision preview, same-directory-only, UTF-8-only refusal, staged temp names for swaps, one journal group; no overwrite |
| FO-07 packaging | complete locally | spec + desktop + icon; two byte-identical host builds with SOURCE_DATE_EPOCH; rootless clean-room Fedora root build, rpm install, desktop validation, `--help`, rpm removal; artifacts in `dist/`, evidence in `design/PACKAGING.md`; signing/publication remain maintainer decisions |
| FO-08 network mounts | complete | mounted-network sidebar and manual locations; user-initiated bounded/cancellable SMB (mDNS + anonymous share listing) and NFS (known-host exports) discovery with per-child deadlines, output caps, no credential storage and no address-range scanning |

Remaining M3/M4 gaps are explicit: native Wayland, packaging acceptance and the
full security/verification debt. HiDPI logical scaling is implemented app-wide
(100–250%, physical fonts/icons/thumbnails, scaled hit testing, responsive
detail columns) and captured at five factors under
`ui/implementation/session-09/`; external XDND, Open With, watches, restore-to
and bounded discovery are complete.

## How to work

Each coding task begins with an issue and explicit acceptance criteria. Architect
specifies behavior and tests; Developer implements only the approved scope; Reviewer
independently checks the diff, tests, benchmark validity and invariants. Agent reports
must contain changed files, commands actually run, outcomes, remaining issues and
measured vs estimated values. Do not rewrite or discard measured code casually.
