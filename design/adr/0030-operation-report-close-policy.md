---
id: ADR-0030
title: "Auto-close clean successful copy and move reports"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - repository
categories:
  - operations
  - user-interface
  - configuration
summary: "Successful copy and move operations close their clean operation report by default; an opt-in setting keeps it open until Close or Esc."
date_recorded: "2026-12-16"
date_proposed: "2026-12-16"
date_accepted: "2026-12-16"
date_rejected: null
date_superseded: null
decision_authority: "Repository maintainer"
decision_reference: "Direct maintainer instruction in the DSH session, 2026-12-16"
status_authority: "Repository maintainer"
status_reference: "Direct maintainer instruction in the DSH session, 2026-12-16"
supersedes: []
superseded_by: []
amends:
  - ADR-0022
amended_by: []
refines: []
related_adrs:
  - ADR-0014
legacy_ids: []
qualification: "Implemented and covered by the operation completion and configuration tests; the full pre-commit gate reports 11/11 gates and 937 tests on 2026-12-16. Display-level review remains outstanding."
---

# ADR 0030 — Auto-close clean successful copy and move reports

## 1. Context and problem statement

ADR 0022 introduced a per-item operation report so completed, skipped and failed
items remain visible and failed copy/move items can be retried. The current
completion path shows that report after every operation with item results,
including a copy or move where every item completed. A user who has just
confirmed or started F5/F6 then has to dismiss a report that requires no decision
before the next queued operation can start.

The report has value when it contains a failure, a skipped item or a retry
offer. A clean copy/move whose remaining content is already available as a
completion status does not need a modal acknowledgement by default. Some users
still want the report retained as an explicit completion checkpoint.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Per-item reporting and retry for failed copy/move work remain available | [ADR-0022](0022-operation-queue-and-per-item-reporting.md) | Failures must keep the report and Retry failed |
| Operations are explicit and their failures are transparent | [R09](../PRD.md), product principles | Auto-close may not hide failures or skipped work |
| Existing confirmation before an operation starts is independent | [ADR-0014](0014-operation-confirmation-is-opt-in.md) | The new setting does not alter pre-operation confirmation |
| Configuration is explicit, persistent and documented | [R12](../PRD.md), [configuration guide](../../docs/configuration.md) | The choice must be visible in Settings and config, defaulting to auto-close |
| Queued work is bounded and one operation is active at a time | ADR 0022 | Auto-close may start the next queued operation only after completion |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Auto-close every operation report | Removes all dismissals | Hides failed items, retry and skipped work; breaks the reporting contract | Rejected |
| Keep every report open, with no setting | Current behavior; no surprise | Leaves an unnecessary modal after clean success and blocks the queue | Rejected |
| Auto-close only successful copy/move reports, opt-in retention | Matches the common file-manager flow without hiding exceptions | Successful runs lose access to per-item rows after closure | Selected |
| Add a separate confirmation prompt after completion | Explicit acknowledgement | Adds a second modal on top of the report; still requires a decision for a no-op | Rejected |

## 4. Decision

Add the persistent boolean `confirm_operation_close`, default `false` and exposed
as **Settings → General → Confirm closing reports**.

When the setting is false, a copy or move whose operation completed cleanly
closes its report automatically: the operation must have no failed or skipped
items and every per-item outcome must be `Done`. The completion summary is still
written to the status bar, the operation remains journaled, notifications retain
their existing behavior and the next queued operation may start immediately.

When the setting is true, the existing operation report remains open until the
user chooses **Close** or presses Esc. The report can still be closed explicitly
when the setting is false if it remains visible for another reason.

A report always remains when there is a failed or skipped item, including for a
copy or move, regardless of the setting. Operations other than copy and move
retain their existing report behavior. This decision amends ADR 0022's
report-overlay provision only for clean, successful copy/move completion; it
does not remove per-item reporting, retry or journaling.

## 5. Rationale

A clean, successful copy/move has no remaining decision. Its summary is already
recorded in the status bar, while a report that cannot start the next operation
without a dismissal adds friction. Failures and skipped items are precisely the
cases where the report offers retry or asks the user to inspect an incomplete
result, so those remain unconditional. The opt-in setting preserves the previous
checkpoint workflow for users who want it, without forcing it on everyone.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0030-C01 | Default `confirm_operation_close` is false and true keeps clean successful copy/move reports open until Close or Esc | V01 |
| ADR-0030-C02 | Failed or skipped outcomes always retain the report, regardless of the setting | V02 |
| ADR-0030-C03 | Only clean successful Copy and Move operations auto-close; other operation kinds retain their report | V02 |
| ADR-0030-C04 | Auto-close still records the completion summary, keeps the journal and permits the next queued operation to start | V01, V03 |
| ADR-0030-C05 | The setting does not alter pre-operation confirmation, conflict prompts, Retry failed or filesystem behavior | V01, V02; code-boundary review |

## 7. Consequences and trade-offs

### Positive consequences

- A completed copy or move no longer leaves a modal that requires a pointless
  dismissal in the default configuration.
- Queued operations start immediately after a clean success.
- The prior explicit-checkpoint workflow remains available as a setting.

### Negative consequences and risks

- Per-item rows for a clean success disappear when the report auto-closes; the
  status summary, journal and notifications remain.
- The automatic decision depends on all outcome counts and per-item outcomes
  agreeing; the check treats any failed or skipped signal as a reason to stay.
- A user who wants to inspect every successful operation must enable the setting.

### Compatibility and product behavior

This changes the default completion behavior for successful copy/move reports.
Failed and skipped reports, conflict prompts, pre-operation confirmation and
other operations are unchanged. Existing configuration files without the key
load the false default. The setting is persisted with the rest of the general
configuration and documented in [configuration](../../docs/configuration.md) and
[file operations](../../docs/file-operations.md).

## 8. Security, privacy and data integrity

The change only decides whether to show an existing in-memory report after the
worker has finished. It never changes what was copied, moved, journaled or
reported to notifications. Failures and skipped items are never auto-dismissed.
No new filesystem access, privilege, secret or persistence format is introduced.
The summary remains in the status bar, and the journal remains available for
undo/redo under the existing rules.

## 9. Performance, memory and operational implications

The check is constant-time over the bounded per-item results (the same list that
would fill the report). Auto-close releases the retained report and plan instead
of holding them in memory while the next operation is blocked. No new worker,
polling or filesystem operation is added.

## 10. Implementation, migration and recovery

The behavior is localized in the operation-done path in `app.rs`, using the
current plan kind and per-item outcomes before constructing `OpReport`. The
configuration field, load/save lines and General settings row follow the
existing boolean-setting pattern. No migration is required: an absent key means
false. If the setting is toggled while a report is already open, the current
report is unaffected; it is read at completion time.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01, C04, C05 | `app::tests::successful_copy_and_move_reports_close_unless_confirmation_is_enabled` | Copy and move close on clean success with the default; enabling keeps the report; Esc closes it | Passed locally |
| V02 | C02, C03 | `app::tests::operation_reports_remain_for_skips_failures_and_other_operations` | Skips, failures and non-copy/move operations retain the report | Passed locally |
| V03 | C04 | Queue and operation completion paths reviewed with the auto-close branch | The next queued operation is allowed to start after the report is released | Structural review |
| V04 | C01, C05 | `config::tests::operation_confirmation_is_opt_in_and_round_trips` and `app::tests::operation_confirmation_is_a_general_setting` | The boolean defaults false, round-trips and is reachable as a toggle | Passed locally |

The display-level visual check remains outstanding. The full pre-commit gate
passed 11/11 gates with 937 tests on 2026-12-16.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Amends | [ADR-0022](0022-operation-queue-and-per-item-reporting.md) | Narrows the report-overlay requirement for clean successful copy/move completion; reporting, retry and queue behavior otherwise remain |
| Related | [ADR-0014](0014-operation-confirmation-is-opt-in.md) | Pre-operation confirmation remains a separate opt-in setting |
| Requirement | [R09](../PRD.md) | Safe copy/move, progress, conflicts and completion reporting |
| Documentation | [configuration](../../docs/configuration.md), [file operations](../../docs/file-operations.md) | User-visible setting and completion behavior |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-16 | Proposed and accepted | Repository maintainer | Direct maintainer instruction to auto-close successful copy/move reports by default and keep the report when the new setting is true |

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. The implementation follows the decision
above and the full pre-commit gate passed 11/11 gates with 937 tests on
2026-12-16. Display-level review remains outstanding. No further architectural
decision remains for this behavior.
