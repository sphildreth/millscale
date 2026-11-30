# Session 09 — F-A10 fidelity, Open With, bidirectional XDND and network discovery

Date: 2026-11-29. Reference host: Fedora 45, X11, rustc/cargo 1.100.1. This
session began from clean tree `a369848` (Session 08) and is part of the active
release-candidate goal. Work is committed incrementally; the checklist at the end
is the durable continuation record.

## Acceptance matrix

See `ACCEPTANCE-MATRIX.md` for the requirement-by-requirement status, evidence and blockers. It is updated as packaging and endurance evidence lands.

## Commits

| Commit | Scope |
|---|---|
| `4b7b1fd` | **F-A10 file-operation fidelity.** `millscale-sys` gains `fchownat`, `fchmodat`, `utimensat`, `linkat`, xattr and positional-I/O wrappers. New `millscale-io::fidelity` copies ownership where permitted, mode, nanosecond times, `user.*` xattrs, POSIX ACLs, hard-link identity, symlinks and sparse extents; explicit policy refuses `security.*`, `trusted.*` and unknown `system.*`, and strips setuid/setgid from unprivileged regular-file copies. The copy engine uses the reflink/sparse ladder and gained a buffered 4 KiB-block fallback that preserves holes where cross-filesystem `copy_file_range` returns `EXDEV`. Temporary files are removed on every failure path; cross-filesystem moves delete the source only after commit. |
| `433f5af` | **MS-202 Open With.** XDG desktop-entry discovery with precedence, shared-mime-info globs MIME detection, default-association lookup, candidate ordering (default → recommended → alphabetical), searchable overlay, open-once and explicit `Ctrl+D` default change written atomically to the user's `mimeapps.list`. `Exec` tokenisation/field-code expansion is shell-free; launching/loading/default changes run on workers. |
| `99555d2` | **MS-202 external drag-and-drop.** XDND v5 source and target in the X11 backend: window-tree target discovery with `XdndAware`/`XdndProxy`, pointer grab, Enter/Position/Status/Drop/Finished, `XdndSelection`, percent-encoded `text/uri-list`, TARGETS negotiation, refusal of unrelated requestors, 3 s drop timeout; target-side pane hit testing, copy-only negotiation, confirmation then normal copy/conflict path. Adds `examples/xdnd-test-client.rs` and the deterministic `--script`/`--script-log` UI harness. |
| `f6d1d86` | **MS-209 network discovery.** One user-initiated bounded pass: mounted endpoints, local-link SMB announcements (`avahi-browse`), anonymous `smbclient -L` for announced/configured hosts only, `showmount -e` only for known NFS servers. 2 s per child, 9 s total, 64 KiB output cap, 4 hosts, 128 results, cancellable and killed on Escape; no credentials, no persistence, no address-range scanning. |

| `8ee6caa` | **MS-203 HiDPI scaling.** One logical coordinate space across
  Pen rendering, fonts/icons, geometry, dialogs, input conversion, hit testing,
  window surfaces and thumbnails; 100–250% clamp, Xft.dpi auto and `--ui-scale`;
  narrow-pane clamp panics and detail-column overlap fixed with responsive
  fitting and clipped right-aligned text. |

| `3ae5662` | **MS-203 accessibility review.** WCAG contrast tests (essential
  text >=4.5:1, faint/disabled >=3:1, focus ring >=3:1); `TEXT_FAINT` raised for
  legibility; scripted keyboard-navigation event path; focus-ring screenshot;
  explicit statement that there is no AT-SPI/screen-reader tree, no IME input
  and no system high-contrast integration. |
| `c83a220`, `158c417` | **MS-301 packaging.** Reproducible two-run build script,
  rootless clean-room Fedora root script, desktop-entry category fix, install/
  uninstall verification, evidence and user/engineering docs. |
| `cb85eab` | Wayland scaled-presentation fix: physical source stride; integer 2x verified. |
| `e505ae3` | Wayland drag-and-drop: compositor-managed DragSource on row-drag threshold and URI-list drop target with confirmation path; implemented, end-to-end verification pending a positioned two-client harness. |
| `0a1c2f3` | Wayland clipboard: wl_data_device source (URI list/text) and asynchronous paste into the confirmation path; verified with wl-copy/wl-paste. |
| (verification) | Bounded fuzz campaign (asf/mp4/content/cache, no new artifacts) and micro/scroll benchmarks recorded in `development/evidence/VERIFICATION-2026-11-29.md`. |
| (verification) | UI event-path evidence for archive inspector, action picker, Open With, Add Network, confirm, watcher and isolated Trash listing. |
| (security) | Trash restore confinement and archive byte-bound hardening; see `design/security/SELF-REVIEW-2026-11-29.md`. |
| `dbc7df3` | Final packaging evidence: source `158c417`, three byte-identical
  RPMs; clean-room install/remove log. |

## Verification observed this session

### Scrolling content painted above the pane (user-reported 2026-11-29)

A user screenshot showed partially visible thumbnail cells from a scrolled pane
painted over the tab strip and breadcrumb bar. Root cause: grid cells started
above the list rectangle and only fully-outside cells were skipped, and the
renderer had no clip rectangle. `Canvas` now carries a physical clip intersected
by every fill/blend/blit/glyph primitive; `draw_pane` clips the list body to its
list rectangle and releases it before the scrollbar/footer. Regression test
`gfx::tests::clip_restricts_every_primitive`; verification screenshot
`ui/implementation/session-09/scroll-clip-fix.png`.

```text
bash scripts/check.sh
  == format ==  clean
  == clippy (warnings denied) ==  clean
  == locked tests ==  all suites pass
      root bin: 117 tests; io fidelity: 13; media: 18; isolation: 11
  == locked release build ==  ok
  check.sh: all gates passed
cargo deny check   advisories ok, bans ok, licenses ok, sources ok
```

Packaging (see `development/evidence/PACKAGING-2026-11-29.md`):

```text
scripts/repro-rpm.sh (source 158c417)
  MATCH millscale-0.0.1-1.fc45.x86_64.rpm        bce1bd72...
  MATCH millscale-debuginfo-...rpm                e21173cd...
  MATCH millscale-debugsource-...rpm              dbea3d93...
scripts/cleanroom-rpm.sh (source 3ae5662; later commits only scripts/evidence)
  build in disposable Fedora 45 user-namespace root
  rpm -i -> desktop-file-validate clean -> millscale --help (48 lines, 0 stderr)
  -> rpm -e -> binary/desktop/icon all gone
```

```text
Independent XDND client (examples/xdnd-test-client.rs)
  source run: target received 2 URIs incl. %20 and UTF-8 percent encoding
  target run: STATUS accepted=true; SERVED; FINISHED success=true;
              script assert-overlay confirm ok;
              Enter -> both files copied, source mtimes preserved
Scaling runs: 100/125/150/200/250% screenshots; 250% physical click selected
              photo-2.png; 200% thumbnail gallery fits without clipping
Open With: real fake-application spawn recorded one literal argv element
Network discovery: parser/runner/policy tests; synthetic-fixture screenshot
```

Reproduction commands for the XDND evidence are in
[`development/evidence/README.md`](evidence/README.md). Screenshots are in
[`ui/implementation/session-09/`](../ui/implementation/session-09/README.md).

## Outstanding checklist (release-candidate goal)

Statuses: VERIFIED means executed evidence exists this session. IMPLEMENTED means
code and unit tests exist but the acceptance path has not been exercised on the
reference host in this session. NOT STARTED is explicit.

1. [x] F-A10 copy/move fidelity — VERIFIED (`4b7b1fd`; 13 + 4 tests, real
   cross-device move).
2. [x] Open With chooser — VERIFIED (`433f5af`; 12 tests, real spawn, screenshot).
3. [x] External XDND both directions — VERIFIED (`99555d2`; independent client,
   source and target runs, screenshot, evidence logs).
4. [x] Bounded network discovery — IMPLEMENTED; parser/runner/policy/UI verified
   with fixtures and screenshots (`f6d1d86`). Live discovery was **not** run
   against the maintainer's network for safety; each query path is covered by
   unit tests and the bounded runner is exercised with cancellation.
5. [~] Native Wayland backend (MS-203) — IN PROGRESS (phase 2: real app runs
   natively). `platform::Window` has X11 and Wayland backends; `--backend` and
   auto-preference for `WAYLAND_DISPLAY`; the real dual-pane UI renders under
   Weston through wl_shm, Ctrl+K works through wl_keyboard/xkbcommon, and X11
   still works via `--backend x11`. Fixed the scale-2 tiling defect (physical
   source stride) and verified a correct 2x UI; pointer Enter/Motion verified,
   click/drag still unverified under synthetic injection. Wayland clipboard is
   implemented and verified both directions with wl-copy/wl-paste (URI list out,
   external URI list in -> confirmation). Fractional scaling is implemented via
   wp_viewporter (1.25/1.5 at output scale 1, 2.0 at scale 2 verified with
   screenshots); automatic fractional output needs a compositor advertising
   wp_fractional_scale_v1, which Weston 15 lacks. Data-device drag-and-drop
   (source and target) is implemented but unverified pending a compositor with
   synthetic pointer-drag injection. Evidence: `design/WAYLAND.md`,
   `design/development/evidence/wayland-app.txt`, screenshots.
   Phase 1 detail:
   Added Smithay client toolkit + wayland-client; `examples/wayland-smoke.rs`
   creates a native xdg-shell window under nested Weston, renders through
   wl_shm, receives configure/output/seat events and exits cleanly
   (`design/development/evidence/wayland-smoke.txt`, screenshot
   `design/ui/implementation/session-09/wayland-smoke.png`). Next: refactor
   `App.x` into a platform enum, wire this backend into the real renderer and
   input loop, then data-device clipboard/DnD and session restoration.
6. [x] HiDPI/app-wide logical scaling 100–250% — VERIFIED. One logical
   coordinate space now covers the renderer (Pen), fonts, icons, geometry,
   controls, dialogs, hit testing, window input conversion, thumbnail requests
   and thumbnail drawing. Screenshots at 100/125/150/200/250%, a physical-click
   hit-test at 250% (`assert-selected photo-2.png`), and a width-sweep unit test
   for column fitting are recorded. Narrow-pane clamp panics were found and
   fixed. See the new scaling note in `docs/getting-started.md`.
7. [x] Accessibility review — VERIFIED for visual accessibility. Keyboard
   event-path script (palette, filter typing, Settings categories, pane focus)
   passes; contrast is enforced by `theme::tests` (text >=4.5:1, faint/disabled
   >=3:1, focus ring >=3:1) and `TEXT_FAINT` was raised for legibility; focus-ring
   screenshot recorded. No AT-SPI/screen-reader tree and no IME/complex-text
   input: these are documented as explicit limitations in
   `design/ACCESSIBILITY.md` and `docs/accessibility.md`.
8. [x] WMV1 decode + WMV3/VC-1 verification (MS-021/MS-022) — VERIFIED for the
   keyframe scope. WMV1 has a dedicated picture-header path over the
   MS-MPEG4-v3 block layer (49.01 dB vs FFmpeg on the committed synthetic
   fixture; P/multi-slice/AIC paths are explicit errors). WMV3 50.91 dB and
   VC-1 Advanced 50.08 dB against public samples. Evidence:
   `development/evidence/WMV3-VC1-2026-11-29.md`; commit `3e3fe9a` plus the
   truncation hardening `c4dc56c`.
9. [x] Packaging MS-301 — VERIFIED at code-freeze `e27c9f9` (reproducible pair
   matched; clean-room build/install/desktop/--help/uninstall passed; final
   hashes in the packaging evidence). Reproducible run at `3e3fe9a` produced three byte-identical RPMs
   (`dist/repro`). Clean-room run at `77f23eb` built, installed, validated the
   desktop entry, ran `--help` (48 lines, 0 stderr), removed the package and
   asserted every path gone (`dist/cleanroom`). DNF cache/persist and Wayland
   BuildRequires gaps were fixed. A single final rebuild at the frozen code
   commit is required; signing/publication remain maintainer decisions.
10. [~] Verification debt — UI event paths (archive inspector, action picker,
    Open With, Add Network, confirm, watcher, Trash) and the scroll-clip fix are
    VERIFIED; micro/scroll benchmarks and a bounded fuzz campaign (including a
    post-WMV1 ASF rerun) are recorded; a 33-minute soak showed stable RSS and
    zero worker failures but frame percentiles were contaminated by an X-server
    stall. A clean 900 s rerun completed: 18,011 frames, app p95 8.0 ms / p99
    16.4 ms / max 25.1 ms, stable RSS, zero worker failures, pending 0. The
    archive-extraction fuzz target is now implemented over the new
    `millscale-archive` library (153,351 execs, 2,628 new units, no artifact);
    the earlier 33-minute run remains RSS/leak evidence.
11. [~] Security review (MS-301/R12) — SELF-REVIEW COMPLETE, independent review
    BLOCKED (external). Adversarial self-review
    recorded in `security/SELF-REVIEW-2026-11-29.md`: fixed untrusted
    `.trashinfo` restore escape from mounted volumes (mount-confined, absolute,
    traversal-free, no Trash-internal targets) and ZIP extraction trusting the
    declared size (actual bytes now bounded; TAR header/actual size mismatch
    rejected), with regression tests. Cache, worker isolation, network and
    syscall layers reviewed; F-S4 added the Trash-listing isolation gate. The
    external-review package is `security/REVIEW-PACKAGE.md`. Independent review
    and a Wayland data-device review remain; this is not a signoff.
12. [~] Backlog audit — `development/ACCEPTANCE-MATRIX.md` now carries the
    requirement-by-requirement status, evidence and real blockers. Remaining
    gaps: Wayland fractional scaling, DnD gesture evidence, final packaging
    pair, clean endurance latency, independent security review.

## Safety notes

- No destructive test touched real files, home Trash, mounts or network shares.
- The incident Trash directories were not inspected or modified again.
- No package, tag, remote commit or release was published.
