---
id: ADR-0022
title: "Bounded operation queue with apply-to-all conflicts and per-item reporting"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - io
categories:
  - operations
  - reliability
  - ui
summary: "Queue file operations, apply conflict decisions to all remaining items, report per item, and retry failures"
date_recorded: "2026-12-09"
date_proposed: "2026-12-09"
date_accepted: "2026-12-09"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Direct maintainer instruction in the DSH session, 2026-12-09"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Direct maintainer instruction in the DSH session, 2026-12-09"
supersedes: []
superseded_by: []
amends: []
amended_by:
  - ADR-0030
refines:
  - ADR-0017
related_adrs:
  - ADR-0009
  - ADR-0014
  - ADR-0017
legacy_ids: []
qualification: "Accepted 2026-12-09; implementation in progress."
---

# ADR 0022 — Bounded operation queue with apply-to-all conflicts and per-item reporting

## 1. Context and problem statement

Every file operation currently opens one modal, runs one worker and reports a
single count. The conflict dialog applies one decision to one conflict, there is
no per-item failure list, no retry, and no byte/speed/ETA. A large copy therefore
requires a new modal per collision and ends in an eight-second status line.

## 2. Requirements and decision drivers

- Operations stay background, cancellable and journaled.
- A conflict decision can apply to all remaining conflicts in one operation.
- Per-item completed/skipped/failed rows are visible and a failed item can be
  retried without redoing completed work.
- The queue is bounded; it must not spawn unbounded workers or grow without
  limit.
- No source is deleted before the destination is committed, and no new
  privilege or dependency is introduced.

## 3. Alternatives considered

1. Keep one modal and add only an "apply to all" checkbox. Smallest change, but
   no per-item reporting or retry.
2. One process per queued operation. Rejected: unbounded processes and duplicate
   cancellation semantics.
3. A persistent cross-session queue. Deferred; the first increment is in-memory
   and bounded.

## 4. Decision

- Add an in-memory, bounded FIFO operation queue owned by the app. One operation
  is active at a time; a new request is enqueued while another runs.
- A conflict decision may be marked "apply to all remaining conflicts"; the
  worker receives that policy for the rest of the current operation.
- The worker emits per-item results (completed/skipped/failed with reason) and
  byte progress. The app shows a report overlay rather than a count-only status.
- Retrying failed items creates a new plan containing only those items and a new
  journal group; completed items are not repeated.
- Pause/resume and cross-session persistence are explicitly out of scope.

## 5. Rationale

One active operation preserves the existing journal and cancellation model, so
undo groups stay unambiguous. A bounded queue removes the modal-per-file
friction without inventing concurrent operation semantics. Per-item results and
retry are localized to the existing plan/execute/report path.

## 6. Binding architectural constraints and invariants

- All filesystem work remains on the operation worker; the UI thread never
  reads, writes or stats a source.
- The queue is bounded (proposed 8 entries); overflow is refused with a reason.
- Conflict policy is scoped to one operation; a queued operation starts with
  the user's default policy.
- Cancellation stops the active operation and leaves already-committed items
  intact; queued entries may be cancelled individually.
- Undo is one journal group per user-visible operation, including a retry plan.
- No new native codec, FFmpeg, plugin or privilege path.

## 7. Consequences and trade-offs

### Positive consequences

- Large batches can be started once and observed item by item.
- Collisions no longer require a modal each.
- Failed items can be retried without re-copying successful ones.

### Negative consequences and risks

- The operation UI and message protocol grow; tests must cover queue overflow,
  apply-to-all, retry and cancellation.
- A queued operation's sources may change before it starts; the existing
  revalidation rules apply per item.

### Compatibility and product behavior

The default flow remains start-immediately for one operation. The optional
confirmation dialog remains unchanged. Existing journal and undo behavior is
preserved per operation.

## 8. Security, privacy and data integrity

Apply-to-all never silently overwrites: Replace is still an explicit choice and
Skip/Keep both remain available. A retry plan revalidates each source and never
deletes a source before its destination is committed. No credentials or new
storage are involved.

## 9. Performance, memory and operational implications

The queue holds plans (paths and metadata), bounded to 8 entries. One active
worker keeps CPU/memory behavior comparable to today. Byte progress adds one
message per chunk interval, not per byte; the existing throttle applies.

## 10. Implementation, migration and recovery

Implement in `ops.rs` (queue state and per-item results), `app.rs` (report
overlay and retry command) and `render.rs`. No state migration: the queue is
process-local. A crash loses queued entries; no partial destination is
published because staging rules are unchanged.

## 11. Verification and architectural fitness

Tests: apply-to-all on a 1,000-item synthetic copy, per-item failure rows, retry
of only failed items, queue overflow, cancellation, and one journal group per
operation. The existing operation suite and the full pre-commit gate must pass.

## 12. Related decisions and references

- ADR-0009 — Trash and deletion policy.
- ADR-0014 — confirmation is opt-in.
- ADR-0017 — operation-scoped undo journal.
- [ADR-0030](0030-operation-report-close-policy.md) — amends completion-report
  presentation for clean successful copy/move operations.
- `docs/file-operations.md`.

## 13. Decision authority and lifecycle history

Proposed 2026-12-09 by the coding agent. No maintainer acceptance is recorded;
this record is not authorization to implement the queue.

## 14. As-built reconstruction and outstanding decisions

Nothing is implemented. The maintainer must accept the queue/retry scope or
choose the smaller "apply-to-all only" alternative before implementation starts.

