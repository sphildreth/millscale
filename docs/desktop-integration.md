# Desktop integration and the default file manager

Millscale registers itself for `inode/directory` and `x-scheme-handler/file`.
This page covers choosing it as the desktop file manager, what a launch
does, how the single running instance is reused, and the known limits.

## Choose Millscale as the File Manager

On Cinnamon: **System Settings → Preferred Applications → File Manager** and
pick **Millscale**. GNOME, KDE and most other desktops use the same
`inode/directory` association.

From a terminal, the equivalent is:

```bash
xdg-mime default millscale.desktop inode/directory
xdg-mime query default inode/directory    # prints millscale.desktop
```

Opening a folder from the desktop, GIO, `xdg-open` or the XDG portal now reaches
Millscale:

```bash
gio open /path/to/folder
xdg-open /path/to/folder
```

If Millscale was installed from a local package, make sure the desktop entry is
visible to the session:

```bash
update-desktop-database ~/.local/share/applications 2>/dev/null || true
```

## Launch contract

```bash
millscale /path/to/folder                 # open the folder
millscale file:///path/to/folder          # same, URI form
millscale /path/to/file.txt               # open its parent and select it
millscale --select /path/to/file.txt      # explicit reveal
millscale trash://                        # open the Trash overlay
millscale /one /two                       # open one tab per target
millscale --new-window /path              # new process and window
millscale --new-tab /path                 # reuse the running instance (default)
millscale -- /path/starting/with-a-dash   # end option parsing
```

Multiple positional targets open the first in the active tab and each further
target as an additional tab. `file://` URIs must be local (`file:///...` or
`file://localhost/...`); a remote authority, an unsupported scheme or a missing
path exits 2 with a message. Unknown options are errors instead of being
silently ignored.

## Session behaviour

A launch that came from the desktop or `xdg-open` is a **handler launch**:

- it never restores the saved session;
- it never saves a session;
- if a Millscale instance is already running, the request is forwarded to it and
  the new process exits 0 without opening a window.

The running instance opens a forwarded target in a new **ephemeral** tab. That
tab is visible and usable, but it is not written to the saved session, so an
external "open folder" cannot overwrite the layout you saved. Closing the window
discards ephemeral tabs.

A plain `millscale` launch keeps the normal behaviour: it restores the saved
session and saves changes on exit. A plain launch may own the desktop service so
later external opens reach it.

## Single instance and FileManager1

The first eligible process owns the session-bus name
`org.millscale.Millscale`. It needs a session bus (`DBUS_SESSION_BUS_ADDRESS`);
without one, each launch is an independent process.

The packages install `org.millscale.Millscale.service`, which starts
`millscale --service` on demand. This mode owns the session-bus names without
opening a window or starting decoder workers. The first desktop request creates
the window with handler semantics (no saved-session restore or save, ephemeral
tabs); the service exits when that window closes and D-Bus can activate it again
on the next request. A handler launch therefore no longer requires a Millscale
window to be open beforehand.

The process also tries to own `org.freedesktop.FileManager1` and serve:

- `ShowFolders(uris, startup_id)`;
- `ShowItems(uris, startup_id)`;
- `ShowItemProperties(uris, startup_id)`.

The name is claimed only when it is free (`DoNotQueue`). On the Fedora reference
host Nemo installs `nemo.FileManager1.service`, so Nemo can keep answering
"Show in folder" even after Millscale is the `inode/directory` handler. Millscale
reports that conflict instead of replacing another provider.

The packages deliberately do not install a system-wide service file named
`org.freedesktop.FileManager1`. To make Millscale the user's FileManager1
provider, run the explicit per-user helper:

```bash
millscale --install-filemanager1
# reverse it with:
millscale --uninstall-filemanager1
```

The helper writes `org.millscale.FileManager1.service` under
`~/.local/share/dbus-1/services/` (or `$XDG_DATA_HOME/dbus-1/services/`), with
`Name=org.freedesktop.FileManager1` and an absolute `Exec=` path to Millscale
followed by `--service`. It also masks `nemo.FileManager1.service` in the same
user directory by linking it to `/dev/null`. It records what it created, refuses
to overwrite a different service file or mask, removes only its own files on
uninstall, and never modifies system directories or the default File Manager
setting. No package scriptlet runs it.

The equivalent manual setup is a user service file containing:

```ini
[D-BUS Service]
Name=org.freedesktop.FileManager1
Exec=/usr/bin/millscale --service
```

and a user-level `/dev/null` mask for `nemo.FileManager1.service`. If Nemo is
already running and owns the name, it keeps it until it exits; sign out and back
in (or quit Nemo) after enabling the switch to make the change effective. The
helper does not change the Preferred Applications choice; select Millscale
separately.

`contrib/millscale.desktop` keeps `Exec=millscale %U` and does not set
`DBusActivatable=true`: the `org.freedesktop.Application` interface is not
implemented. The service files provide on-demand name activation, not a second
desktop launch path.

On X11, a forwarded request asks the window manager to activate the window
through `_NET_ACTIVE_WINDOW`. On Wayland a client cannot raise itself without
compositor cooperation; the compositor decides focus, and the launch still opens
the requested tab.

## Verification

```bash
desktop-file-validate contrib/millscale.desktop
appstreamcli validate --no-net contrib/org.millscale.Millscale.metainfo.xml
xdg-mime query default inode/directory
gio open /tmp
```

The desktop-integration script builds the headless binary and runs the
private-bus tests, including cold activation of both names, `ShowItems` and
`ShowItemProperties`, the idle-worker check, forwarding and the FileManager1
conflict path:

```bash
bash scripts/test-desktop-integration.sh
```

## Limits

- No `computer://`, `recent://`, `network://` or cloud URI model yet; mount the
  location and open its path.
- `trash://` opens the existing Trash overlay, not a browseable Trash directory
  model.
- Millscale is not Cinnamon's desktop-icon or panel window manager; only the
  `inode/directory` association changes.
- The accessibility tree and IME/bidi support are separate backlog work.
- Publishing, signing and uploading packages remain maintainer release actions.
