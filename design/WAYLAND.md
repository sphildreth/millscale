# Native Wayland backend (MS-203)

Status: phase 1 verified 2026-11-29. The application still defaults to X11 until
the backend is wired into `App`; this file records the chosen architecture and
what has been proven so the work cannot be mistaken for complete.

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

## Remaining phases

1. `platform.rs`: `Window` enum (X11/Wayland) plus neutral event wrapper; change
   `App.x` to the enum, keeping the X11 event path byte-for-byte.
2. Wayland backend integrated with `App`: shared CPU framebuffer, damage-aware
   presentation, resize/configure → logical size, integer scale, output monitors,
   keyboard keysym → existing `App::key`, pointer/motion/axis → existing handlers,
   maximized/fullscreen state and size-only session restoration.
3. Clipboard: wl_data_device source/offer for text and `text/uri-list`, matching
   the X11 copy/cut semantics and selection-loss events.
4. Drag-and-drop: data-device source (drag selected files out) and target (drop
   into a pane) with the same copy-only negotiation and confirmation path as
   XDND.
5. Fractional scaling and validation at 100–250% under Wayland; screenshots and
   scripted input evidence; Wayland-specific tests in `cargo test`.
6. Packaging: install the Wayland-enabled binary in the clean-room root; verify
   both display servers remain supported (X11 retained).
