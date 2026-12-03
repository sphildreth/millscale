# Themes

Millscale ships six semantic palettes. A theme changes colours only; layout,
typography and icon geometry are identical.

| Theme | Config value | Character |
|---|---|---|
| Graphite | `graphite` | Default dark blue-grey surfaces with the orange accent |
| Light | `light` | White/light surfaces, dark text, orange accent |
| Midnight Commander Classic | `midnight-commander` | Deep blue panels, cyan focus, yellow accent |
| Breeze-inspired Dark | `breeze-dark` | Neutral dark surfaces with a blue accent |
| Commander Classic | `commander-classic` | Black/charcoal panels with a cyan/yellow commander accent |
| Nordic | `nordic` | Nord-style blue-grey surfaces with a cool cyan accent |

## Switching

Open **Settings → Appearance → Theme** and use Left/Right. The palette applies
immediately to the whole window and is saved to `config` as `theme = <value>`;
the same value is used on the next launch. Invalid values are ignored with a
warning and Graphite is used.

```ini
version = 3
theme = nordic
```

The theme is a semantic palette: renamed/brand surfaces, selection states,
semantic status colours and file-type colours all switch together. Text colour
is mapped before antialiasing, so no default-palette fringes remain. Images and
thumbnails keep their own colours, with transparent image regions composited
live over the active theme surface. Both the main-window toolbar and the About
dialog render a mapped `LOGO_PLATE` behind the silver primary mark so the logo
stays legible on Light as well as the dark themes.

## Contrast and accessibility

Selection, focus, warning, error and success states have dedicated palette
entries. An automated WCAG-AA check covers body/dim/accent/category text on all
semantic surfaces, faint/disabled text, focus indicators and selected text for
all six themes. Desktop high-contrast/forced-colours integration is not
implemented or tested; see `design/ACCESSIBILITY.md`.
