# Accessibility review (MS-203)

Date: 2026-11-29. Scope: keyboard navigation, focus visibility, contrast and the
boundary between visual accessibility and assistive-technology integration. This
is a self-review; it is not independent certification.

## What is implemented

### Keyboard navigation

- Every command is in the command registry and reachable from the keyboard: a
  shortcut where one is assigned, the `Ctrl+K` palette otherwise, and the
  context/F10 menus. Destructive commands are never auto-repeated.
- Focus is always visible: the active pane has a header and border state, the
  selected row has the orange bar plus selection background, and the focused
  control in Settings/overlays is drawn with an orange outline or fill
  (`ORANGE` = 7.26:1 against the window background).
- Overlays open and close with documented keys; `Escape` cancels the current
  overlay or edit and never traps focus. `Tab`/`Shift+Tab` move pane focus;
  arrows move selection/categories; `Enter` activates.
- Scripted event-path evidence (`design/development/evidence/keyboard-navigation.jsonl`)
  drives the same handlers as X11 input: palette open, typing a filter, close,
  Settings open, category navigation, close, pane focus forward and back — all
  assertions pass.
- About Millscale uses a defined `List → GitHub → License → Copy Info → Show
  transitive dependencies → Close` Tab order, a visible 2 px focus ring, arrow/
  page/home/end list movement, Ctrl+C row copy and Escape/close controls. Its
  event-path runs and six-theme captures are in
  `design/ui/implementation/about/`.

### Contrast

Measured WCAG 2.x relative-luminance ratios are enforced by
`theme::tests`:

- `TEXT`, `TEXT_DIM`, `ORANGE_TEXT`, `WARN` and every file-category colour reach
  at least **4.5:1** on window, pane, alternate-pane, elevated, hover, selected,
  selected-muted and orange-soft surfaces.
- `TEXT_FAINT` was raised from `#6e7885` to `#8b95a2` during this review. It is
  restricted to disabled controls and decorative/secondary text and now reaches
  at least **3:1** on every surface (previously as low as 2.46:1 on selected
  rows). Essential secondary text uses `TEXT_DIM` (>= 4.5:1).
- The orange focus ring/selection bar reaches at least **3:1** against every
  surface it is drawn on (non-text contrast, WCAG 1.4.11).
- Disabled controls are exempt from the text-contrast requirement but still use
  the raised faint colour so they remain legible.

### Scaling and motion

- Application-wide logical scaling from 100% to 250% covers typography, icons,
  geometry, controls, dialogs, thumbnails, rendering surfaces and hit testing.
  Evidence is recorded under `design/ui/implementation/session-09/`.
- Settings → Appearance also offers a text-scale setting independent of density.
- There are no flashing animations, no autoplay, and no time-limited
  interactions. Scrolling is user-initiated.

## Limitations, stated explicitly

- **No assistive-technology integration.** Millscale paints a custom X11 surface
  and does not expose an AT-SPI/D-Bus accessibility tree, accessible names/roles,
  or screen-reader text. It is visually accessible (contrast, focus, scaling,
  keyboard operation) but not usable with Orca or other screen readers today.
  Treating visual review as screen-reader support is explicitly not claimed.
  A future AT-SPI bridge would need to publish roles, names, states, selection
  and text-change events for the pane model and overlays.
- **Text input is keysym-based and Latin-oriented.** The editors accept ASCII and
  Latin-1 keysyms; IME/compose-based input for non-Latin scripts is not
  implemented. `Ctrl+A/C/X/V` work inside text fields, but there is no candidate
  window, dead-key composition or bidirectional text shaping.
- **No system high-contrast or reduced-motion preference integration.** Six
  semantic palettes are available (Graphite, Light, Midnight Commander Classic,
  Breeze-inspired Dark, Commander Classic and Nordic) and automated WCAG-AA
  semantic-pair tests cover all of them. Desktop forced-colours /
  `prefers-contrast` portal integration is untested; see
  `design/development/ACCEPTANCE-MATRIX.md` for the current evidence.
- **Colour is not the only signal** for selection and focus (bar, outline and
  text weight are also used), but file-type icons do rely on colour plus shape.
- The UI scale is clamped to 100–250%; values outside that range are rejected
  rather than silently producing unusable layouts.

## Evidence

| Item | Evidence |
|---|---|
| Contrast | `theme::tests::{essential_text_meets_wcag_aa_contrast, faint_text_meets_non_text_and_large_text_contrast, focus_and_selection_indicators_are_visible}` |
| Keyboard path | `design/development/evidence/keyboard-navigation.jsonl` (all steps `ok: true`) |
| Focus ring | `design/ui/implementation/session-09/accessibility-focus-ring.png` |
| About dialog keyboard/contrast | `design/ui/implementation/about/`, `design/ABOUT.md`, `theme::tests::logo_plate_keeps_the_approved_silver_mark_legible_on_every_theme` |
| Scaling | `scale-1.00.png` … `scale-2.50.png`, `scale-2.00-thumbs.png`, 250% physical-click hit test |
| User-facing statement | `docs/accessibility.md` |
