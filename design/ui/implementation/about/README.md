# About Millscale — verification captures

Real captures of the About dialog from the release binary built on the
2026-11-30 working tree based on `4a7efdf2bb61` (see [`design/ABOUT.md`](../../../ABOUT.md)
for the implementation contract). No mockups, retouching or personal files.

## Capture set

| File | State |
|---|---|
| [`about-graphite.png`](about-graphite.png) | Graphite, default direct view |
| [`about-light.png`](about-light.png) | Light, default direct view |
| [`about-midnight-commander.png`](about-midnight-commander.png) | Midnight Commander Classic, default direct view |
| [`about-breeze-dark.png`](about-breeze-dark.png) | Breeze-inspired Dark, default direct view |
| [`about-commander-classic.png`](about-commander-classic.png) | Commander Classic, default direct view |
| [`about-nordic.png`](about-nordic.png) | Nordic, default direct view |
| [`about-transitive.png`](about-transitive.png) | Graphite, **Show transitive dependencies** enabled; scroll position shows both `hashbrown` 0.15.5 and 0.17.2 |

The direct view reports 21 third-party runtime crates; the resolved view reports
112. The screenshots use the generated metadata validated by
`scripts/generate-about-deps.sh --check`.

| File | State |
|---|---|
| [`about-copy-info.png`](about-copy-info.png) | Copy Info succeeded; footer confirmation visible |
| [`about-scale-1.25.png`](about-scale-1.25.png) | 1200 × 800 physical, `--ui-scale 1.25` |
| [`about-scale-1.5.png`](about-scale-1.5.png) | 900 × 600 physical, `--ui-scale 1.5`; Tiny tier keeps license/copyright in the footer and one scrollable row |
| [`about-scale-2.0.png`](about-scale-2.0.png) | 900 × 600 physical, `--ui-scale 2.0`; Ultra tier keeps one scrollable row, compact identity and footer license/copyright |
| [`about-wayland.png`](about-wayland.png) | Native Wayland (xdg-shell/wl_shm) under nested Weston 15.0.1, no XWayland |

## Environment

- Fedora 45, X.Org 21.1.26 on `DISPLAY=:0`, DejaVu Sans host font.
- Weston 15.0.1, `weston --backend=x11 --width=1600 --height=1000`, compositor
  socket `wayland-ms-about`; the application ran with `--backend wayland`.
- X11 captures are 1600 × 1000 at `--ui-scale 1` unless stated. All captures use
  the synthetic fixtures below with `sidebar = hidden`, so no home path,
  machine-specific device label or personal file is visible.

## Synthetic fixtures

```bash
mkdir -p /tmp/ms-about-fixtures/project/{src,assets,tests} \
         /tmp/ms-about-fixtures/docs
printf '# Millscale About fixture\n\nSynthetic files only.\n' \
  > /tmp/ms-about-fixtures/project/README.md
printf 'notes\n' > /tmp/ms-about-fixtures/project/notes.txt
printf 'fn main() {}\n' > /tmp/ms-about-fixtures/project/src/main.rs
printf 'fixture\n' > /tmp/ms-about-fixtures/project/assets/mark.txt
printf 'test\n' > /tmp/ms-about-fixtures/project/tests/smoke.txt
printf '# User guide fixture\n' > /tmp/ms-about-fixtures/docs/guide.md
printf 'keyboard\n' > /tmp/ms-about-fixtures/docs/shortcuts.md
```

## Reproduction

X11 theme capture (substitute `theme` and the output name):

```bash
theme=graphite
cfg=/tmp/ms-about-capture-$theme
rm -rf "$cfg" && mkdir -p "$cfg/millscale"
printf 'version = 3\ntheme = %s\nsidebar = hidden\n' "$theme" > "$cfg/millscale/config"

XDG_CONFIG_HOME="$cfg" XDG_CACHE_HOME=/tmp/ms-about-cache \
  MILLSCALE_NO_SESSION_RESTORE=1 DISPLAY=:0 \
  target/release/millscale \
  --left /tmp/ms-about-fixtures/project \
  --right /tmp/ms-about-fixtures/docs \
  --overlay about --w 1600 --h 1000 --ui-scale 1 --exit-after 9 &

sleep 3
wid=$(wmctrl -l | awk '$NF == "Millscale" {print $1; exit}')
import -display :0 -window "$wid" design/ui/implementation/about/about-graphite.png
```

Transitive view is produced with a script that focuses the toggle by keyboard
(`Tab` ×4, `Space`) and pages down:

```bash
cat >/tmp/about-transitive.txt <<'SCRIPT'
wait 1200
key tab
key tab
key tab
key tab
key space
wait 300
key next
wait 100
key next
wait 100
key next
wait 100
key next
wait 100
key next
wait 100
key next
wait 100
key next
wait 6000
quit
SCRIPT

target/release/millscale … --overlay about \
  --script /tmp/about-transitive.txt --exit-after 20
```

Wayland (restart Weston before each capture; a stale compositor can capture an
empty frame):

```bash
mkdir -p /tmp/ms-weston
XDG_RUNTIME_DIR=/run/user/1000 DISPLAY=:0 \
  weston --backend=x11 --width=1600 --height=1000 \
  --socket=wayland-ms-about --no-config &

XDG_CONFIG_HOME=/tmp/ms-about-wayland XDG_CACHE_HOME=/tmp/ms-about-cache \
  MILLSCALE_NO_SESSION_RESTORE=1 WAYLAND_DISPLAY=wayland-ms-about \
  XDG_RUNTIME_DIR=/run/user/1000 target/release/millscale --backend wayland \
  --left /tmp/ms-about-fixtures/project --right /tmp/ms-about-fixtures/docs \
  --overlay about --w 1600 --h 1000 --ui-scale 1 --exit-after 15 &

sleep 4
wid=$(wmctrl -l | awk '$0 ~ /Weston Compositor/ {print $1; exit}')
import -display :0 -window "$wid" design/ui/implementation/about/about-wayland.png
```

## Verification limitations

- The nested Weston seat did not give the app keyboard focus, so an external
  `wl-paste` probe of Copy Info waited for a selection and was stopped. Copy Info
  and crate-row clipboard output were verified on X11 with `xclip`; both use the
  same `Window::set_clipboard` abstraction.
- Native Wayland pointer clicks inside About were not independently injected.
  The dialog's Wayland rendering and keyboard lifecycle were exercised with the
  scripted harness.
- The theme cannot be switched while About is open: Settings is an exclusive
  overlay. Each capture starts with a persisted theme.
- Forced-colours/high-contrast desktop integration is not implemented; the six
  palettes pass the automated semantic contrast tests.
