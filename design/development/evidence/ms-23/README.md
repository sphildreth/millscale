# MS-23 desktop integration evidence (2026-12-09)

Environment: Fedora 45 host, release binary built by
`cargo build --locked --release --bin millscale`, headless Weston
(`--backend=headless-backend.so`) under `dbus-run-session`, temporary `HOME` and
`XDG_RUNTIME_DIR`. No operator files or real session were used.

## Cold handler launch

`millscale --backend wayland <fixture>` (two files) with a scripted
`wait 800; assert-entries 2; quit`:

- `cold-launch-script.log`: `AssertEntries(2)` → `ok:true, detail:"entries=2"`.
- Process exit 0.

## Single instance and forwarding

1. Start a primary instance with no path and `--exit-after 22`.
2. Wait until `gdbus introspect --session --dest org.millscale.Millscale
   --object-path /org/millscale/Millscale` succeeds (`service-owned=1`).
3. Run `millscale --backend wayland <fixture>` as a second process.

Observed:

- second process exit 0 in **5 ms**, no window and no output;
- primary script (`forwarding-primary-script.log`) asserted **2 entries** in the
  new active tab and exited 0;
- `forwarding-second-process.out` is empty.

## Metadata validation

- `desktop-file-validate contrib/millscale.desktop` → exit 0.
- `appstreamcli validate --no-net contrib/org.millscale.Millscale.metainfo.xml`
  → validation successful (one pedantic note).

## Limits not exercised here

No live Cinnamon Preferred Applications dialog, no Nemo-owned
`org.freedesktop.FileManager1` bus, no Wayland xdg-activation token round trip
and no installed RPM. Those are recorded as unverified in the acceptance
matrix rather than claimed.
