# MS-32 live AT-SPI probe record — 2026-12-09

Status: **verified** with a live AT-SPI client (`pyatspi`). Orca itself was not
launched; pyatspi uses the same AT-SPI2 bus/object model.

## Environment

- Host: Fedora 45, Cinnamon user session.
- Tools: `weston` headless, `at-spi-bus-launcher`, `pyatspi` 2.58, `orca`.
- App: `target/release/millscale --backend wayland --exit-after 9 /tmp`,
  headless Weston socket, `MILLSCALE_NO_CONFIG=1`, `NO_AT_BRIDGE=0`.
- Bus: `AT_SPI_BUS_ADDRESS=unix:path=/run/user/1000/at-spi/bus_0`.

## Why earlier attempts saw no application

The host's Cinnamon session does not provide a GNOME-style
`org.gnome.desktop.interface toolkit-accessibility` toggle that updates
`org.a11y.Status.IsEnabled`; `gsettings` alone left the property false. AccessKit
only connects to the accessibility bus after `org.a11y.Status.IsEnabled` is
true, so the adapter reported no bus and the app never registered.

Enabling the property directly fixed it:

```sh
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
  --method org.freedesktop.DBus.Properties.Set \
  org.a11y.Status IsEnabled "<true>"
```

After the probe it was restored to false.

## Observed tree (pyatspi)

```text
APP millscale APPLICATION
  FRAME name='Millscale'
    LIST name='Sidebar'
      LIST_ITEM name='Home'
      ...
      LIST_ITEM name='Trash'
    LIST name='Pane: /tmp' children=256
      LIST_ITEM name='0FMp0H' sel=True actions=['click']
      LIST_ITEM name='0HWt9T' sel=False actions=['click']
      ... (256 published rows, bounded)
```

A second pane (`/tmp/ms-a11y-.../home`) was also present with its own rows. The
selected row is reported; row actions are exposed as `click`. Unit tests cover
the same projection for dialogs/status and the Focus/Click channel.

## Reproduction

```sh
export XDG_RUNTIME_DIR=/run/user/1000
export AT_SPI_BUS_ADDRESS=unix:path=/run/user/1000/at-spi/bus_0
export NO_AT_BRIDGE=0
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
  --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled "<true>"
weston --backend=headless-backend.so --socket=ms-a11y --width=800 --height=600 &
WAYLAND_DISPLAY=ms-a11y MILLSCALE_NO_CONFIG=1 \
  target/release/millscale --backend wayland --exit-after 9 /tmp &
sleep 3
python3 - <<'PY'
import pyatspi
d = pyatspi.Registry.getDesktop(0)
for a in d:
    if (a.name or '') == 'millscale':
        print(a.name, a.getRole().name)
PY
# restore org.a11y.Status IsEnabled to false afterwards
```

## Limits

- Orca itself was not run end-to-end; pyatspi is a direct AT-SPI client.
- Only the visible window is published (<=256 rows/pane by design).
- The `Focus`/`Click` action channel is unit-tested and `click` is exposed live;
  a full screen-reader activation workflow (dialog focus, text changes) remains
  unverified.
