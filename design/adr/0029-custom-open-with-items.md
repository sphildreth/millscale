---
id: ADR-0029
title: "Millscale-local custom Open With items"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - repository
categories:
  - user-interface
  - configuration
  - application-launch
  - security
summary: "User-defined installed-application pins and shell-free commands live in a bounded Millscale catalogue, not in desktop entry or MIME association files."
date_recorded: "2026-12-16"
date_proposed: "2026-12-16"
date_accepted: "2026-12-16"
date_rejected: null
date_superseded: null
decision_authority: "Repository maintainer"
decision_reference: "Approval of the custom Open With implementation plan, 2026-12-16"
status_authority: "Repository maintainer"
status_reference: "Approval of the custom Open With implementation plan, 2026-12-16"
supersedes: []
superseded_by: []
amends: []
amended_by: []
refines: []
related_adrs:
  - ADR-0027
legacy_ids: []
qualification: "Catalogue, command expansion, real launch and headless Open With UI tests pass; the full pre-commit gate reports 11/11 gates and 933 tests on 2026-12-16. Display-level visual review remains outstanding."
---

# ADR 0029 — Millscale-local custom Open With items

## 1. Context and problem statement

Millscale's Open With chooser discovers installed applications from the XDG
desktop-entry directories and uses `mimeapps.list` only for an explicit default
change. It cannot retain a user's own choices: pinning an installed application
to a file type, or adding a command for selected files. Other file managers let
a user reach both from the Open With surface, but their persistence mechanisms
are not interchangeable.

Writing generated `.desktop` files and `mimeapps.list` entries would make the
choices part of the desktop environment, affect other applications and require
cache and association management beyond this feature. Executing a typed command
through a shell would make file names and user text intermix with command syntax.
The chooser therefore needs an owned, bounded catalogue and a shell-free launch
contract.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Files are opened through applications selected for their detected type | [R10](../PRD.md), MS-202 | Custom choices must fit the existing chooser and its file-type rules |
| Explicit user actions have argv semantics and no general plugin runtime | [R19](../PRD.md), MS-210 | Commands are program plus argument templates; no shell or plugin layer |
| Recoverable and transparent behavior, with no silent data loss | [PRD](../PRD.md), [performance contract](../PERFORMANCE.md) | A malformed catalogue is read-only; unrelated configuration is preserved |
| Desktop integration remains explicit and system associations are not changed implicitly | [ADR-0027](0027-desktop-file-manager-integration.md), existing Open With behavior | Adding or removing a custom item never writes desktop entries or MIME associations |
| No unbounded reads, allocations, background work or UI-thread filesystem I/O | Repository safety and performance contract | Loading and mutation are background operations with hard limits |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Install generated desktop entries and associate them through `mimeapps.list` | Choices appear in other applications and can become real desktop defaults | Changes global desktop state for a Millscale convenience; needs desktop cache and association management; arbitrary command entries become system handlers; removal has wider effects | Rejected for this feature |
| Extend the existing custom-action records with file-type filters | Reuses an established command model and picker | Custom actions report process completion and are not file openers; their placeholders and persistence differ; installed-application selection remains a separate model | Rejected; actions remain an independent feature |
| Store typed command strings and execute them through a shell | Familiar syntax, including pipelines and variable expansion | File names and user text become shell syntax; quoting and injection failures are unacceptable for an Open With action | Rejected |
| A Millscale-owned catalogue containing application references and argv templates | Keeps behavior local, preserves existing defaults, supports clear validation and shell-free launch | Not visible outside Millscale; needs its own bounded storage and management UI | Selected |

## 4. Decision

Millscale owns a versioned custom Open With catalogue under its XDG configuration
directory. An item is either a reference to an installed desktop entry or a named
argv command template, together with `Any` or one detected MIME type as its
application scope.

The chooser remains the selection surface. Matching application pins replace the
ordinary row for the same application; commands form additional rows. Installed
applications are resolved afresh from the desktop catalogue, so an updated
launcher command is followed and a removed or hidden entry becomes unavailable.
The manager, reachable from the chooser and the command palette, edits or removes
items independently of the current file selection.

Commands are tokenised before any file path is inserted. Quoting groups
arguments; the supported field codes are `%f`, `%u`, `%F`, `%U` and `%%`, with at
least one file code required. `%f`/`%u` may be embedded in an argument and
`%F`/`%U` expand to separate arguments. Unknown codes, missing file arguments and
shell syntax are not interpreted. Launch is a direct process spawn using the
active pane as working directory, with no shell, terminal, environment expansion
or path interpolation.

Catalogue mutations are explicit, atomic, bounded and applied to the latest file
contents by item ID. Comments and unrelated records are preserved. A file that
is not understood, from a future version or over its limits is read-only until
repaired. This decision does not install desktop entries, invoke a desktop cache,
or make a custom command the system default. The existing explicit default
action continues to write only the user's `mimeapps.list` for installed
applications.

The following are explicitly outside this decision: system-wide registration,
terminal and shell execution, multiple MIME types per item, drag reordering, and
custom arguments layered onto an installed-application pin.

## 5. Rationale

The local catalogue gives the user the two common creation paths without turning
a Millscale preference into a desktop-wide installation. It also lets the
validation, scope, availability and command-expansion rules remain in one
testable model. Shell-free argv templates provide predictable file opening while
retaining useful argument quoting and URI forms. Keeping custom actions unchanged
avoids breaking an existing explicit command surface with different reporting
and placeholder semantics.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0029-C01 | A custom item MUST be either an installed-application reference or an argv command template with an immutable scope and stable ID | V01, V02 |
| ADR-0029-C02 | Commands MUST NOT invoke a shell or re-tokenise substituted paths; all file codes MUST use literal argument insertion | V03, V04 |
| ADR-0029-C03 | Adding, editing, launching or removing a custom item MUST NOT write desktop entries, desktop caches or `mimeapps.list`; only the existing explicit default action may change the latter | V05, V06 |
| ADR-0029-C04 | Catalogue mutations MUST be bounded, atomic and preserve comments and unrelated records; an unparseable, oversized or future-version file MUST be read-only | V01, V07 |
| ADR-0029-C05 | A matching application pin MUST replace the ordinary row for that application without removing its default or recommended meaning; a missing application MUST NOT launch | V02, V08 |
| ADR-0029-C06 | All catalogue reads, mutations and launches MUST run outside the UI thread; management UI state MUST survive a pending operation being left and still receive its result | V09 |

## 7. Consequences and trade-offs

### Positive consequences

- Users can pin an installed application to a type or add a custom command
  directly from Open With, and manage all items without selecting a file.
- Existing XDG defaults and other applications' menus are untouched.
- Command arguments are data, not shell code; the failure mode is local and
  visible.
- The catalogue is small, inspectable and does not require a new dependency.

### Negative consequences and risks

- Custom choices are not shared with other file managers.
- A changed file type requires removing and re-adding a scoped item because the
  UI does not ask users to type MIME types.
- An installed application pin follows the desktop entry; a command item does
  not. Users wanting custom arguments must create a command item.
- A command can refer to a program that disappears or fails to spawn. This is
  reported at launch and is not prevalidated on save.

### Compatibility and product behavior

The existing chooser, XDG discovery, application ordering and explicit default
action remain. Items are stored separately from the general Millscale config and
from XDG's `mimeapps.list`; there is no migration of existing data. The feature
requires no version bump or packaging change.

## 8. Security, privacy and data integrity

The catalogue is user-owned input and is treated as executable user intent only
after explicit activation. The file is capped at 64 KiB, 32 items, 8 KiB records,
4096-byte commands and 64-character names. It is written with private
permissions through a same-directory temporary file and atomic rename. Failed
writes leave the prior file. Invalid files are read-only, so a rewrite cannot
discard lines that the reader did not understand.

No custom action is launched on application start. A command runs as the user
with inherited environment and the active pane directory. A file name remains
one argument or part of one quoted argument; `$()`, backticks, semicolons and
quotes in a name are literal data. URI placeholders are percent-encoded. No
privilege escalation or credential store is involved.

## 9. Performance, memory and operational implications

Loading follows the existing on-demand Open With worker and does not add idle
polling or startup work. The catalogue's bounded read, parse and write are small
and occur off the UI thread. Launching a long-lived application or command keeps
one reaper thread waiting, as the existing application launcher already does. No
new process pool, cache or persistent daemon is introduced.

## 10. Implementation, migration and recovery

The pure model, persistence and command expansion live in
`crates/millscale-gui/src/openwith_custom.rs`. The chooser reuses XDG desktop
discovery, loading every selectable entry once so an explicit pick or existing
reference can resolve a NoDisplay entry while ordinary rows stay hidden. The
app owns the completion channel and attaches completion to the current editor or
manager only after the worker commits. The UI expression is a chooser plus an
explicit manager, editor and application-picker view under the Open With
overlay; there is no second stored copy of form drafts in the renderer.

Removal deletes only a catalogue line. There is no Trash integration for this
preference record because no browsed file is removed; the manager states that no
application or system default is removed. Existing installations need no
migration. The user can repair an invalid catalogue by hand using the documented
format, after which it becomes writable on the next load.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01, C04 | `openwith_custom::tests::catalogue_roundtrip_preserves_comments_and_updates_by_id` and `malformed_or_future_files_are_never_rewritten` | Valid changes preserve unrelated lines; invalid and future files retain their bytes | Passed locally |
| V02 | C01, C05 | `app::tests::custom_open_with_rows_preserve_default_and_suppress_duplicate_pins` | Default first, matching pins replace ordinary rows, NoDisplay requires an explicit pin, searching filters | Passed locally |
| V03 | C02 | `openwith_custom::tests::command_validation_rejects_shell_style_or_missing_file_arguments`, `expansion_keeps_paths_as_data_and_expands_uris` and `literal_percent_and_quotes_are_not_shell_syntax` | Unsupported codes and missing file codes fail; paths stay one argument and URIs encode | Passed locally |
| V04 | C02 | `openwith_custom::tests::command_launch_records_literal_arguments_and_uses_the_pane_cwd` | A real child records the literal argument, working directory and no command substitution | Passed locally |
| V05 | C03 | `openwith_custom::tests::catalogue_roundtrip_preserves_comments_and_updates_by_id` and code-boundary review of `openwith_custom` | Mutation touches only the catalogue path and never association files | Passed locally |
| V06 | C03 | Existing `openwith::tests::set_default_is_atomic_and_preserves_unrelated_content` plus UI command-row default test | Default action remains installed-application-only | Passed locally |
| V07 | C04 | Model read-only and limit tests; save failure retention is structurally guaranteed by commit-after-write | No rewrite after validation failure or failed commit | Partially executed; filesystem failure injection not separately performed |
| V08 | C05 | `app::tests::custom_open_with_pages_paint_and_publish_accessible_titles` and catalogue reference resolution code | Missing entries remain manageable but are absent from launch rows | Model/UI path inspected; live removed-application display probe not performed |
| V09 | C06 | Worker boundaries in `begin_open_with_load`, `open_with_editor_save` and `open_with_manager_confirm_remove`; `custom_editor_validates_before_saving_and_confirms_discard` | UI thread only sends and paints; pending draft remains protected | Structural review and headless test; no instrumentation counter |

Headless paint/accessibility coverage exercises every page. Visual display review
for the new pages has not yet been recorded. The full pre-commit gate passed
11/11 gates with 933 tests on 2026-12-16.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Related | [ADR-0027](0027-desktop-file-manager-integration.md) | Defines explicit desktop integration boundaries; custom items remain local and do not add desktop registration |
| Requirement | [R10](../PRD.md) | Associations and Open With context |
| Requirement | [R19](../PRD.md) | Explicit argv-based custom behavior without a plugin runtime |
| Implementation | [IMPLEMENTATION.md](../IMPLEMENTATION.md) | Open With capability map |
| Verification | [ACCEPTANCE-MATRIX.md](../development/ACCEPTANCE-MATRIX.md) | MS-211 evidence |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-16 | Proposed and accepted | Repository maintainer | The maintainer approved the implementation plan selecting the local catalogue, two source kinds, shell-free execution and explicit default separation |

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. The catalogue and chooser implementation
follow the plan above. The full pre-commit gate passed 11/11 gates with 933
tests on 2026-12-16. Outstanding qualification is display-level visual review
and a host probe of a removed desktop entry; no further architectural choice is
required for the approved scope.
