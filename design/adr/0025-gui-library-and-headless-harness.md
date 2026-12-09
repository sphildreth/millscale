---
id: ADR-0025
title: "GUI library boundary, layout-as-data and a headless event/paint harness"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - repository
categories:
  - architecture
  - testing
  - ui
summary: "Extract the GUI into a testable library, make overlay geometry single-source and run recorded events/paint headlessly"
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
amended_by: []
refines: []
related_adrs:
  - ADR-0005
legacy_ids: []
qualification: "Accepted 2026-12-09; implementation in progress."
---

# ADR 0025 — GUI library boundary, layout-as-data and a headless event/paint harness

## 1. Context and problem statement

The GUI is a 17,400-line binary-only module. `render.rs` has three tests for
roughly 7,000 lines and none calls a `draw_*` function; the paint path, damage
coalescing and both X11/Wayland event translations have no CI-runnable tests.
Overlay geometry is still duplicated between painting and hit-testing.

## 2. Requirements and decision drivers

- No behavior change in the extraction; the same binary and UI.
- Test the paint path and event translation without a display or compositor.
- One source of geometry for each overlay.
- Keep the existing `millscale` binary name, packaging paths and CI gates.
- Stage the work so each step is reviewable and revertible.

## 3. Alternatives considered

1. Keep the binary and add `#[cfg(test)]` helpers only. Cannot create a stable
   external test surface.
2. A separate screenshot-diff service. Too heavy and still needs a display.
3. Move all modules into a new package in one change. Rejected as too large;
   the split must be incremental.
4. Extract a library target first, then move modules behind it. Chosen.

## 4. Decision

- Create a `millscale-gui` library package that owns the modules currently under
  `crates/millscale-gui/src/`, with the `millscale` binary depending on it. Keep
  the binary name and packaged assets unchanged.
- Finish the `*_layout()` pattern for every overlay; painting and hit-testing
  consume the same `Rect`s.
- Add a headless harness that feeds recorded `PlatformEvent` sequences through
  the same handlers and asserts damage rectangles/frame diffs on a CPU canvas.
- Decompose `App` only after the harness exists; the first split is scheduler,
  overlays and input routing, not a rewrite.

## 5. Rationale

A library target is the minimum change that makes integration tests possible.
Geometry-as-data removes a class of one-sided edits. Recorded events exercise
production dispatch without a compositor or root.

## 6. Binding architectural constraints and invariants

- The shipped binary name, desktop entry, cache/config paths and packaging remain
  unchanged.
- No renderer/backend rewrite; X11 and Wayland behavior is not changed by the
  extraction.
- The harness runs headlessly and without root or a compositor.
- Layout is the single source of geometry; painting and hit-testing never
  duplicate a rectangle literal.
- Each extraction step keeps the full gate green.

## 7. Consequences and trade-offs

### Positive consequences

- Paint, damage and event paths become regression-testable in CI.
- Overlay geometry bugs become test failures rather than screenshot reviews.

### Negative consequences and risks

- A package split touches build paths, packaging scripts and the About
  dependency list; these must be updated in the same change.
- Recorded events can drift from real backends; a small live smoke remains
  necessary.

### Compatibility and product behavior

No user-visible behavior change is intended. If a geometry bug is found, it is
fixed to the painted behavior.

## 8. Security, privacy and data integrity

The harness uses synthetic fixtures only; no personal paths, Trash or cache. No
new unsafe code is expected. The extraction does not change the input boundary.

## 9. Performance, memory and operational implications

A library target does not change runtime performance. The harness runs on CPU
and is bounded; it is not part of the shipped binary's hot path.

## 10. Implementation, migration and recovery

Step 1: add the package/lib and re-point the binary. Step 2: finish layout
helpers. Step 3: add recorded-event tests. Step 4: split `App` incrementally.
Each step is independently revertible; no data migration.

## 11. Verification and architectural fitness

The full pre-commit gate, the existing binary tests, and new headless paint/event
tests must pass. Packaging scripts and `Cargo.toml` metadata are updated in the
same change. `scripts/generate-about-deps.sh --check` must stay current.

## 12. Related decisions and references

- ADR-0005 — renderer boundary.
- `design/ui/UX-SPEC.md`, `design/development/ACCEPTANCE-MATRIX.md`.

## 13. Decision authority and lifecycle history

Proposed 2026-12-09 by the coding agent; accepted 2026-12-09 by direct maintainer instruction from Steven Hildreth.

## 14. As-built reconstruction and outstanding decisions

Nothing is implemented. The maintainer must accept the package split and the
staged decomposition before work starts; the alternative is to keep the binary
and add only test-only modules.

