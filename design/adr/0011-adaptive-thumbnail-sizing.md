# ADR 0011 — Adaptive, per-pane thumbnail sizing in logical pixels

- Status: accepted (M2, Session 04); full UI HiDPI remains MS-203
- Date: 2026-11-28
- Related: ADR 0002 (native content), ADR 0004 (performance), MS-105, MS-108, MS-111, MS-203, R17
- Supersedes: none

## Context

Thumbnails currently use four hard-coded `ThumbSize` stops (Small 144×132,
Medium 184×170, Large 232×202, Extra-large 288×240 cells with image heights
84/112/140/166). The stop is persisted per tab, a per-pane four-stop slider exists,
and the content engine/cache already accept an arbitrary `(tw, th)` request and key
cache entries by it. But the zoom commands write the global `cfg.thumb_size` and
`apply_live_settings` overwrites every tab in every pane; there is no XXL preset,
no user-editable size, no continuous control, no Ctrl+wheel and no display-scale
factor. 4K and ultrawide users therefore cannot choose a useful size, and the
"adjustment" changes panes they did not touch.

The renderer and font stack do not implement automatic HiDPI/text scaling yet
(manual `text_scale` only). Thumbnail sizing must nevertheless stop treating a
logical pixel as a physical pixel, or MS-111 would have to be redesigned as soon as
MS-203 lands.

## Decision

1. **One logical thumbnail box per tab.** State is a width × height in
   device-independent logical pixels. The five presets (`small`, `medium`, `large`,
   `x-large`, `xx-large`) are configuration values expressed in logical pixels and
   are user-editable. The slider, Ctrl+wheel and keyboard commands change the active
   tab's box; other tabs and panes are untouched. The resulting box is persisted in
   the session, so the exact slider position survives restart without being
   quantised back to a preset.
2. **Nearest preset is a label, not state.** The UI shows the nearest preset name
   for orientation, but the stored value is the box. Reset selects the configured
   default preset. Clamping (minimum/maximum logical dimension) is validated on load
   and on interaction.
3. **Request physical pixels from the engine.** The decode request is
   `(round(logical_w × ui_scale), round(logical_h × ui_scale))`, clamped to the
   content worker's existing per-request bounds (8192 per side and 64 M output
   pixels at the time of writing) and to scheduler permits. Increasing size must
   request a larger native decode; it must never upscale the previous cached image.
   `ui_scale` comes from the X11 `RESOURCE_MANAGER` `Xft.dpi` resource (96 = 1.0)
   with an explicit user override; Wayland scale factors are wired in MS-203.
   `Xft.dpi` is read once per display change, not per frame.
4. **Cache identity already fits.** The disk cache key includes requested width and
   height plus source size/mtime/device/inode and frame percentage. No aliasing
   between sizes is introduced. Old-size entries remain valid until LRU/byte-budget
   eviction; they are not cleared globally on every zoom step.
5. **Typography and UI scale are independent.** Thumbnail box size is not derived
   from `text_scale` or row density, and changing either does not resize
   thumbnails. Thumbnail zoom does not change the UI font scale. A global UI-scale
   change may change the physical pixels requested for the same logical box, but it
   must not rewrite the stored logical thumbnail size.
6. **Budgets are unchanged.** Viewport plus bounded prefetch request limits, queue
   caps, cache byte budget, decoder worker limits and the aggregate memory ceiling
   (MS-108) remain in force. Larger cells mean fewer visible tiles, so the visible
   request count naturally drops; the scheduler's caps are still enforced
   explicitly. If a clamp prevents native-size display, the UI states the applied
   cap rather than silently showing an upscaled image.
7. **Gallery layout derives from the box.** Cell width/height add the existing
   label/padding allowances to the image box; scrollbar/paging/virtualisation math
   uses the derived cell. A size change invalidates gallery layout and requests for
   the active tab only.
8. **Interaction routing.** Ctrl+wheel over a pane zooms that pane; unmodified wheel
   scrolls. Keyboard zoom commands target the active pane/tab. The setting is
   discoverable in Settings, the palette and the pane slider; no surface keeps a
   second sizing model.

## Consequences

- High-DPI and large-monitor users can choose sizes beyond the old maximum, and the
  requested decode matches what is displayed instead of stretching a small image.
- Per-pane independence finally matches the pane model; a global "apply to all"
  effect is removed.
- Session size grows by one box per tab, requiring the versioned/tolerant session
  reader described in the reconciliation. Config gains editable presets and a
  scale override.
- XXL increases per-image decode cost and cache footprint. The performance
  contract must be re-measured at XXL across 1/2/4 panes; MS-111 acceptance is not
  met by asserting that caps still exist.
- A failed display-scale query falls back to 1.0 with a visible setting, not a
  silent guess.

## Alternatives rejected

- **Add a fifth enum value and keep four stops:** still cannot express user sizes,
  still quantises the slider, and would repeat the enum error for the next display.
- **Scale the rendered image in the renderer:** wastes memory on low-resolution
  decodes and produces blurry results; violates "request appropriately sized
  thumbnail from the native content engine".
- **Global zoom applied to every pane:** contradicts independent pane behaviour and
  destroys another pane's layout while the user zooms one.
- **Store only the preset index:** slider positions collapse to four values after
  restart.
- **Tie thumbnail scale to `text_scale`:** makes typography changes unexpectedly
  re-decode media and prevents independent tuning.
- **Use a UI toolkit scaling abstraction:** the project keeps its own renderer; a
  small logical→physical conversion with a documented source is sufficient.

## Verification

- Unit tests: logical→physical rounding at 1.0/1.25/1.5/2.0; clamps; nearest-preset
  labelling; session round-trip of an exact box; Ctrl+wheel dispatch zooms only the
  targeted pane while plain wheel scrolls.
- Request capture test: two panes at different sizes produce different `(tw, th)`
  values; the value matches the displayed logical box times scale; an oversized
  request is clamped and reported.
- Cache test: same source at two sizes produces distinct keys and entries; changing
  size does not invalidate unrelated entries.
- Reference-host measurements (cold/warm cache): gallery/scroll latency, visible
  request count, queue depth, cache bytes, application RSS and aggregate worker RSS
  at Small, Medium, XXL and a custom size, with 1/2/4 panes. Compare with the
  Session 02/03 baseline and record misses.
- `docs/configuration.md` and `docs/keyboard-shortcuts.md` reviewed against the
  implemented controls.
