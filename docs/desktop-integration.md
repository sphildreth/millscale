# Desktop integration and the default file manager

Millscale registers itself for `inode/directory`, `x-scheme-handler/file` and
the accepted file-manager URI schemes. This page covers choosing it as the
desktop file manager, the launch contract, virtual and Trash locations, D-Bus
activation, the single running instance and the known limits.

## Choose Millscale as the File Manager

On Cinnamon: **System Settings → Preferred Applications → File Manager** and
pick **Millscale**. GNOME, KDE and most other desktops use the same
`inode/directory` association.

From a terminal, the equivalent is:

```bash
xdg-mime default millscale.desktop inode/directory
xdg-mime query default inode/directory    # prints millscale.desktop
```

Preferred Applications changes only the `inode/directory` association. The
desktop entry also registers the file-manager URI schemes; to make Millscale
the default for a scheme as well, set it explicitly for that scheme:

```bash
for scheme in trash recent computer network smb sftp dav davs ftp mtp gphoto2; do
  xdg-mime default millscale.desktop "x-scheme-handler/$scheme"
done
```

Each association can be changed back with the same command and another desktop
file. The package does not rewrite these user defaults.

### Cinnamon desktop icons and `nemo-desktop`

Cinnamon draws its desktop icons and desktop context menu through the
`nemo-desktop` process. That is a separate Cinnamon component from the
`inode/directory` file-manager association and from the optional FileManager1
switch:

- **Preferred Applications** changes what Cinnamon, `xdg-open`, GIO and most
  applications use to open folders. It does not replace the desktop-icon
  process.
- **While `nemo-desktop` is running**, the desktop icons (Home, Trash, Computer,
  mounted volumes) and their context menu remain Cinnamon/Nemo-owned. A
  double-click on those desktop icons can open Nemo even when Millscale is the
  Preferred Applications file manager. Millscale does not claim to be Cinnamon's
  desktop shell or window manager.
- **To disable desktop icons**, open **Cinnamon Settings → Desktop** and turn
  off desktop icons (or choose the no-icon desktop layout). This removes the
  `nemo-desktop` icon surface; it does not remove the Nemo package. With the
  icon surface off, Millscale is the file-manager window path for Preferred
  Applications, `xdg-open`, panel/Places shortcuts and the optional
  `org.freedesktop.FileManager1` service.
- **To keep desktop icons**, leave `nemo-desktop` running. Millscale and the
  Cinnamon desktop can coexist; only the folder-opening association (and, when
  explicitly enabled by the user, FileManager1) changes.

The package never stops, masks or removes `nemo-desktop` or the Nemo package.
Those are user choices in Cinnamon Settings and the distribution package
manager.

Opening a folder from a panel or menu shortcut, another application, GIO,
`xdg-open` or the XDG portal now reaches Millscale:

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
millscale trash://                        # open the browseable Trash tab
millscale recent://                       # recent files
millscale computer://                     # mounts and removable/MTP devices
millscale network://                      # mounted network locations
millscale smb://server/share              # mount/connect through GVFS, then open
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

The accepted file-manager schemes are `trash:`, `recent://`, `computer://`,
`network://`, and the GVFS remote locations `smb://`, `sftp://`, `dav://`,
`davs://`, `ftp://`, `mtp://` and `gphoto2://`. The remote schemes must not
contain an embedded password (`user:password@host`); a rejected password is not
echoed. `http://`, `https://`, `javascript:`, `data:` and every other scheme are
rejected with exit code 2. A remote launch is an explicit request: Millscale asks
GVFS/the device stack to mount it on a worker, shows a connecting tab while it
waits, and opens the resulting local GVFS directory in an ephemeral tab. No
location is mounted or probed at startup. The installed desktop entry registers
these schemes as `x-scheme-handler` handlers; a user can still override a scheme
association with normal desktop tools.

### Virtual locations and the Trash tab

`recent://`, `computer://`, `network://` and `trash://` open as typed virtual
tabs, not synthetic local directories. They share sorting, filtering, selection,
Quick Look and Properties:

- **Recent** reads the bounded XBEL recent-files list (1 MiB input; up to 1,000
  entries in the tab, while the sidebar keeps its ten-entry shortcut list).
  Enter reveals a recent file in its parent; a missing target is reported.
- **Computer** lists local mounts and removable/MTP devices from the mount table
  and device stack on the auxiliary worker. Enter opens a mounted row; the
  Mount/Unmount/Eject commands act on the selected device row. Fixed mounts are
  shown without fabricated device handles.
- **Network** lists already-mounted network locations and offers **Connect to
  Server…**. It does not scan the network; discovery remains the explicit
  `Discover network shares` command.
- **Trash** shows original location, deletion date, size and type. Enter or
  **Restore from Trash** restores the selected entry (or selection) to its
  original location; **Restore Trash item to…** chooses another destination;
  **Delete permanently** and **Empty Trash** are explicit commands. ADR-0014's
  **Confirm operations** setting still controls whether the extra confirmation
  dialog is shown; when shown, it states that the action cannot be undone.
  **Empty Trash** keeps its documented scope: it clears the home Trash, while
  mounted Trash entries are deleted individually. Quick Look/Properties read the
  trashed file through the worker; generic rename/copy/move/archive operations
  are disabled on virtual rows.

Virtual tabs are not written to the saved session or workspaces. Handler-launched
tabs remain ephemeral under ADR-0027, and reopening a virtual location reads its
current state rather than restoring a cached listing.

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
through `_NET_ACTIVE_WINDOW`. On Wayland, when the launcher supplies a startup
or activation token (from `Launch.startup_id` or `XDG_ACTIVATION_TOKEN`) and the
compositor advertises `xdg-activation-v1`, Millscale submits that token for its
window surface. Without the protocol or a token it degrades to a no-op and the
compositor still decides focus; the launch still opens the requested tab.

## Deploying across workstations

Build one RPM with `scripts/repro-rpm.sh`, then install that artifact directly on
each Fedora 45 workstation or serve it from a signed self-hosted DNF repository
built with `scripts/make-dnf-repo.sh`. The build, signing, repository-file and
verification commands are in
[`installation.md`](installation.md#deploying-to-multiple-fedora-45-workstations).
Public COPR/PPA/Flathub publication and public signed channels remain
maintainer-only release actions; nothing in the package scripts publishes them.

The package installs the desktop entry, icons and the own-name
`org.millscale.Millscale.service` activation file. It does **not** change any
user's Preferred Applications, FileManager1 ownership, Nemo service mask or
Cinnamon desktop-icon setting. Those are per-user choices:

1. Install the RPM and verify the payload with
   `scripts/verify-fedora-cinnamon.sh` from a source checkout.
2. As each user, select Millscale in **Preferred Applications** and optionally
   run `millscale --install-filemanager1` (reversible with
   `--uninstall-filemanager1`).
3. Decide whether to keep Cinnamon desktop icons (`nemo-desktop`) or disable
   them in **Cinnamon Settings → Desktop**.
4. Run the manual checklist in
   [`design/development/FEDORA-45-CINNAMON-CHECKLIST.md`](../design/development/FEDORA-45-CINNAMON-CHECKLIST.md)
   on each image or representative workstation, including the live hardware,
   keyring, `pkexec`, notification, drag and IME rows.

## Verification

```bash
desktop-file-validate contrib/millscale.desktop
appstreamcli validate --no-net contrib/org.millscale.Millscale.metainfo.xml
xdg-mime query default inode/directory
gio open /tmp
millscale recent://
millscale computer://
millscale network://
millscale trash://
```

The desktop-integration script builds the headless binary unless
`MILLSCALE_BIN` is set, then runs the private-bus tests: the FileManager1
methods, cold activation of both names, the idle-worker check, normal
single-instance CLI forwarding, FileManager1 forwarding and the `DoNotQueue`
conflict path:

```bash
bash scripts/test-desktop-integration.sh
MILLSCALE_BIN=/usr/bin/millscale bash scripts/test-desktop-integration.sh
```

On a Fedora 45 workstation with the RPM installed, the broader non-destructive
check validates the payload, metadata, private-bus contracts and virtual-URI
launch smoke checks under isolated XDG roots:

```bash
bash scripts/verify-fedora-cinnamon.sh
```

That script needs a graphical session for the four virtual-URI launches. The
live hardware, keyring, PolicyKit, notification, drag and IME checks are in
[`FEDORA-45-CINNAMON-CHECKLIST.md`](../design/development/FEDORA-45-CINNAMON-CHECKLIST.md).

## Limits

- Millscale is not Cinnamon's desktop-icon or panel window manager. Replacing
  Nemo in Preferred Applications changes the `inode/directory` association (and
  the registered file-manager schemes; FileManager1 once the per-user switch is
  enabled), while Cinnamon's desktop icons remain managed by `nemo-desktop` and
  can still open Nemo. Keep `nemo-desktop` for icons, or turn desktop icons off
  in **Cinnamon Settings → Desktop**; see the section above.
- Live GVFS/keyring prompts, per-mount Trash, physical MTP devices and the
  Cinnamon Places click-through remain manual Fedora 45 qualification checks.
- The accessibility tree and IME/bidi support are separate backlog work.
- Publishing, signing and uploading packages remain maintainer release actions.
