# Refresh icon — before and after

The `Icon::Refresh` glyph was a single 252-degree arc with one small head; at
16 px it read as a crescent and did not communicate **Refresh**. It is now the
conventional two-arrow cycle: two 133-degree arcs with right-angle arrowheads,
180-degree rotationally symmetric. Because one `Icon::Refresh` glyph feeds every
surface, the three visible uses change together: the per-pane breadcrumb control
(16 px), the F-key strip (18 px) and command icons such as the command palette.

| File | State |
|---|---|
| [`refresh-glyph-comparison.png`](refresh-glyph-comparison.png) | Before (left) and after (right) at 8× nearest-neighbour enlargement of the 16 px control. |
| [`refresh-glyph-before.png`](refresh-glyph-before.png) | Before, clipped from the existing [`readme/millscale-main.png`](../readme/millscale-main.png) capture. |
| [`refresh-glyph-after.png`](refresh-glyph-after.png) | After, clipped from `refresh-app.png` below. |
| [`refresh-f5.png`](refresh-f5.png) | `F5 Refresh` in the F-key strip at 18 px (Linux Desktop profile), 4× nearest-neighbour. |
| [`refresh-app.png`](refresh-app.png) | Full app surface, 1600 × 1040: two panes, Graphite, sidebar hidden, Linux Desktop profile. |

The 8× and 4× images are nearest-neighbour enlargements of real captures; no
other retouching was applied.

## Reproduction

Reference host: Fedora 45, X.Org on `DISPLAY=:0`, DejaVu Sans. Build:
`cargo build --release --locked` on this working tree.

```bash
# Synthetic fixture only; no personal files or home paths.
mkdir -p /tmp/ms-refresh-fixtures/left/src /tmp/ms-refresh-fixtures/right
printf 'alpha\n' > /tmp/ms-refresh-fixtures/left/alpha.txt
printf 'beta\n' > /tmp/ms-refresh-fixtures/left/beta.md
printf 'fn main() {}\n' > /tmp/ms-refresh-fixtures/left/src/main.rs
printf 'gamma\n' > /tmp/ms-refresh-fixtures/right/gamma.txt

# Isolated config: sidebar hidden, Linux Desktop profile (F5 = Refresh).
mkdir -p /tmp/ms-refresh-config/millscale
printf 'sidebar = hidden\nkeyboard_profile = linux-desktop\ntheme = graphite\nfkey_strip = true\n' \
  > /tmp/ms-refresh-config/millscale/config

# Nested compositor on the X11 host.
DISPLAY=:0 weston --backend=x11 --width=1600 --height=1100 \
  --socket=wl-refresh --no-config &

XDG_CONFIG_HOME=/tmp/ms-refresh-config XDG_CACHE_HOME=/tmp/ms-refresh-cache \
  WAYLAND_DISPLAY=wl-refresh target/release/millscale --backend wayland \
  --left /tmp/ms-refresh-fixtures/left --right /tmp/ms-refresh-fixtures/right \
  --w 1600 --h 1040 --no-session

wid=$(wmctrl -l | awk '$0 ~ /Weston Compositor/ {print $1; exit}')
wmctrl -i -a "$wid"
import -display :0 -window "$wid" /tmp/ms-refresh-raw.png
# The app surface starts at y=47 inside the nested Weston window; crop it out.
convert /tmp/ms-refresh-raw.png -crop 1600x1040+0+47 +repage refresh-app.png
```

The before crop is from the previous release capture
`design/ui/implementation/readme/millscale-main.png`; only the 16 px glyph area
was clipped.

## Verification

```bash
cargo test --locked -p millscale --bin millscale icons::tests::refresh
cargo test --locked -p millscale --bin millscale
```

The first command ran the glyph contract test (two separated arcs on the ring
and both heads extending past it); the second ran the full binary suite. Results
are recorded in the acceptance-matrix row `UI-REFRESH`.
