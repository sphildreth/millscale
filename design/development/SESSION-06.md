# Session 06 — configurable mouse back/forward buttons

Date: 2026-11-29. Reference host: Fedora 45, X11 `:0`, rustc/cargo 1.100.1.

Follow-up usability request: Nemo's mouse back button should work in Millscale,
and the mapping must be configurable for a five-button mouse. No source-modifying
file operation was enabled.

## Implementation

- X11 side buttons **8 = back** and **9 = forward** are the defaults. They invoke
  the existing `navigation.back` / `navigation.forward` commands, so history
  semantics and pane focus are identical to `Alt+Left`/`Alt+Right`.
- Wheel buttons 4/5 remain vertical scrolling unless the user deliberately
  assigns them. Horizontal/wheel buttons 6/7 are not mapped by default.
- Settings → Desktop has **Mouse back button** and **Mouse forward button** rows.
  Clicking a row opens a capture card; the next mouse button is assigned and saved
  immediately. **Esc** cancels. Left/right clicks are rejected and the card closes
  with an explanation.
- Config version 3 adds `mouse_back_button` and `mouse_forward_button` (2–255,
  defaults 8/9). Assigning a button already used by the other direction swaps the
  previous value; a hand-edited duplicate pair is corrected to a safe pair with a
  warning.
- The mapping is pure and unit-tested (`mouse_navigation`); no new dependency and
  no UI-thread filesystem work.

## Verification

```text
cargo fmt/clippy/tests/build via ./scripts/check.sh
→ all gates passed; 120 tests, 0 failed
cargo deny check
→ advisories ok, bans ok, licenses ok, sources ok
```

Real X11 event-path tests used `XTestFakeButtonEvent` against the running window:

- session current `/tmp/ms-fixture`, history `alpha → /tmp/ms-fixture`;
  send button 8 → pane navigated to `alpha` (default mapping);
- config `mouse_back_button=6`, `mouse_forward_button=7`;
  send button 6 → pane navigated to `alpha` (custom mapping);
- Settings → Desktop, click “Mouse back button”, send button 6 →
  `config` recorded `mouse_back_button = 6`, `mouse_forward_button = 9`.

Captures:

- `design/ui/implementation/session-04/mouse-buttons-settings.png`
- `design/ui/implementation/session-04/mouse-button-capture.png`

## Limits

- Verification used synthetic X11 button events; the maintainer's exact physical
  five-button mouse was not available on this host. Buttons 8/9 are the standard
  X11 side-button assignments; the capture UI can assign whatever number the
  desktop reports.
- Assigning 4/5 intentionally replaces wheel-up/down for history navigation; the
  Settings row and documentation state this.
- No M3 source operations were enabled.
