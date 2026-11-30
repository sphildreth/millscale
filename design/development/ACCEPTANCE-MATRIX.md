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
| MS-203b | Wayland pointer click/drag and data-device DnD | IMPLEMENTED BUT UNVERIFIED — BLOCKED by input harness | Enter/Motion/tooltips observed; DnD source/target code and URI read path implemented; nested Weston's X11 backend does not forward synthetic XTest button/drag events (pointer moves, buttons do not reach clients), so no end-to-end gesture evidence. Needs a compositor with virtual-pointer input (`zwlr_virtual_pointer_v1`) or a positioned two-client harness. `WAYLAND.md`, `evidence/wayland-app.txt` | `e505ae3` |
| MS-203c | Wayland fractional scaling 125/150/250% | BLOCKED by reference compositor | Weston 15 advertises `wp_viewporter` but **not** `wp_fractional_scale_v1` (global dump in `evidence/wayland-app.txt`); automatic fractional scale cannot be tested here. Integer 1x/2x verified; 125/150/250% verified on X11. A viewporter implementation also needs separate physical/logical surface sizes and remains unshipped rather than unverified. | — |
| MS-203d | Wayland session restoration | VERIFIED for tab/pane session (geometry X11-only) | native Wayland first run saved session; second run without directory args restored the pane and asserted 2 entries (`evidence/wayland-session-restore.jsonl`) | `e193c11` |
| MS-203e | HiDPI 100–250% across UI/thumbnails/hit testing | VERIFIED (X11); integer Wayland | scale screenshots 1.00/1.25/1.50/2.00/2.50, thumbnails at 2.00; Wayland 1x/2x | earlier + `cb85eab` |
| MS-203f | Accessibility: keyboard/focus/contrast; AT boundary stated | VERIFIED (visual only) | `keyboard-navigation.jsonl`, `accessibility-focus-ring.png`, theme contrast tests; `ACCESSIBILITY.md` explicitly excludes AT-SPI/IME | earlier |
| MS-209 | Bounded, user-initiated SMB/NFS discovery; no credentials; mounted FS retained | VERIFIED (fixture); live network intentionally not scanned | `discover.rs` parser/runner/UI tests; `network-discovery.png`; no live queries against maintainer infrastructure | earlier |
| MS-021/022 | Pure-Rust media: WMV1 keyframes; WMV3/VC-1 verification; container matrix | VERIFIED for keyframe scope | WMV1 49.01 dB; WMV3 50.91 dB; VC-1 50.08 dB vs FFmpeg; `evidence/WMV3-VC1-2026-11-29.md`; correctness suite | `3e3fe9a` |
| MS-301a | Reproducible RPM (two builds byte-identical) | VERIFIED at code-freeze `e27c9f9` | three MATCH (`8dd5100…`, `f1f7c6a…`, `b53f27c…`); `dist/repro/` | `e27c9f9` |
| MS-301b | Clean-room rootless build, install, desktop validation, uninstall | VERIFIED at code-freeze `e27c9f9` | clean-room hashes `b24cd6a…`, `b3a9654…`, `59dce2f…`; install/`--help`/`rpm -e` logs in `dist/cleanroom/` | `e27c9f9` |
| MS-301c | Local release artifacts produced and hashed | VERIFIED | code-freeze unsigned RPMs in `dist/repro/` and `dist/cleanroom/` with SHA256SUMS; signing/publication is a maintainer decision | `e27c9f9` |
| R12 | Adversarial security review + remediation + reviewer evidence | SELF-REVIEW COMPLETE; INDEPENDENT REVIEW BLOCKED (external) | `security/SELF-REVIEW-2026-11-29.md` (F-S1..F-S4 fixed); `security/REVIEW-PACKAGE.md`; independent reviewer not available in-session | `e655622`, `004e5e7`, `3a03e84` |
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
2. **Wayland synthetic drag** — nested Weston's X11 backend does not forward
   XTest button/drag gestures; a virtual-pointer-capable compositor harness is
   needed for end-to-end DnD evidence.
3. **Release publication** — explicitly awaits maintainer authorization; local
   artifacts can still be built and validated.
