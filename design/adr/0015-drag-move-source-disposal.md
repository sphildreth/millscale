# ADR 0015 — Outgoing drag-move disposes of sources recoverably

- Status: accepted
- Date: 2026-12-02
- Related: ADR 0009 (Trash and deletion policy), ADR 0014 (opt-in confirmation), ADR 0004 (safety), MS-201, MS-203b, MS-207
- Amends: ADR 0009 (scope: drag-triggered disposal) and ROADMAP MS-203b
- Supersedes: none
- Proposed amendment: ADR 0033 (pending acceptance) replaces provision 5 (X11 stays Copy-only at the source) with negotiated XdndActionMove. This record remains binding until that proposal is accepted.

## Context

An outgoing drag-and-drop gesture can be negotiated as a **move**. By the time
Millscale learns that the destination accepted the drop, the destination already
holds its copy; the only remaining question is what happens to the originals.

The Wayland source path answered that question destructively. `DataSourceHandler::dnd_finished`
emitted `Event::DragMove`, and the handler deleted the originals inline:

```rust
let result = if meta.file_type().is_dir() {
    std::fs::remove_dir_all(&path)
} else {
    std::fs::remove_file(&path)
};
```

That violated three documented contracts at once:

1. **Recoverability (ADR 0009).** The policy is recoverable deletion by default,
   with permanent deletion requiring an explicit action. Nothing about grabbing an
   icon with the mouse and releasing it over another window is an explicit
   irreversible delete, and nothing about the gesture communicates that files are
   about to be destroyed. The result was also not reversible with `Ctrl+Z`, unlike
   every other deletion route in the application.
2. **No unbounded UI-thread filesystem I/O (`AGENTS.md`, MS-032).**
   `remove_dir_all` ran on the UI thread over arbitrary user paths. Dragging a
   large directory tree out freezes the interface for the duration, and the
   operation could not be cancelled.
3. **Truthful user-facing documentation.** The README limitation read *"DnD is
   copy-only at the source; move negotiation is not yet implemented."* That is
   true of the X11 backend, which only ever sends `XdndActionCopy`, but false of
   the Wayland backend. A user who relied on the README to decide when it was safe
   to drag was misinformed about a capability that destroys files.

The X11 **target** side was already correct — it always replies
`XdndActionCopy` so that an external move request cannot delete someone else's
files behind their back. The defect was specific to Millscale acting as a drag
*source* on Wayland.

## Decision

1. **Disposal is a file operation, not an event-handler side effect.** The
   `DragMove` event now builds a `ops::Plan` and hands it to `request_confirm`,
   the same entry point used by every keyboard and pointer file change. It runs on
   the operation worker with progress, cancellation, conflict handling and the
   undo journal. The handler performs no filesystem call.
2. **The default disposition is Trash.** `Plan::trash` routes through the
   freedesktop engine, producing `files/` and `info/` records and an
   `Undo::Restore` entry, exactly as `Delete` does.
3. **Permanent disposal is opt-in and sticky**, via
   `dnd_move_source = trash | permanent`, exposed as **Settings → Desktop →
   Drag-out move** and cycled between the two values. The irreversible option can
   only be chosen deliberately in Settings; it is never selected implicitly, and a
   malformed config value falls back to `trash` rather than to `permanent`.
4. **The dialog copy names the disposition.** The recoverable plan says the
   originals "stay recoverable in Trash"; the permanent plan says "This cannot be
   undone". With `confirm_operations = true` the user sees that before anything
   happens; with it off the operation still runs, satisfying ADR 0014.
5. **X11 stays Copy-only at the source.** Implementing `XdndActionMove`
   negotiation needs a destination-verified commit protocol and an interop
   harness; until then the backend does not offer an action it cannot honour, and
   the README states the limitation per backend rather than globally.
6. **The per-item trash primitive takes its root as an argument.** `trash_one`
   mirrors the existing `empty_trash_contents(&root, …)` convention so the
   recoverability contract can be tested without any test touching the operator's
   real Trash.

## Consequences

- A drag the user did not intend no longer destroys data irreversibly, and is
  reversible with `Ctrl+Z` or by restoring from Trash.
- The UI thread cannot block on a drag-completion delete, and the operation is
  cancellable with visible progress like any other.
- A Wayland destination expecting `mv` semantics sees the originals appear in
  Trash rather than vanish; **Settings → Desktop → Drag-out move → Delete
  permanently** restores the old behavior for users who want it.
- The README limitation is now per-backend and accurate; `docs/getting-started.md`
  and `docs/file-operations.md` describe the disposition and the setting.
- Tests: `ops::tests::trashed_drag_move_source_is_recoverable_end_to_end`
  (trash → record written → `undo_one` restores tree and contents),
  `ops::tests::permanent_drag_move_disposal_is_not_recoverable` (pins that the
  irreversible option records no reversal),
  `app::tests::drag_move_disposal_is_recoverable_unless_permanent_is_configured`
  and `…_reports_the_real_item_count` (the pure decision), plus config default,
  round-trip, fallback-on-garbage and Settings → Desktop row tests.
- Untested: an actual compositor round-trip. `dnd_finished` → `DragMove` is
  exercised by the 2026-11-29 Sway evidence for action negotiation; the new
  disposal half is verified at the plan and filesystem level, not through a live
  drag. Re-running that harness closes the last gap.

## Alternatives rejected

- **Keep permanent deletion, add only a confirmation.** Still leaves the
  unrecoverable default when `confirm_operations` is off (the default), and still
  runs the removal on the UI thread.
- **Delete permanently but asynchronously.** Fixes the freeze, not the data loss.
- **Refuse Move in the offered action set (Wayland like X11).** Honest and safe,
  but it silently downgrades an interaction users expect from a file manager, and
  a destination that already committed to move would be left pointing at files
  that are still there.
- **Reuse `delete_key_permanent` for this path.** Conflates an explicit keypress
  policy with the consequence of a pointer gesture; a user who made `Delete`
  permanent should not thereby have every drag-out become irreversible.
- **Add a `--dnd-move-action` CLI flag.** The behaviour is a standing policy, not
  a per-run experiment; a flag would advertise the destructive option without
  making the safe default discoverable.
