---
id: ADR-0033
title: "Outgoing X11 drag-move negotiation with recoverable source disposal"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - platform
categories:
  - drag-drop
  - interop
  - deletion
  - safety
summary: "Negotiate XdndActionMove alongside Copy for outgoing X11 drags, disposing of sources only after a successful Move confirmation and through the existing recoverable Trash/opt-in permanent plan"
date_recorded: "2026-12-17"
date_proposed: "2026-12-17"
date_accepted: "2026-12-17"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Explicit approval of ADR-0033 in the DSH session, 2026-12-17"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Explicit maintainer approval of ADR-0033 in the DSH session, 2026-12-17"
supersedes: []
superseded_by: []
amends:
  - ADR-0015
amended_by: []
refines: []
related_adrs:
  - ADR-0004
  - ADR-0009
  - ADR-0014
  - ADR-0019
legacy_ids: []
qualification: "Accepted 2026-12-17 by explicit maintainer approval in the DSH session; implementation pending."
---

# ADR 0033 — Outgoing X11 drag-move negotiation with recoverable source disposal

## 1. Context and problem statement

ADR-0015 made outgoing drag-move disposal safe on Wayland: a destination that
accepts Move causes the `DragMove` event to build an `ops::Plan` and go through the
operation worker, with Trash as the default disposition and permanent disposal
only when **Settings → Desktop → Drag-out move** is explicitly set to permanent.
The same ADR deliberately kept the X11 source copy-only because a move needs a
destination-confirmed commit and an interop harness.

The current X11 source state still reflects that decision. `app::external_drag_step`
offers only `text/uri-list` and sends `XdndActionCopy` on every `XdndPosition`;
`XdndStatus` records only the accept bit and ignores the target's action;
`XdndFinished` clears the drag without considering its success or action. The
incoming target path is copy-only by design: it replies Copy and copies the
incoming files, never deleting the external source. The README states the
per-backend limitation. The task requires X11 source parity: negotiate
`XdndActionMove` alongside `XdndActionCopy`, while preserving every ADR-0015
recoverability rule.

This record amends only ADR-0015's provision 5 (X11 stays Copy-only at the
source). The default Trash disposition, the permanent opt-in, the operation-worker
requirement and the incoming copy-only rule remain unchanged.

Observed repository state on 2026-12-17 (base `436b2c9`): `x11.rs` defines the
`XdndActionMove` atom and sends/receives status and finished messages, but the
outgoing paths in `app.rs` always propose Copy and never branch disposal on a
successful Move; the incoming path replies Copy. No X11 Move harness exists.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Offer both Copy and Move for outgoing X11 drags and honour target negotiation | This workstream; ADR-0015 | The source must track a proposed action, a target status action and the finished action. |
| Dispose of source files only after the destination confirms a successful Move | ADR-0015; ADR-0009; ADR-0004 | Status alone, a drop request or a timeout is not confirmation. |
| Default disposal is recoverable Trash; permanent/true `mv` only by explicit opt-in | ADR-0015; ADR-0009; ADR-0014 | Reuse the existing `dnd_move_disposal` plan and setting; no inline filesystem calls. |
| Failed, cancelled or Copy drops leave source files untouched | This workstream; ADR-0015 | Gate disposal on `XdndFinished(success, Move)` for the current target and drag. |
| Incoming drags remain copy-only; dropping into Millscale never deletes the external source | ADR-0015; F-S8 | Do not change the target path. |
| No UI-thread filesystem I/O; no new C/C++ or FFI drag library | AGENTS.md; ADR-0004; ADR-0027-C05 | Use the existing `x11rb` source/target protocol and operation worker. |
| The documentation must state the real X11/Wayland behaviour | README; ADR-0015 | Remove the copy-only X11 limitation only when the negotiated Move is implemented and verified. |
| Interop is tested with an independent X11 peer, not only unit state | This workstream; ADR-0019 | A real-protocol harness is required for the commitment and disposal paths. |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep X11 Copy-only at the source (ADR-0015 provision 5) | No new risk; simple | Does not meet the requested X11 parity; Shift-drag and move-aware targets still copy | Rejected by the workstream requirement |
| Dispose when the target's `XdndStatus` accepts Move or when `XdndDrop` is sent | Earlier disposal | The target has not finished; a failure, cancellation or data-transfer error would lose source files | Rejected |
| Dispose based on the action the source proposed rather than the action the target finished | Simpler state | Ignores the target's actual accepted action and treats a rejected or Copy drop as Move | Rejected |
| Advertise Move and permanently delete the originals by default | True `mv` semantics | Violates ADR-0015's recoverable default and the explicit-permanent-only rule | Rejected |
| Add a custom stage-then-commit protocol on top of XDND | Stronger destination verification | More protocol surface and counterparty requirements than XDND v5 already provides; no destination compatibility for a bespoke layer | Rejected for this change |
| Use a different backend or shell out to `mv` | Reuses existing `mv` | No destination confirmation, race-prone, UI-thread danger, and would bypass the trash engine | Rejected |

## 4. Decision

### Outgoing action negotiation

The X11 source supports both `XdndActionCopy` and `XdndActionMove` on an outgoing
drag. The proposed action is chosen from the user's modifier state at each
`XdndPosition`:

- no relevant modifier proposes `XdndActionCopy`;
- Shift proposes `XdndActionMove`;
- Control (alone or with Shift) forces `XdndActionCopy`.

This matches the existing internal pane-drag convention (Shift moves, otherwise
copies) and makes move negotiation explicit. A modifier change while the pointer
is over a target must send a new `XdndPosition` so the target can renegotiate; the
source does not silently change its action without telling the target.

The source records both the target's `XdndStatus` accept bit/action and the later
`XdndFinished` success bit/action for the current drag and target. It sends
`XdndDrop` only as the existing accepted-drop sequence; it never treats a status
or a drop message as permission to dispose. The target's `XdndFinished` action is
the authoritative performed action. The source honours the target's action even
if it differs from the initially proposed one, but it does not dispose unless the
finished action is Move and the drop succeeded.

### Disposal

Disposal is triggered only when all of the following hold for the current drag:

1. the target accepted and the drop was sent;
2. an `XdndFinished` message arrives from the current drag target before the
   existing deadline;
3. its success bit is true; and
4. its action is `XdndActionMove`.

In that case the source paths captured at drag start are handed to the existing
`dnd_move_disposal` decision and the operation-worker plan path, exactly as on
Wayland. The default plan is recoverable Trash (freedesktop records plus
`Undo::Restore`); permanent/true `mv` disposal happens only when the persisted
**Settings → Desktop → Drag-out move** setting is the explicit permanent option.
The source must not run `remove_dir_all`, `remove_file`, a rename or any other
filesystem operation in the event handler. A failed, cancelled, timed-out, lost
or Copy-ending drag leaves the source files untouched and reports no false
success. A successful disposal is one operation with the existing progress,
cancellation, conflict and undo semantics.

Incoming drags remain copy-only: the target always replies Copy, copies into the
destination and never disposes of or deletes the external source. No existing
external-source deletion path is added.

The README, `docs/getting-started.md`, `docs/file-operations.md` and
`docs/configuration.md` must describe the X11 and Wayland behavior together
(Shift requests Move, otherwise Copy; default Trash disposal; permanent only via
the explicit setting; incoming always Copy). The old "Copy only on X11" claim is
removed only when the implementation and its tests exist.

## 5. Rationale

XDND v5 already has the destination-verified commit signal ADR-0015 asked for:
`XdndFinished(success, action)`. The source does not need a bespoke protocol, but
it must wait for that message and honour its action. Using the existing
`dnd_move_disposal` plan keeps X11 and Wayland on one disposal policy and one
worker path; the only backend change is the negotiation and commit detection.

Proposing Copy by default and Move on Shift is safe and consistent with the
application's pane drag behavior. It lets a destination that supports Move
complete a move without making an ordinary drag implicitly destructive. Trash
remains the default disposition, so even an accepted move does not destroy user
data irreversibly.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0033-C01 | The X11 source MUST negotiate both Copy and Move; the proposed action follows the documented modifier rule and modifier changes are renegotiated. | V01 |
| ADR-0033-C02 | A source MUST NOT be disposed on the basis of `XdndStatus`, `XdndDrop`, a timeout or the source's proposed action. Disposal requires `XdndFinished(success=true, action=Move)` from the current drag target before the deadline, once per drag. | V02 |
| ADR-0033-C03 | Disposal MUST go through the existing deferred operation plan on the worker; default Trash, permanent only from the explicit persisted setting. The event handler MUST NOT call filesystem mutation APIs. | V02, V03 |
| ADR-0033-C04 | Failed, cancelled, timed-out, lost or Copy-ending drags MUST leave source files unchanged. The source MUST NOT dispose of a target's files or a different drag's paths. | V02 |
| ADR-0033-C05 | Incoming drags MUST remain copy-only; Millscale MUST NOT delete the external source. | V04 |
| ADR-0033-C06 | No new C/C++ or FFI drag dependency; use `x11rb` and the existing worker. No UI-thread filesystem I/O. | V03, V05 |
| ADR-0033-C07 | X11 and Wayland docs/README MUST state the same negotiated actions and disposal default; the copy-only claim MUST be removed only with the implementation. | V05 |
| ADR-0033-C08 | Tests MUST use independent peers and synthetic temporary fixtures, never the operator's home, Trash or personal files. | V02, V04 |

## 7. Consequences and trade-offs

### Positive consequences

- X11 users gain the move-drag parity that Wayland already offers, including
  Shift-drag move and destination-selected action.
- Source deletion remains recoverable by default and observable in the operation
  queue/report rather than an invisible event-handler side effect.
- One disposal policy and one worker path serve both backends, so the two cannot
  diverge on Trash versus permanent behavior.

### Negative consequences and risks

- A destination that never sends `XdndFinished` or sends a failure leaves the
  source intact; the source reports that the target did not finish the drop
  rather than pretending the move completed.
- X11 has no inter-client security boundary. The source trusts the target's
  `XdndFinished` claim, as it already trusts the target to deliver a Copy. A
  malicious target could claim Move and cause the source to Trash its files; it
  could already read the dragged files. This is an accepted protocol limitation,
  not a new privilege boundary.
- The target may accept Move and still perform a copy internally; the source
  cannot inspect the destination. The documented contract is that a successful
  Move finished by the target is the commit signal.
- The extra commit check delays disposal until the target finishes and can leave
  a Trash entry if the target's later operation fails after claiming success.
  The operation report and Trash restore path make that recoverable.

### Compatibility and product behavior

No configuration, session or Trash format changes. Wayland behavior is
unchanged. X11 now matches the Wayland action set and uses the same opt-in
permanent setting. Incoming drags stay copy-only. The change is visible to
users and must appear in `CHANGELOG.md` under `[Unreleased]` and in the
user-facing drag-and-drop documentation; the README's X11-copy-only limitation is
removed only when the implementation is verified.

## 8. Security, privacy and data integrity

The source removes only the paths captured for the current drag, after the
current target confirms a successful Move. It never derives source paths from a
target-supplied URI list and never follows a symlink while disposing; the
existing Trash engine handles symlinks with `lstat` semantics and per-mount
containment. The operation worker owns all filesystem access.

No credential is involved. The existing X11 requestor allowlist for
`XdndSelection` and the current-target check for `XdndStatus`/`XdndFinished` are
retained. X11 drag-and-drop is not a security boundary between clients; the
record does not claim it is. Source data is not copied into logs or diagnostics
beyond the existing status/report behavior. The default disposition is
recoverable, and the permanent choice can only be made explicitly in Settings.

## 9. Performance, memory and operational implications

There is no new polling loop, worker or timer. The source state machine adds a
small amount of per-drag metadata (proposed/status/finished action and a
once-only disposal guard). Disposal runs on the existing operation worker with
the existing progress, cancellation, conflict and undo machinery. A failed
target commit does not schedule work. No latency or memory measurement is
claimed until the harness runs; the existing 3-second drop deadline remains and
an expired drag leaves sources untouched.

## 10. Implementation, migration and recovery

Affected boundaries:

- `crates/millscale-gui/src/x11.rs` — the existing `XdndActionMove` atom and
  status/finished send paths are already present; the source protocol calls and
  event surface must expose the negotiated action and success cleanly.
- `crates/millscale-gui/src/platform.rs` — carry the target action and finished
  outcome to the application without leaking X11 types where the shared interface
  does not need them.
- `crates/millscale-gui/src/app.rs` — `ExternalDrag` state, modifier-driven action
  selection, status/finished handling, once-only disposal via
  `dnd_move_disposal`/`request_confirm`, and timeout/cancel cleanup.
- `README.md`, `docs/getting-started.md`, `docs/file-operations.md`,
  `docs/configuration.md` and `CHANGELOG.md`; and
- the X11 protocol/harness tests and the full gate.

No stored state is migrated. Rollback is removal of the Move offer and the
finished-action disposal branch, restoring the ADR-0015 X11 Copy-only behavior;
no Trash record format or configuration changes are involved.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01 | Unit state-machine tests for modifier selection (no modifier, Shift, Control, Control+Shift) and renegotiation after a modifier change. | Copy/Move proposal follows the documented rule; the target receives the updated action. | Planned |
| V02 | C02, C03, C04, C08 | Independent X11 XDND peer harness (Xvfb or the reference X11 session) with synthetic temporary sources: Copy accepted, Move accepted with the default Trash setting, Move accepted with permanent opt-in, failed/cancelled Move, and no `XdndFinished`. | Copy and failed/cancelled/no-finished cases leave originals untouched; default Move produces Trash records and an undoable plan; permanent Move removes originals only with the explicit setting; disposal happens once. | Planned |
| V03 | C03, C06 | Review/dispatch tests that the event handler only builds a plan and posts work; confirm no filesystem call in the X11 app path. | No UI-thread removal/rename; the operation worker owns disposal. | Planned |
| V04 | C05 | Regression tests for incoming X11 drag with a Move request from the source. | Target replies Copy and copies; external source is untouched; status reports the copy. | Planned |
| V05 | C06, C07 | Documentation review plus `cargo tree`/dependency inspection and the full gate. | No new native dependency; README/docs consistently describe both backends; `python3 scripts/do-precheck.py` passes. | Planned |

The independent peer harness and a live Cinnamon X11 drag to a third-party target
remain the verification work after implementation. The live confirmation is part
of the Fedora 45 checklist and is not claimed here.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Amends | [ADR-0015](0015-drag-move-source-disposal.md) | Replaces provision 5's X11 Copy-only rule with negotiated Move. The recoverable Trash default, permanent opt-in, operation-worker disposal and incoming copy-only rules remain unchanged. |
| Related | [ADR-0009](0009-trash-and-deletion-policy.md) | Trash and deletion policy that the default disposal must preserve. |
| Related | [ADR-0014](0014-operation-confirmation-is-opt-in.md) | Confirmation remains opt-in; a permanent disposition is never implicitly chosen. |
| Related | [ADR-0004](0004-performance-safety.md), [ADR-0019](0019-pre-commit-quality-gate.md) | No UI-thread I/O and the required gate. |
| Implementation evidence | `crates/millscale-gui/src/x11.rs`, `platform.rs`, `app.rs` (`ExternalDrag`, `external_drag_step`, `handle_xdnd_message`), `ops.rs` (`dnd_move_disposal`) | Reviewed boundaries; no production change is made by this proposal. |
| Documentation | `README.md`, `docs/getting-started.md`, `docs/file-operations.md`, `docs/configuration.md` | Current X11 copy-only limitation and the behavior that must be updated with the implementation. |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-17 | Proposed | Coding agent | Phase 0 architectural impact assessment for the X11 window-system drag parity workstream. |
| 2026-12-17 | Accepted | Steven Hildreth (maintainer) | Explicit maintainer approval of ADR-0033 in the DSH session; the constraints in §6 become binding. |

Steven Hildreth accepted this record on 2026-12-17. The X11 source may begin
advertising Move and disposing of sources within the constraints in §6; the
record remains binding unless amended or superseded.

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. No production code, protocol harness or
documentation change has been made yet.

Outstanding implementation decisions:

- whether the default proposed action should be Copy (proposed) or Move, and
  whether Shift/Control are the desired modifier mapping;
- whether a target's finished Move is sufficient commit evidence or a stricter
  destination check is wanted for a later revision; and
- whether this workstream should also add a live Cinnamon X11 peer test to the
  automated harness or leave that step to the manual checklist.

No live X11 drag result, compositor interaction or disposal measurement is claimed
until the harness and the Fedora 45 checklist are actually run.
