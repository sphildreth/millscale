# ADR 0017 — Operation-scoped undo journal and redo

- Status: accepted (maintainer authorized 2026-12-06)
- Supersedes: the flat undo vector used since Session 07
- Related: ADR 0009 (Trash/deletion), ADR 0014 (opt-in confirmation),
  ADR 0015 (drag-move source disposal)

## Context

The file-operation worker returned a flat `Vec<Undo>` for every plan, and
`App::undo_stack` appended all of them. `Ctrl+Z` drained the whole stack into one
worker, so it reversed every eligible operation since launch rather than the most
recent one, contrary to `docs/file-operations.md`. The command registry already
advertised `Ctrl+Shift+Z` redo, but the dispatcher ignored it.

A second defect compounded the first: progress for a multi-action undo reported
`total: 1`, and a failure discarded the remaining actions without telling the user
which part had been reversed.

## Decision

1. The operation worker returns one `Journal` per user operation: a label, the
   forward-ordered `undo` actions, and the forward-ordered `redo` actions that can
   be expressed safely.
2. The app keeps `undo_stack` and `redo_stack` of journal groups. `Ctrl+Z` undoes
   only the newest group; `Ctrl+Shift+Z` redoes the newest undone group. A new
   operation that changes the filesystem invalidates the redo branch.
3. History is bounded by group count (32) and total actions (8192). The oldest
   group is dropped first. This replaces an unbounded per-process vector.
4. Redo is offered only for exact, re-validated inverses:
   - rename and same/cross-device move: the reverse rename/move;
   - new folder: recreate an empty folder;
   - Trash: re-trash the restored path, creating a fresh `.trashinfo` record and
     replacing the group's undo entry with the new record.
   Copy, archive creation and archive extraction remain undoable by removing
   their output, but are deliberately **not** redoable: replaying those plans
   would re-read sources that may have changed. The command reason and docs say
   so.
5. Undo/redo workers stop at the first failure and report the completed count.
   The app retries only a zero-action failure; a partial reversal is reported as
   partial and is not offered as a group retry.
6. Every filesystem action runs on a worker. The UI thread only edits the
   stacks and displays progress/results.

## Consequences

- The documented "undo the most recent eligible operation" behavior is now true.
- `Ctrl+Z` no longer acts as a session-wide rollback with surprising side
  effects.
- Users can redo rename/move/Trash/new-folder, but must repeat copy/archive
  operations themselves.
- History memory is bounded; very old groups are intentionally forgotten.
- Tests pin the group boundary, redo branch invalidation, Trash record renewal
  and partial-failure reporting.

## Alternatives considered

- **Keep one flat stack and undo only its last action.** Rejected: one operation
  can have many actions (multi-selection Trash), so the group boundary is the
  user's unit.
- **Store only the newest operation.** Rejected: loses multi-level undo and does
  not match the documentation.
- **Replay copy/archive plans for redo.** Deferred: requires conflict handling
  and source revalidation that is not needed to fix the defect, and silently
  repeating a copy can surprise the user.
