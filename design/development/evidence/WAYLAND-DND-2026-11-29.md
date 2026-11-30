# Wayland drag-and-drop interoperability — 2026-11-29

Status: **source and target drag verified end-to-end** under a real
compositor-mediated pointer gesture. Action negotiation is copy-only in the
current implementation; cancellation/rejection/interruption cases and a
committed one-command harness remain (listed at the end).

## Environment (isolated, no host desktop changes)

- Sway 1.12 / wlroots 0.20.2, headless backend, pixman renderer,
  1600x1000 output, run as an unprivileged process with a private
  `XDG_RUNTIME_DIR` and disposable config.
- `tools/wlr-virtual-pointer`: test-only Rust client implementing
  `zwlr_virtual_pointer_manager_v1`; button/motion events are driven from a
  scripted stdin. Not linked into Millscale.
- Independent peer: Smithay client-toolkit `data_device` example built outside
  the workspace, modified only for this test to offer `text/uri-list` and to
  send synthetic fixture URIs. Millscale is not a dependency of the peer.
- `grim` captures the headless output; all fixtures are disposable synthetic
  files under `/tmp`.

## Target: external source → Millscale

Gesture: Sway virtual pointer moved into the peer window, button 1 pressed,
moved over Millscale's pane, released.

Observed:

- Single peer URI: Millscale opened “Drop files here” for **1 item**
  (`target-single.png`).
- Four peer URIs (plain, spaces, Unicode, directory): Millscale opened the
  dialog for **4 items** into `/tmp/ms-drop-dest` (`target-multi-dialog.png`).
  Clicking Copy created:
  - `plain.txt` (4 B)
  - `space name.txt` (3 B)
  - `café-文件.txt` (3 B)
  - `dir with space/nested.txt` (5 B)
  (`target-multi-copied.png`).
- Source inode/mtime records before and after the copy are identical
  (`source-inodes-before.txt` / `-after.txt`): no source deletion or
  modification.
- The peer log (`target-source.log`) records the accepted `text/uri-list`,
  the drop, and the exact percent-encoded URI list.

## Source: Millscale → external target

Gesture: Sway virtual pointer pressed a selected row in Millscale, crossed the
row threshold and released over the independent peer's surface.

Observed peer data:

```text
Dropped data: Ok("file:///tmp/ms-dnd-fixture/plain.txt\r\n
file:///tmp/ms-dnd-fixture/caf%C3%A9-%E6%96%87%E4%BB%B6.txt\r\n
file:///tmp/ms-dnd-fixture/space%20name.txt\r\n
file:///tmp/ms-dnd-fixture/dir%20with%20space\r\n")
```

This covers multiple files, a directory, Unicode (`café-文件`), spaces and
percent encoding. The screenshot `source-multi-selected.png` shows the four
selected rows before the drag.

## Defect found and fixed

The target path read the offer asynchronously but did not retain the
`DragOffer`, so it never called `wl_data_offer.finish()`. A real source stayed
in the dropped state and never received `dnd_finished` (the peer log lacked
`Finished`). The offer is now stored until the worker returns the URI list and
then finished. After the fix the same gesture logs:

```text
Source mime type: Some("text/uri-list") was accepted
Drop performed
Finished
```

Commit `1acfad4`.

## Protocol trace

`virtual-pointer-trace.log` contains the `zwlr_virtual_pointer_v1`
motion/button/frame requests used to drive the gesture. Sway's tree geometry
was read through its IPC socket; no direct invocation of Millscale's internal
DnD handlers was used.

## Remaining DnD verification

- Copy vs move action negotiation: Millscale's Wayland source currently offers
  only `DndAction::Copy`; a move-requesting target, Shift-drag semantics and
  source cleanup after a move need implementation and tests.
- Rejected destination, cancellation before release, interrupted transfer and
  client termination during a transfer.
- A committed deterministic `scripts/wayland-dnd.sh` that builds the peer and
  drives the full matrix; current evidence used a manually built SCTK peer.
