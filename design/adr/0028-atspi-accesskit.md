---
id: ADR-0028
title: "Publish the custom-painted UI through AccessKit and AT-SPI"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - platform
categories:
  - accessibility
  - interfaces
  - dependencies
summary: "Project visible UI state into a bounded AccessKit tree and expose it over AT-SPI on Linux"
date_recorded: "2026-12-09"
date_proposed: "2026-12-09"
date_accepted: "2026-12-09"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Direct maintainer instruction to complete the Post-alpha hardening sprint backlog, DSH session, 2026-12-09"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Direct maintainer instruction to complete the Post-alpha hardening sprint backlog, DSH session, 2026-12-09"
supersedes: []
superseded_by: []
amends: []
amended_by: []
refines: []
related_adrs:
  - ADR-0025
  - ADR-0027
legacy_ids: []
qualification: "Accepted 2026-12-09; read-only tree projection and AT-SPI adapter implemented. Action handlers, Orca end-to-end testing and IME remain open."
---

# ADR 0028 — Publish the custom-painted UI through AccessKit and AT-SPI

## 1. Context and problem statement

Millscale paints its own surface; it has no native widget tree. The
accessibility page correctly said that no AT-SPI tree was published, so Orca and
similar tools could read nothing. The visual focus/selection/contrast work does
not substitute for screen-reader semantics.

Linux assistive technology expects AT-SPI2 objects, roles, names, selected state
and focus events. Reimplementing that protocol and object lifecycle in Millscale
would be large and error-prone. AccessKit provides the tree model and a Linux
adapter; the GUI already has a bounded view model (panes, visible rows, selected
row, status, overlay) that can be projected.

## 2. Requirements and decision drivers

- Orca must be able to read the window, sidebar, panes, visible row names,
  selected row, status line and the open dialog.
- The projection must not make a 1M-entry listing allocate 1M nodes.
- No UI-thread blocking on D-Bus; no second model that can diverge from the
  rendered listing.
- Pure-Rust dependencies and no C/C++ accessibility library.
- Keyboard operation remains the app's own input path; publishing actions is a
  later step, not a reason to block the read-only tree.

## 3. Alternatives considered

| Alternative | Disposition |
|---|---|
| Hand-written AT-SPI2 D-Bus implementation | Rejected: object lifecycle, roles and events duplicate a maintained adapter. |
| `atspi` client/objects on zbus 5 | Rejected: zbus 5's split crates carry unmaintained advisories; the project already uses zbus 6. |
| AccessKit + `accesskit_unix` | Rejected: current release still pulls zbus 5. |
| AccessKit + `nexaccess-unix` (zbus 6 community fork) | Selected: same AccessKit API, zbus 6, pure Rust. |
| No tree and document the gap | Rejected: fails the MS-32 acceptance goal. |

## 4. Decision

- Build an `accesskit::TreeUpdate` from a small `Snapshot` (window, sidebar,
  visible panes, up to 256 rows per pane, selected row, status, dialog).
- Publish it through `nexaccess-unix`'s AccessKit adapter over AT-SPI.
- Use AccessKit's adapter activation request to supply the latest tree from a
  shared snapshot; the UI thread pushes updates at a bounded rate.
- Tree text is a projection of the same listing used by the renderer; it does
  not maintain a second directory model.
- Action handlers are intentionally no-ops in this increment. Keyboard input
  remains the app's input path; Orca activation actions are a follow-up.

## 5. Rationale

AccessKit is the standard pure-Rust bridge for custom-painted applications, and
the `nexaccess-unix` fork avoids the unmaintained zbus 5 split crates while
keeping the official model. A bounded projection is cheap, testable without a
display, and cannot disagree with row names/selection because it reads the same
tab state.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0028-C01 | At most 256 rows per pane are published; a larger listing must not allocate proportional AT-SPI nodes. | V01 |
| ADR-0028-C02 | The tree is a projection of the rendered tab state; no second listing model. | V01 |
| ADR-0028-C03 | AT-SPI work must not block the UI thread or require a new C/C++ library. | V02, V03 |
| ADR-0028-C04 | Focus is the active pane's selected row; an open dialog takes focus. | V01 |

## 7. Consequences and trade-offs

### Positive consequences

- Orca can read the primary file-manager surface instead of nothing.
- The bounded tree is cheap and testable headlessly.

### Negative consequences and risks

- A community fork (`nexaccess-unix`) is now a dependency; it must be reviewed
  on upgrade.
- Only the visible window is exposed; a screen reader cannot enumerate the whole
  100k listing through AT-SPI (by design).
- Action handlers are not implemented yet, so AT-SPI activation actions do
  nothing; keyboard remains authoritative.

### Compatibility and product behavior

No user data or configuration changes. Accessibility is additive. The
accessibility page no longer claims that no tree exists, but documents the
read-only/bounded nature.

## 8. Security, privacy and data integrity

Only labels already shown in the window are published to the per-user
accessibility bus. No file contents, credentials or hidden paths outside the
visible pane are added. The adapter runs on its own async executor; the UI only
shares a cloned tree snapshot.

## 9. Performance, memory and operational implications

The snapshot is rebuilt at most every 250 ms and capped at 256 rows/pane and 64
sidebar items. A 1M listing costs the visible-window projection, not 1M nodes.
The adapter's queue is bounded by AccessKit and the update rate.

## 10. Implementation, migration and recovery

`accessibility.rs` owns the snapshot, tree builder and adapter service.
`App::accessibility_snapshot` projects the state; `App::update_accessibility`
pushes at a bounded rate. If AT-SPI is absent the adapter remains inactive and
the application proceeds normally. No stored state is migrated.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01, C02, C04 | `accessibility::tests::{tree_exposes_window_sidebar_pane_rows_and_status, dialog_becomes_the_focused_node, row_count_is_bounded}`, `app::tests::accessibility_snapshot_projects_the_active_listing` | Roles/names/focus/selection present; row count bounded | Passed |
| V02 | C03 | `cargo clippy` / no new C dependency; adapter in its own runtime | UI code has no bus calls | Passed |
| V03 | C03 | `cargo deny check` licences/sources | Pure-Rust dependencies allowed | Passed |

Not verified: an Orca session against a live AT-SPI bus, action activation, and
IME/complex-text input.

## 12. Related decisions and references

- ADR-0025 (GUI library/headless harness), ADR-0027 (desktop integration).
- `docs/accessibility.md`, `design/ACCESSIBILITY.md`,
  `design/development/ACCEPTANCE-MATRIX.md`.
- `accesskit 0.25`, `nexaccess-unix 0.1.1`.

## 13. Decision authority and lifecycle history

- 2026-12-09: proposed and accepted by Steven Hildreth (maintainer) through the
  direct instruction to complete the Post-alpha hardening backlog. The selected
  direction is AccessKit plus the zbus 6 fork, read-only tree first.

## 14. As-built reconstruction and outstanding decisions

Not an as-built reconstruction. Outstanding: action handlers, Orca end-to-end
verification, IME/bidi, and whether to upstream the zbus 6 adapter changes.
