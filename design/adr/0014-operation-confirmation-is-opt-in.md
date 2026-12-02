# ADR 0014 — Operation confirmation is opt-in

- Status: accepted
- Date: 2026-12-01
- Related: ADR 0009, R22, MS-201, MS-207
- Amends: ADR 0009 (confirmation default) and ROADMAP MS-207
- Supersedes: none

## Context

Every file-changing plan used to show a second modal dialog after the command or
after the name prompt had already been accepted. For `F7` the user typed a folder
name and pressed Enter, then had to press Enter again to create it; the same
happened for rename, copy/move, paste, drop, Trash, delete, empty Trash, archives
and Trash restore. The second dialog added a confirmation step without adding
information the user did not already have, and it is the main source of friction
in the everyday flow.

The dialog still has value for cautious users, so it should be selectable rather
than deleted. Destination conflicts are a different case: they need a real
decision (replace, skip, keep both, cancel) and must never disappear.

## Decision

1. Add one boolean, `confirm_operations`, exposed as **Settings → General →
   Confirm operations** and persisted in the config file. It defaults to **false**.
2. When the setting is off, a plan starts as soon as the command or name prompt
   is accepted. The same execution path (`run_confirmed`) serves the keyboard
   confirm, the pointer confirm and the immediate path, so the two cannot drift.
3. The setting covers every plan confirmation (`request_confirm`), Empty Trash
   and Delete from Trash. It does not remove the conflict dialog.
4. When the setting is on, dialog content is unchanged: action, recoverability,
   item count, total size when known, destination, and Cancel as a no-op.
5. Safety rules are unchanged: no silent permanent fallback when no usable Trash
   exists, and a move never removes its source before the destination commits.
6. The default flow treats the command or the accepted name prompt as the
   confirmation. `Ctrl+Z` remains the reversal path for an accidental operation.

## Consequences

- Everyday creation/rename/copy/delete no longer needs a second Enter.
- A mistyped name or unintended Trash move is now executed immediately; undo
  covers the documented eligible cases, and the status bar/progress still report
  the result.
- Cautious users restore the old behavior with one setting.
- Scripted UI evidence that asserted the confirm overlay must opt in
  (`confirm_operations = true`); the 2026-11-29 XDND evidence predates this change
  and is retained as historical evidence only.
- Tests: the config default and round trip, the Settings → General row, and the
  existing render/prompt tests. The confirmation dialog itself remains covered by
  the `Overlay::Confirm` rendering and key/pointer handlers.

## Alternatives rejected

- Keep the confirmation on by default: rejected by the user; it is the reported
  friction.
- Suppress only `F7`: the request is for every second confirmation dialog.
- Suppress the conflict dialog as well: rejected — a conflict is a data
  decision, not a redundant confirmation.
- Remove the dialog entirely: rejected; it remains useful as an opt-in summary.
