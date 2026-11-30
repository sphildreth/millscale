# Wayland fractional scaling — 1.75 and 2.50 (2026-11-29)

Headless Sway 1.12 (wlroots 0.20.2), 1600x1000 output at integer scale 1,
Millscale release binary at `2f7e16e`, `--ui-scale 1.75` and `2.50`.

The app window remains exactly 1600x1000 physical (Sway tree), while the
renderer lays out at the requested logical scale through `wp_viewporter`
destinations. Screenshots show the complete two-pane interface, toolbar,
sidebar, tabs, columns, status bar and F-key strip at both factors; content is
clipped only where the logical width is narrower (expected at 2.5× on a
1600 px output), not cropped by buffer/surface mismatch.

Evidence:
- `wayland-scaling/ui-scale-1.75.png`
- `wayland-scaling/ui-scale-2.50.png`

Combined with the earlier 1.25, 1.50 and 2.00 captures, all six requested
factors are covered on Wayland through user-configured fractional scaling and
viewporter. Compositor-provided `wp_fractional_scale_v1` remains unavailable in
the test compositor; integer output scale 1/2 was verified separately.
