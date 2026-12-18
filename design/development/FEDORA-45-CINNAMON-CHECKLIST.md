# Fedora 45 Cinnamon qualification checklist

This is the human checklist for the remaining live-desktop and hardware paths
recorded as **IMPLEMENTED BUT UNVERIFIED** in
[`ACCEPTANCE-MATRIX.md`](ACCEPTANCE-MATRIX.md). Run it on a Fedora 45 Cinnamon
workstation after installing the current RPM. Keep the fixtures under
`$TMPDIR` or another disposable directory; do not use real personal files,
Trash contents, credentials or SSH/SMB shares for destructive checks.

## Host record

| Field | Value |
|---|---|
| Date and tester | |
| Fedora (`/etc/os-release`) | |
| Cinnamon version and session (X11 / Wayland) | |
| Kernel | |
| Package (`rpm -q millscale`) and RPM SHA-256 | |
| Source commit | |
| Log directory | |

## Automated preflight (run from the source checkout)

Prerequisites: `cargo`/`rust`, `dbus-run-session`, `desktop-file-validate`,
`appstreamcli`, `findutils`, `rpm` and `util-linux`. For a headless run of the
last script use `xvfb-run -a` (`xorg-x11-server-Xvfb`, `xauth`). Minimal
containers often set `tsflags=nodocs`; install the RPM with
`dnf --setopt=tsflags= install <rpm>` there so the man page is present.

```bash
python3 scripts/do-precheck.py
bash scripts/test-desktop-integration.sh
bash scripts/check-packaging-rpm.sh
MILLSCALE_BIN=/usr/bin/millscale bash scripts/test-desktop-integration.sh
bash scripts/verify-fedora-cinnamon.sh
```

Expected: `do-precheck` reports 11/11, the private-bus suite reports 6 passed,
the packaging check reports `check-packaging-rpm: PASS`, and
`verify-fedora-cinnamon.sh` ends with `verify-fedora-cinnamon: PASS`. The last
script needs a graphical session for the four virtual-URI smoke launches; it
prints `SKIP` for those when `DISPLAY` and `WAYLAND_DISPLAY` are both unset.
`check-packaging-rpm.sh` may be run in a disposable Fedora container instead of
the workstation; record which route was used.

## 1. Preferred Applications and folder opening

- [ ] Open **System Settings → Preferred Applications → File Manager** and
      select **Millscale**.
- [ ] `xdg-mime query default inode/directory` prints `millscale.desktop`.
- [ ] `gio open /tmp` and `xdg-open /tmp` both open Millscale, not Nemo.
- [ ] A panel/Places shortcut that opens a folder reaches Millscale.
- [ ] Close Millscale and open a folder from a panel/Places shortcut again;
      the cold handler launch opens one Millscale window and no Nemo window.
- [ ] With `nemo-desktop` running, double-click the desktop Home and Trash
      icons. Record that they remain Cinnamon/Nemo-owned and can open Nemo.
- [ ] In **Cinnamon Settings → Desktop**, turn desktop icons off and confirm
      the `nemo-desktop` icon surface is gone while Millscale still opens from
      Preferred Applications and `xdg-open`. Turn icons back on if desired.
- [ ] Desktop entry search and the application menu show the Millscale icon,
      name and New Window/New Tab actions.

## 2. D-Bus activation, FileManager1 and single instance

- [ ] With Millscale already running, run `millscale /tmp` in a terminal. It
      exits quickly and the running window raises/navigates; no second window
      appears.
- [ ] Close every Millscale window. Run
      `millscale --install-filemanager1`. Verify the created helper files under
      `${XDG_DATA_HOME:-$HOME/.local/share}/dbus-1/services/`:
      `org.millscale.FileManager1.service` and the
      `nemo.FileManager1.service` → `/dev/null` mask.
- [ ] In a browser, use **Show in Folder** on a download while Millscale is
      closed. A Millscale window is activated through D-Bus and shows the
      download. Repeat while Millscale is already open; the existing window is
      reused and raised.
- [ ] Confirm no Nemo window opened for either check.
- [ ] Repeat from an Electron application if available (its menu may call
      FileManager1 differently from a browser).
- [ ] Close the Millscale window opened from D-Bus; confirm the service process
      exits and the next Show in Folder activates a fresh one.
- [ ] Run `millscale --uninstall-filemanager1` and confirm it removes only the
      helper files it created. Reinstall the helper if the workstation should
      keep this behaviour.
- [ ] Run `millscale --install-filemanager1` a second time. It must be
      idempotent and keep the existing helper files unchanged.
- [ ] With a mock/non-Millscale owner of `org.freedesktop.FileManager1` present
      (development check only), Millscale reports the name conflict and does not
      steal the name. The private-bus test already covers this automatically.

## 3. Virtual locations and the Trash tab

- [ ] `millscale recent://` opens a Recent tab; entries show the file and a
      path/detail. Enter reveals a file in its parent and **Open externally**
      opens it. Missing recent targets are reported, not crash.
- [ ] `millscale computer://` lists local mounts and removable/MTP devices.
      A mounted row opens; mount, unmount and eject work on the selected device
      row. Fixed mounts do not offer fabricated device actions.
- [ ] `millscale network://` shows mounted network locations and
      **Connect to Server…**. It does not scan the network.
- [ ] `millscale trash://` and the sidebar Trash item open a browseable tab with
      name, original location, deletion date, size and type.
- [ ] Create a disposable file under `$TMPDIR`, delete it to Trash, then check
      the Trash tab: sorting, filtering, selection, Quick Look and Properties.
      Verify the displayed original location and deletion date match.
- [ ] Restore that item with Enter or **Restore from Trash**; verify it returns
      to its original path. Repeat with **Restore Trash item to…** to another
      `$TMPDIR` folder.
- [ ] Put a disposable file in Trash again; **Delete permanently** with
      **Settings → General → Confirm operations** both off and on. Confirm the
      destructive dialog appears when enabled and never deletes before
      confirmation.
- [ ] Empty Trash with disposable home-Trash contents. Verify only the home
      Trash is cleared; per-mount entries are deleted individually (ADR-0009).
- [ ] Verify a rejected `smb://user:secret@host/share` launch exits 2 and does
      not print `secret`. `http://`, `javascript:` and remote `file://host/...`
      also exit 2.
- [ ] Verify a real SMB/SFTP/DAV/WebDAV fallback and the keyring prompt if such
      a server is available; otherwise record `NOT VERIFIED (no server)`.

## 4. Removable devices, MTP and network credentials

- [ ] Insert a disposable USB stick. In `computer://` or the sidebar, mount,
      browse, copy a `$TMPDIR` fixture to it, then unmount and eject. Check the
      per-mount `.Trash-$UID` flow by trashing a file on the stick.
- [ ] Connect an MTP/PTP phone or camera. Mount, browse, copy a fixture,
      unmount and eject. Record any GVFS/keyring prompt.
- [ ] Connect an SMB share and an SFTP host through **Connect to Server…**.
      Authenticate through the desktop keyring, browse, and disconnect. Confirm
      the URI and credentials do not appear in Millscale config or logs.
- [ ] Trigger a meaningful mount failure (bad host, busy device, wrong
      password) and verify the status error is actionable and bounded; no UI
      freeze.

## 5. X11 drag Move and Wayland activation

- [ ] On X11, open a Move-capable target (for example Nemo or Thunar) beside
      Millscale. Drag a disposable Millscale fixture with no modifier or with
      Ctrl: the target should Copy and the fixture must remain in place.
- [ ] Drag with **Shift** held while the target accepts Move. The fixture
      should land in the target and Millscale should move its original to Trash
      by default (ADR-0015). Verify the target received a copy and Millscale's
      original is in Trash.
- [ ] Repeat with **Settings → Desktop → Drag-out move** set to
      **Delete permanently**. The original must be permanently removed only
      after the successful drop. Restore the setting afterward.
- [ ] Attempt a drag to a target that rejects/cancels the drop, then cancel one
      mid-drag. The source fixture must remain unchanged in every case.
- [ ] Drag a file from Nemo/Thunar into Millscale. Millscale must treat it as a
      copy and never delete the external source.
- [ ] On Wayland (if the Cinnamon Wayland session is available), use a
      compositor that advertises `xdg-activation-v1`. Start Millscale, then use
      a FileManager1 Show in Folder request with a startup token. The window
      should be activated when the compositor accepts the token. Without the
      protocol or token, the target must still open, and the compositor decides
      focus. Record the compositor and its protocol support.
- [ ] If testing Wayland with a compositor that lacks the protocol, confirm no
      activation request is sent and no crash occurs (the headless Weston check
      in SESSION-15 covers this fallback).

## 6. PolicyKit, notifications and the IME gap

- [ ] Change permissions of a `$TMPDIR` fixture with
      **Change permissions…** and, as administrator, with
      **Change permissions/owner as administrator…**. Authenticate through
      pkexec, verify the change, and confirm cancel/failure reports cleanly.
- [ ] Trigger a multi-second copy/move (a large `$TMPDIR` fixture) and a
      failure case. Confirm the desktop notification toast appears when
      notifications are enabled and the operation report follows its configured
      policy.
- [ ] Enable **Settings → General → Confirm operations** and verify the summary
      appears before operations, then turn the option back off if desired.
- [ ] **IME — known unimplemented gap (MS-213).** Start IBus and switch to a
      composing input method (for example Japanese or Chinese). Type into the
      path edit and a filter field. Record whether preedit/commit works today.
      Current scope records that X11 IBus/XIM and Wayland
      `zwp_text_input_v3` preedit/commit are not implemented; ordinary keysym
      input works. This is a follow-up item, not a pass criterion for this
      qualification. Re-run after MS-213 is implemented.

## Result summary

| Area | Result (PASS / FAIL / N/A / KNOWN GAP) | Evidence / notes |
|---|---|---|
| Automated preflight | | |
| Preferred Applications and desktop icons | | |
| D-Bus activation, FileManager1, single instance | | |
| Virtual locations and Trash | | |
| USB/MTP/network and keyring | | |
| X11 drag Move / Wayland activation | | |
| pkexec, notifications, IME | | |

Do not mark a row PASS without the command output or observed window/device
result. Record `KNOWN GAP` for the IME row until MS-213 is implemented. This
checklist does not authorize a tag, signature, upload or public release.
