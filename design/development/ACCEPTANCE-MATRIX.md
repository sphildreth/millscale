# Release-candidate acceptance matrix

Living record for the final report. Statuses: **VERIFIED** (executed and
observed), **IMPLEMENTED BUT UNVERIFIED** (code exists, no executable evidence),
**BLOCKED** (external condition), **NOT STARTED**. Do not read a status as a
claim beyond its evidence column.

Baseline commit for the rows below: `3e3fe9a` plus the render/security/docs
commits listed in `SESSION-09.md`. Packaging rows are refreshed after the final
build.

| ID | Requirement | Status | Evidence | Commit(s) |
|---|---|---|---|---|
| F-A10 | File-op fidelity: mode, owner where permitted, times, xattrs, ACLs, hardlinks, symlinks, sparse, source preservation | VERIFIED | `ops.rs` tests: metadata round-trip, hardlinks, sparse, symlink, cross-device failure, ENOSPC/read-only; `security/OPERATIONS-AUDIT-2026-11-29.md` | earlier sessions + `e655622` |
| MS-202a | Bidirectional XDND v5 (source/target, URI encoding, accept/reject/cancel/timeout) | VERIFIED | independent Rust XDND client; `evidence/xdnd-source-client.log`, `xdnd-target-script.jsonl`, screenshots; 3 s timeout and third-party requestor isolation tests | `225fed8`, `320355b` |
| MS-202b | XDG Open With chooser: search, recommended/default, once, set default, shell-free Exec | VERIFIED | `openwith.rs` tests; `ui/implementation/session-09/open-with-chooser.png`; palette/assert run `ui-overlays.jsonl` | earlier + `d68637a` |
| MS-203a | Native Wayland: xdg-shell, wl_shm, lifecycle, keyboard, output info, integer scale, clipboard | VERIFIED | `WAYLAND.md`; `wayland-app-auto.png`, `wayland-app-palette.png`, `wayland-app-scale-2.png`; clipboard out/in with wl-copy/wl-paste (`wayland-app-paste.png`) | `e193c11`, `cb85eab`, `0a1c2f3` |
| MS-203b | Wayland pointer click/drag and data-device DnD | VERIFIED source copy/move + target copy | Sway 1.12 headless + `zwlr_virtual_pointer_v1`; independent SCTK peer. Target accepted 1/4 URIs incl. Unicode/space/dir, copied files, sources unchanged; source delivered 4 percent-encoded URIs and peer logged Finished. Source now offers Copy|Move; a Move-requesting peer logged `DndAction(Move)`. At the time this row was written the source then removed the file inline — superseded by row DND-1 (ADR 0015); the 2026-11-29 evidence is retained as historical. Evidence `evidence/WAYLAND-DND-2026-11-29.md`, `evidence/wayland-dnd/`. Target-side Move is intentionally out of scope (F-S8); destination termination and stalled-reader interruption verified. A committed harness is test-tooling follow-up. | `e505ae3`, `1acfad4`, `0578f9a` |
| DND-1 | An outgoing drag negotiated as Move must not destroy the source irreversibly or block the UI thread | IMPLEMENTED, VERIFIED at plan + filesystem level; live compositor re-run outstanding | Was: `dnd_finished` → `Event::DragMove` → inline `remove_dir_all`/`remove_file` on the UI thread, no Trash, no undo, no confirmation, and the README claimed move was not implemented. Now builds an `ops::Plan` and goes through `request_confirm` → operation worker. Default `Plan::trash` (freedesktop record + `Undo::Restore`); `dnd_move_source = permanent` is opt-in. Tests: `ops::trashed_drag_move_source_is_recoverable_end_to_end`, `ops::permanent_drag_move_disposal_is_not_recoverable`, `app::drag_move_disposal_is_recoverable_unless_permanent_is_configured`, `app::drag_move_disposal_reports_the_real_item_count`, `app::drag_move_source_is_a_desktop_setting_showing_its_policy`, `config::drag_move_source_defaults_to_trash_and_round_trips`, `config::drag_move_source_cycles_between_the_two_policies` (7 tests, 157→164 in `millscale` bin). Docs: ADR 0015, README per-backend limitation, `docs/getting-started.md`, `docs/file-operations.md`, `docs/configuration.md`. **Not yet re-run through the Sway harness** — action negotiation is evidenced by MS-203b, the disposal half is verified below the event boundary. | this change |
| MS-203c | Wayland scaling 100–250% | VERIFIED via wp_viewporter; compositor fractional protocol unavailable | 1.25/1.5/1.75/2.0/2.5 with `--ui-scale`, full screenshots; integer 1x/2x. Test compositor does not advertise wp_fractional_scale_v1. | `8b2f5a9`, `2f7e16e` |
| MS-203d | Wayland session restoration | VERIFIED for tab/pane session (geometry X11-only) | native Wayland first run saved session; second run without directory args restored the pane and asserted 2 entries (`evidence/wayland-session-restore.jsonl`) | `e193c11` |
| MS-203e | HiDPI 100–250% across UI/thumbnails/hit testing | VERIFIED (X11); integer Wayland | scale screenshots 1.00/1.25/1.50/2.00/2.50, thumbnails at 2.00; Wayland 1x/2x | earlier + `cb85eab` |
| MS-203f | Accessibility: keyboard/focus/contrast; AT boundary stated | VERIFIED (visual only) | `keyboard-navigation.jsonl`, `accessibility-focus-ring.png`, theme contrast tests; `ACCESSIBILITY.md` explicitly excludes AT-SPI/IME | earlier |
| MS-209 | Bounded, user-initiated SMB/NFS discovery; no credentials; mounted FS retained | VERIFIED (fixture); live network intentionally not scanned | `discover.rs` parser/runner/UI tests; `network-discovery.png`; no live queries against maintainer infrastructure | earlier |
| MS-021/022 | Pure-Rust media: WMV1 keyframes; WMV3/VC-1 verification; container matrix | VERIFIED for keyframe scope | WMV1 49.01 dB; WMV3 50.91 dB; VC-1 50.08 dB vs FFmpeg; `evidence/WMV3-VC1-2026-11-29.md`; correctness suite | `3e3fe9a` |
| MS-302 | About Millscale: official identity, generated direct/transitive Rust attribution, Copy Info, theme/scale support, X11/Wayland | VERIFIED | `design/ABOUT.md`; generated 21 direct / 112 resolved crates (21/126 before proc-macro filtering); six theme screenshots + transitive + 1.25/1.5/2.0 scale + native-Wayland captures under `ui/implementation/about/`; generator/About/theme tests; scripted lifecycle, links, clipboard and wheel isolation | working tree on `4a7efdf2bb61` |
| MS-301a | Reproducible RPM (two builds byte-identical) | VERIFIED final code | two MATCH builds at source `6afed5d`; main `482d6331…`, debuginfo `e141c399…`, debugsource `d80ff474…`; `dist/repro/` | `6afed5d` |
| MS-301b | Clean-room rootless build, install, desktop validation, uninstall | VERIFIED final code | clean-room source `bb3ee13`, main `5285ec42…`; install log lists binary/desktop/icon, `--help` 48 lines, removal asserts not-installed; `dist/cleanroom/` | `bb3ee13` |
| MS-301c | Local release artifacts produced and hashed | VERIFIED | final unsigned RPMs in `dist/repro/` and `dist/cleanroom/`; DEB `a0fea293…`; binary `08792d5f…`; manifest `RELEASE-MANIFEST.md`; signing/publication is a maintainer decision | `6afed5d` |
| MS-301d | Reproducible DEB and disposable-root install/remove | VERIFIED locally | `scripts/build-deb.sh` produced byte-identical DEBs twice (`4079efd2…` (final)); `scripts/check-deb.sh` installed, ran and removed the package in an empty dpkg root; evidence `evidence/DISTRIBUTION-2026-11-29.md` | `4dacfa3` |
| MS-301e | Phase 1 release workflows | PREPARED; external channels blocked | GitHub artifact workflow (no upload), binstall metadata, AUR PKGBUILD, COPR instructions, ARM64 workflow. ARM64 local build blocked by x86_64-only inline syscalls; COPR/AUR need maintainer credentials. | `4dacfa3` |
| MS-204 | Viewer formats and clipboard | VERIFIED for approved scope | Markdown + offline Mermaid, JSON tree/formatted/raw, JSONL, source highlighting, line selection and exact whole-doc Ctrl+C; line-granular selection; core Markdown subset; JSON tree expanded (documented limitations) | viewer commits |
| MS-205 | Six semantic themes and live switching | VERIFIED; WCAG-AA semantic pairs | Graphite/Light/MC Classic/Breeze Dark/Commander Classic/Nordic; runtime palette mapping incl. antialiased text; Settings live switch persisted `theme = light`; screenshots `evidence/themes/` | theme commit |
| V-7 | Performance regression on >=8k fixtures | VERIFIED | 20k/100k/1M, scroll, thumbnails, startup, RSS, Wayland parity; `PERF-2026-11-29.md` + telemetry | perf commit |
| R12 | Adversarial security review + remediation + reviewer evidence | SELF-REVIEW COMPLETE (F-S1..F-S9); INDEPENDENT SIGN-OFF EXTERNAL | `security/SELF-REVIEW-2026-11-29.md`, `security/REVIEW-PACKAGE.md`; independent reviewer not available in-session | `e655622`, `004e5e7`, `3a03e84` |
| V-1 | UI event paths: overlays, watcher, Trash, scroll clipping | VERIFIED | `ui-overlays.jsonl`, `ui-watcher.jsonl`, `ui-trash.jsonl`; `scroll-clip-fix.png`; clip unit test | `004e5e7`, `d68637a` |
| V-2 | Fuzz corpus validation | VERIFIED (bounded) | 4 targets, 60 s each; no new artifacts; ASF target rebuilt and rerun after WMV1 (1,172 execs, 36 new units, no artifact); `VERIFICATION-2026-11-29.md` | `f38579a`, `581514e` |
| V-3 | Benchmarks | VERIFIED | microbench log + scroll telemetry in `evidence/` | `f38579a` |
| V-4 | Resource limits | VERIFIED (worker isolation) | worker address-space/timeout/panic containment tests; `worker_isolation` suite | earlier |
| V-5 | 30-minute endurance | VERIFIED | clean 900 s rerun: 18,011 frames, app p95 8.0 ms/p99 16.4 ms/max 25.1 ms, RSS 72/86 MiB, worker 104/125 MiB, 0 crashes/timeouts, cache 240 entries 0 corrupt, pending 0; plus a 33-min RSS/leak run with the earlier X-stall caveat; `evidence/endurance-clean-2026-11-29.*` | pending |
| V-6 | Archive-extraction fuzz target | VERIFIED | extraction moved to `millscale-archive`; new `archive` fuzz target: 153,351 execs, 2,628 new units, 431 MB, 0 artifacts; ops safety tests pass | pending |
| FO-06 | Undo/redo coverage | PARTIAL | undo for rename/move/Trash/new-folder/copy/extract; redo absent. Not claimed complete | earlier |
| Packaging/release publication | Publish, sign, tag, push | BLOCKED (maintainer authorization required) | no remote action taken | — |

## Remaining genuine blockers

1. **Independent security reviewer** — external human/agent required; self-review
   must not be presented as signoff.
2. **Wayland target-side Move** — intentionally out of scope until a
   stage-then-commit protocol can place files before source deletion; copy-target
   behavior is verified. Source copy/move, rejection, destination termination and
   stalled-reader interruption are verified.
3. **Release publication** — explicitly awaits maintainer authorization; local
   artifacts can still be built and validated.
4. **External distribution channels** — ARM64 local execution needs an aarch64
   syscall port (the sys crate uses x86_64 inline syscalls); COPR/AUR need
   credentials; crates.io publication is a maintainer decision.
5. **Forced-colours/high-contrast integration** — six themes pass automated
   semantic-pair WCAG-AA checks; desktop forced-colours behavior is untested.
