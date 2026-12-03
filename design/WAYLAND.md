# Native Wayland backend (MS-203)

Status: phase 2 verified 2026-11-29 — the real application now runs natively
under Wayland (window, rendering, keyboard input, auto backend selection, X11
retained). Clipboard, drag-and-drop, pointer injection verification and Wayland
HiDPI remain; this file records exactly what is proven.

## Choice of plumbing

- `smithay-client-toolkit` 0.21 (MIT) and `wayland-client` 0.31 (MIT) provide
  xdg-shell, wl_shm buffers, seats (keyboard with xkbcommon layouts), outputs and
  later the data-device protocol for clipboard and drag-and-drop. This is a
  protocol toolkit, not a GUI framework; the existing renderer and `App` state
  remain authoritative.
- `libwayland-client` and `libxkbcommon` are native system libraries for the
  Wayland stack (not codec or content-processing dependencies). Until phase 2
  wires the backend into the binary, the Rust crates are **dev-dependencies**
  used by the smoke harness; the RPM BuildRequires and runtime Requires are
  added with the integration so production packaging is unchanged today.
- Fractional scaling will use `wp_fractional_scale_v1` + `wp_viewporter` where
  advertised, falling back to integer `wl_output.scale`; the existing logical
  coordinate space in the renderer and hit testing is reused unchanged.

## Phase 1 evidence (this commit)

`examples/wayland-smoke.rs` runs under a nested Weston 15 compositor
(`x11-backend.so`) and proves:

- `Connection::connect_to_env`, registry enumeration and global binding;
- xdg-shell surface/toplevel creation, initial commit and configure handling;
- wl_shm `SlotPool` buffer creation, ARGB8888 rendering, double-buffering on
  buffer-busy, damage and commit;
- output enumeration and scale reporting;
- seat capability acquisition, keyboard (xkbcommon) and pointer plumbing;
- clean shutdown on Escape/timeout.

Observed:

```text
wayland-smoke: connected, waiting for configure
wayland-smoke: configured 640x480
wayland-smoke: ok size=640x480 scale=1 outputs=1 keys=0 motion=0
```

Screenshot: `design/ui/implementation/session-09/wayland-smoke.png` (animated
gradient rendered inside Weston).

## Phase 2 evidence (this commit)

The complete application, not the smoke client, runs under nested Weston with no
XWayland:

- `platform::Window` now has X11 and Wayland backends; `App` selects with
  `--backend auto|x11|wayland`, and **auto prefers Wayland whenever
  `WAYLAND_DISPLAY` is set** (an XWayland `DISPLAY` no longer forces X11).
- xdg-shell configure drives the logical window size; the backend presents the
  existing renderer's damage rectangles into a physical wl_shm framebuffer with
  ARGB conversion and commits them.
- Keyboard keysyms and modifier state from xkbcommon are routed into the existing
  `App::key` handler; Ctrl+K opened the real command palette under Weston
  (`wayland-app-palette.png`).
- wl_pointer press/release/motion/axis are translated to the clicked, end-drag,
  motion and wheel handlers. Enter and Motion are verified (hover state and
  tooltips update). Synthetic XTest press/release through nested Weston did not
  move the compositor pointer reliably, so click/drag remain implemented but
  unverified in this environment.
- `wl_output` monitor information, integer buffer scale events, maximized/
  fullscreen state and logical-size session records are wired.
- Integer scale 2 is verified after fixing a defect: presentation used the
  logical damage width as the source stride of an already-physical canvas,
  which duplicated rows/columns. The source stride is now the scaled width;
  `weston --scale=2` renders one correct 2x UI.
- Fractional scaling uses wp_viewporter (Weston advertises it; it does not
  advertise wp_fractional_scale_v1). The backend keeps physical buffer size and
  surface-logical size separate, sets buffer_scale=1 and a viewport destination
  of physical/output_scale. Verified at `--ui-scale` 1.25 and 1.5 on a 1x output
  and 2.0 on a 2x output, with full screenshots; X11 covers all five factors.
- X11 regression checked with `--backend x11` on `:0`.

Screenshots: `design/ui/implementation/session-09/wayland-app-auto.png`,
`wayland-app-palette.png`. Log: `design/development/evidence/wayland-app.txt`.

## Historical phase list (superseded)

This list predates the implementation recorded in the verification section at
the end of this document. Current status is tracked in
`design/development/ACCEPTANCE-MATRIX.md`; fractional scaling, Wayland pointer
routing, clipboard, drag-and-drop and session restoration are implemented, while
compositor-level re-captures remain test-tooling work.

1. Add fractional scaling (`wp_fractional_scale_v1`/`wp_viewporter`); validate
   125/150/250% under Wayland (integer 1x/2x already verified).
2. Pointer verification: add an injectable Wayland input harness (or run under a
   compositor with virtual-pointer support) and exercise click, drag, wheel,
   resize and focus changes.
3. Clipboard: wl_data_device source/offer for text and `text/uri-list`, matching
   the X11 copy/cut semantics and selection-loss events.
4. Drag-and-drop: data-device source (drag selected files out) and target (drop
   into a pane) with the same copy-only negotiation and confirmation path as
   XDND.
5. Session restoration and resize verification; Wayland-specific tests.
6. Packaging: clean-room build with `wayland-devel`/`libxkbcommon-devel` (added
   to BuildRequires) and runtime `Requires` generated from ELF dependencies.

## Verification — RV-03 remediation (2026-12-03)

The following fixes were implemented and unit-verified on the reference host;
a live compositor re-run of scrolling and fractional scaling was **not**
possible in this environment (no Wayland compositor was started). Treat the
unit evidence as code-level verification, not as a compositor capture.

- **In-buffer scrolling and partial damage.** `Wayland::copy_area` shifts the
  CPU framebuffer (`copy_fb_area`, reverse row order when scrolling up) and
  accumulates a physical damage rectangle. `present` copies only the damaged
  rows into a recycled `wl_shm` buffer; a fresh/reallocated buffer is painted
  in full once. No `SlotPool::new` is created per configure.
- **Unified physical sizing.** Surface-logical size, compositor output scale and
  the application UI scale now share `recompute_buffer_dims`:
  `physical_w = round(round(surface_w * output_scale / ui_scale) * ui_scale)`.
  `put_image` therefore never crops at fractional `--ui-scale`; configure and
  scale changes keep the compositor-owned surface size instead of resetting to
  the startup `--w/--h`.
- **Input parity.** `AxisAccumulator` coalesces touchpad pixel deltas and
  high-resolution `value120` wheel units, ignores stop/zero events and emits
  only non-zero steps. Linux `BTN_SIDE`/`BTN_EXTRA` (0x113/0x114) map to X11
  buttons 8/9 for Back/Forward and Settings capture. Pointer and DnD
  coordinates are translated from surface-local into App logical space.
- **Bounded clipboard/DnD reads.** Both the paste and drop pipe readers stop at
  1 MiB, matching the X11 property limit.
- **Event-loop wake pipe.** A `pipe2(O_CLOEXEC|O_NONBLOCK)` `WakeFd` is
  registered with calloop; paste/drop threads wake the loop after sending. The
  dispatch timeout maps a negative value to `None`, so a settled window blocks
  until input or a worker wake.

Unit tests: `wayland::tests::{copy_fb_area_shifts_up_and_down_without_aliasing,
axis_accumulator_ignores_zero_stop_and_accumulates_touchpad_deltas,
linux_mouse_buttons_map_side_buttons_to_x11_back_and_forward,
recompute_buffer_dims_matches_put_image_at_fractional_ui_scale}`. Commands and
observed output are recorded in `design/development/ACCEPTANCE-MATRIX.md`
(rows RV-03 and RV-12).
