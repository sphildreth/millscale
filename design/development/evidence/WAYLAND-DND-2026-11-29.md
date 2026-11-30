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

## Move action negotiation (source)

The source now offers `DndAction::Copy | DndAction::Move` and records the
destination's selected action. An independent SCTK target was changed to select
`Move`; on a real Sway gesture it logged:

```text
Selected action: DndAction(Move)
source_actions: DndAction(Copy | Move)
selected_action: DndAction(Move)
Dropped data: Ok("file:///tmp/move-src/move.txt\r\n")
```

After `dnd_finished`, Millscale removed the source file and reported the move;
the destination's log is `wayland-dnd/move-target.log`. Copy remains the default
for this app's own target; an external destination must explicitly select Move.
`DndAction::Move` source cleanup is guarded by the completed `dnd_finished`
event, not by `dnd_drop_performed`.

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

## Rejected destination and repeated drags

Dragging a selected Millscale row to `wev` (a client that displays offers but
never accepts data) performed a real compositor gesture. Sway delivered
`dnd_drop_performed` to the source and then `cancelled`; the source destroyed
the data source, no data was read, and the fixture inode/mtime records were
unchanged (`wayland-dnd/rejected-drag-trace.log`, `rejected-wev.log`).

That test exposed a second defect: after a rejected Wayland drag the app never
received a button release, so `wayland_drag` remained set and the **next** drag
silently did nothing. `W::DragFinished` now clears the grab and row-drag state.
Two consecutive drags to the reject window then produced two independent
`start_drag` requests (`repeated-cancel-trace.log`). Commit `0e8dd6f`.

## Remaining DnD verification

- The source copy/move offer and move cleanup are verified against an external
  Move-requesting target. Millscale's own drop target still prefers Copy; a
  target-side Move policy and interruption/client-termination cases remain.
- Interrupted transfer and client termination during a transfer.
- Releasing over a surface that is itself the source can loop back into the
  app; the pre-release cancellation gesture therefore needs a neutral non-target
  surface in the harness.
- A committed deterministic `scripts/wayland-dnd.sh` that builds the peer and
  drives the full matrix; current evidence used a manually built SCTK peer.

## Target-side Move: deliberately not enabled

A target-side Move implementation was prototyped and reverted. The app target
defers filesystem placement until the user confirms the “Move files here”
dialog, while a Wayland source is expected to delete its files immediately after
`dnd_finished`. With Millscale as both source and target, the source therefore
removed the files **before** the target confirmation could rename them — a
data-loss ordering bug. Standard DnD requires the destination to complete a Move
before finishing the transfer; Millscale's confirmation model cannot guarantee
that. The app target therefore continues to prefer Copy and never requests Move.
`F-S8` records the destination-trust decision; target-side Move is left for a
future explicit design (for example a stage-then-commit protocol).

## Interrupted transfers and UI responsiveness

Wayland source `send_request` previously wrote the URI list synchronously on the
compositor event thread. A destination that stopped reading could therefore
block the entire UI. The write now runs on a short-lived `ms-wl-send` worker; a
dead destination produces `EPIPE` there and the source remains responsive. A
fresh app-source → app-target copy with the worker produced a byte-identical
file and the target confirmation dialog normally.

This is a design-level interruption fix, not a substitute for the remaining
destination-freeze/client-termination matrix; those tests still need a target
that deliberately stops reading.

## Destination termination during a gesture

An app-source drag was moved over an independent target window, the target
process was killed with `SIGKILL`, and the pointer was then released. The source
stayed alive, the fixture `keep.txt` kept its inode/content, and no drop or
filesystem mutation occurred (`destination-terminated-mid-drag.log`). The
destination log ends after motion with no `Drop performed`/`Finished`.

This covers destination termination **before** the data transfer. A target that
stops reading after accepting the offer is handled on the source side by the
asynchronous `ms-wl-send` worker (F-S9); that stalled-reader matrix still needs a
target that deliberately pauses its read.

## Stalled reader / interrupted transfer

An independent target accepted the URI list, called `receive`, then held the
pipe without reading for 30 seconds. A 20k-file selection (~20,002 entries)
was dragged onto it. The source's `ms-wl-send` worker blocked on the full pipe,
while the source UI remained interactive; screenshot
`stalled-reader-source-ui.png` and target log `stalled-reader-target.log`
(`HOLDING PIPE WITHOUT READING`).

The target was then killed. The source process stayed alive, the 20,002-entry
fixture was unchanged, and no files were removed (the target requested Move but
never completed `dnd_finished`). This verifies the interruption path at the UI
level. A destination-side read timeout remains a code-review improvement (F-S9);
the worker thread can persist until the destination closes the pipe.
