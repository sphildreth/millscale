# Accessibility

Millscale is operated primarily from the keyboard, scales from 100% to 250%, and
keeps focus and selection visible. This page states both what is supported and
what is not.

## Keyboard and focus

- `Ctrl+K` opens the command palette: every command is reachable there, with its
  shortcut and disabled reason. The F10 menu and context menu expose the same
  commands.
- `Tab`/`Shift+Tab` move focus between panes; arrows move within a listing or a
  dialog; `Enter` activates; `Escape` cancels the current overlay or edit.
  Overlays never trap focus.
- The active pane, selected row, focused settings row and focused input are drawn
  with an orange indicator plus background/shape changes, not colour alone.
- Text fields support `Ctrl+A`, `Ctrl+C`, `Ctrl+X` and `Ctrl+V`.

## Contrast and scaling

- Essential text meets WCAG AA contrast (at least 4.5:1) on every surface.
  Secondary/decorative and disabled text meets at least 3:1; focus indicators and
  selection bars meet the 3:1 non-text target.
- Settings → Appearance offers 100%–250% display scale (or **Auto** from
  `Xft.dpi`) and a separate text scale. Typography, icons, controls, dialogs,
  hit testing and thumbnails scale together. See
  [Display scaling](getting-started.md#display-scaling).
- There are no flashing animations or time-limited interactions.

## Not supported yet

- **Screen readers / assistive technology:** Millscale paints its own surface and
  does not publish an AT-SPI accessibility tree. Orca and similar tools cannot
  read the interface. Visual accessibility is not the same as screen-reader
  support.
- **IME and complex text input:** text fields accept Latin keysyms; candidate
  windows, dead-key composition and bidirectional text are not implemented.
- **Theme/high-contrast:** seven semantic themes are available (see
  [themes.md](themes.md)); automated WCAG-AA semantic-pair contrast checks pass
  for all palettes. A High Contrast palette is selected automatically when
  `GTK_THEME` reports `HighContrast` (or `MILLSCALE_HIGH_CONTRAST` is set), and
  can be forced with `contrast = high`. Reduced-motion is satisfied by the
  absence of animations; desktop forced-colours beyond the GTK theme name is
  still untested.

These limitations are tracked in `design/ACCESSIBILITY.md`; they are not silently
treated as complete.
