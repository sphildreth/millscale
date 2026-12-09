# MS-32 live AT-SPI probe record — 2026-12-09

Status: **environment-blocked**, not evidence of screen-reader support.

## Goal

Confirm that a running Millscale instance appears as an AT-SPI application and
exposes the AccessKit tree to a client (pyatspi/Orca).

## Environment

- Host: Fedora 45, user session with Cinnamon/Nemo already owning
  `org.freedesktop.FileManager1`.
- Tools present: `weston` (headless), `at-spi-bus-launcher`, `pyatspi`, `orca`.
- App: `target/release/millscale --backend wayland --exit-after N`, headless
  Weston socket, `MILLSCALE_NO_CONFIG=1`, socket-only run.

## Attempts and observations

1. `dbus-run-session` + private `at-spi-bus-launcher` with a temporary
   `XDG_RUNTIME_DIR`: the launcher created the socket in the real
   `/run/user/1000/at-spi`, not the temporary runtime; the app reported
   `A connection to the bus can't be made` and pyatspi aborted with
   `AT-SPI: Couldn't connect to accessibility bus`.
2. Private session bus with `AT_SPI_BUS_ADDRESS=unix:path=/run/user/1000/at-spi/bus_0`:
   the app's adapter logged `adapter created` and `update ... nodes`, but the
   AT-SPI registry root still listed the same 21–22 pre-existing applications
   and no Millscale entry.
3. Real user session bus with the same `AT_SPI_BUS_ADDRESS`: same adapter logs,
   still no Millscale entry; `pyatspi.Registry.getDesktop(0)` aborted with
   `ValueError: __len__() should return >= 0`.
4. `orca -l` under the headless Weston session failed with
   `Gdk-CRITICAL ... gdk_seat_get_keyboard: assertion 'GDK_IS_SEAT (seat)' failed`
   and produced no application list.

## Conclusion

The tree builder, bounded projection, adapter creation and update path are
covered by unit tests, but a live AT-SPI client has **not** observed Millscale.
Possible causes not yet isolated: the `nexaccess-unix` registration path, the
session/accessibility bus environment in a headless nested compositor, or the
local pyatspi/Orca versions. Do not claim Orca support from this record.

## Reproduction commands

```sh
# Real user session bus (adapt runtime/address to the host)
export XDG_RUNTIME_DIR=/run/user/1000
export AT_SPI_BUS_ADDRESS=unix:path=/run/user/1000/at-spi/bus_0
export NO_AT_BRIDGE=0
weston --backend=headless-backend.so --socket=ms-a11y --width=800 --height=600 &
WAYLAND_DISPLAY=ms-a11y MILLSCALE_NO_CONFIG=1 \
  target/release/millscale --backend wayland --exit-after 8 /tmp
# In another shell on the same bus:
python3 -c 'import pyatspi; d=pyatspi.Registry.getDesktop(0); print([a.name for a in d])'
orca -l
```
