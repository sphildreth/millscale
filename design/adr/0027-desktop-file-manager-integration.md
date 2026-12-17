---
id: ADR-0027
title: "Desktop file-manager integration: launch contract, single instance and FileManager1"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - platform
  - packaging
categories:
  - integration
  - desktop
  - interfaces
  - packaging
summary: "Open paths and file URIs from the desktop, forward external opens to one running instance over the session bus, serve org.freedesktop.FileManager1, and keep handler launches out of the saved session"
date_recorded: "2026-12-09"
date_proposed: "2026-12-09"
date_accepted: "2026-12-09"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Direct maintainer instruction to complete the Post-alpha hardening sprint backlog, DSH session, 2026-12-09"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Direct maintainer instruction to complete the Post-alpha hardening sprint backlog, DSH session, 2026-12-09"
supersedes: []
superseded_by: []
amends: []
amended_by:
  - ADR-0031
  - ADR-0032
refines: []
related_adrs:
  - ADR-0008
  - ADR-0012
  - ADR-0019
legacy_ids: []
qualification: "Accepted 2026-12-09; launch contract, D-Bus single instance, FileManager1 and desktop metadata implemented and verified by unit tests plus a private-bus integration test. X11 activation is implemented; Wayland activation depends on the compositor's xdg-activation support and the caller-supplied token. Amendments ADR-0031 and ADR-0032 are Proposed and do not change this record until accepted."
---

# ADR 0027 — Desktop file-manager integration: launch contract, single instance and FileManager1

## 1. Context and problem statement

Millscale can be selected as the `inode/directory` handler, but a desktop launch
does not yet work. `parse_args` has no positional branch, so `millscale <dir>`
prints `ignoring unknown argument`, restores the saved session and exits 0. An
explicit `--left <dir>` launch rewrites the saved session. Every open starts a
new process with its own decoder workers, and no `org.freedesktop.FileManager1`
service exists, so "Show in folder" can still start Nemo.

The desktop entry declares `MimeType=inode/directory;x-scheme-handler/file;` and
`Exec=millscale %F` but has no `StartupWMClass`, no desktop Actions and no
documented session policy. The Wayland `app_id` (`org.millscale.Millscale`) does
not match the installed desktop ID (`millscale.desktop`).

Observed facts (2026-12-09): Cinnamon's File Manager row calls
`GAppInfo.set_as_default_for_type("inode/directory")`; the chooser lists
Millscale from the desktop file; the Fedora 45 reference host has an activatable
`nemo.FileManager1` service. Choosing Millscale today is therefore not enough to
make it usable.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Accept directory paths and `file://` URIs, multiple arguments and `--` | `design/development/ACCEPTANCE-MATRIX.md` (MS-23); `docs/installation.md` | One launch grammar for GIO, `xdg-open`, portals and Actions |
| `--select` / file arguments reveal the parent and select the entry | MS-23 | Reuse the existing reveal path |
| A second handler open reuses one running instance | MS-23 | Single-instance ownership plus forwarding |
| Handler launches never restore or overwrite the saved session | MS-23; ADR-0008 | Explicit launch and session policy |
| `org.freedesktop.FileManager1` `ShowFolders`, `ShowItems`, `ShowItemProperties` | MS-23 | Session-bus service and activation pass-through |
| `trash://` opens the existing Trash overlay | MS-23 | URI decoder, no new Trash model |
| No new C/C++ library, FFI codec wrapper or external thumbnailer | `AGENTS.md` | D-Bus client must be pure Rust |
| Bounded workers; no UI-thread filesystem or bus I/O | ADR-0004, ADR-0006, ADR-0013 | Bus service runs off the UI thread and only posts messages |
| Desktop/AppStream identity matches the installed desktop ID | MS-23, MS-25 | `millscale.desktop`, `StartupWMClass=Millscale`, Wayland `app_id=millscale` |
| Do not silently steal `org.freedesktop.FileManager1` from Nemo | MS-23 | Claim only when free; document the conflict |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep the current launcher and document an `--left %f --no-session` workaround | No code | Still no positional/URI support, no single instance, no FileManager1; forces single-pane | Rejected |
| Unix-domain socket for single instance and a separate D-Bus shim for FileManager1 | Small socket protocol | Two protocols, a helper process and an extra security boundary; FileManager1 still needs D-Bus | Rejected |
| D-Bus session bus for both single instance and FileManager1, implemented with a pure-Rust client | One protocol, no helper, native desktop activation | Adds an asynchronous D-Bus stack and a dependency | Selected |
| Native D-Bus wire implementation in-tree | No dependency | Duplicated SASL/marshalling/introspection; high defect surface across later integrations (notifications, portals, accessibility) | Rejected |
| Forward every open, including a plain launch, into the existing window | One window always | A plain launch should be able to open a second window; surprises users and the window model | Rejected |

The maintainer selected the complete desktop-integration direction when
directing completion of this backlog item; the comparison above records the
engineering analysis that followed that direction.

## 4. Decision

### Launch contract

`millscale [OPTIONS] [PATH|URI]...` accepts:

- positional directory paths: open the directory;
- positional regular files and `--select PATH`: open the parent and select the
  entry (the last requested selection wins);
- `file://` URIs with an empty or `localhost` authority; a remote authority is
  rejected with an exit code of 2;
- `trash://`: open the existing Trash overlay;
- multiple arguments: the first target occupies the active tab, every further
  target opens a new tab in the active pane;
- `--new-window`: start a separate top-level process/window and do not forward;
- `--new-tab` (the default forwarding mode): request a tab in the running
  instance;
- `--` ends option parsing; every later argument is a path/URI;
- an unknown `-`/`--` option is a usage error (exit 2), not silently ignored.

### Single instance and session policy

- One process per user session owns the well-known name
  `org.millscale.Millscale` on the session bus.
- A handler launch (`paths`, `--select`, `trash://`, FileManager1) first tries
  to forward to that name. On success it exits 0 without opening a window.
- If no instance owns the name, the handler launch becomes primary and starts a
  **fresh** session: it does not restore the saved session and does not save
  one. `--no-session` is set for that process.
- A plain launch (no paths and no handler flag) never forwards. It tries to own
  the name so later handler launches can reach it, but otherwise starts its own
  window and uses the normal restore/save policy.
- Tabs opened through an external request are marked ephemeral and excluded
  from `current_session`; external opens cannot overwrite the layout the user
  saved. Closing the process discards them.
- When the session bus is unavailable, the launch proceeds as a normal
  process, prints one diagnostic and does not claim FileManager1. No fallback
  socket is added.

### D-Bus service

The application owns `org.millscale.Millscale` at
`/org/millscale/Millscale` with `Open(uris, startup_id, select)` and serves
`org.freedesktop.FileManager1` at `/org/freedesktop/FileManager1`:

- `ShowFolders(uris, startup_id)` opens each folder;
- `ShowItems(uris, startup_id)` opens each parent and selects the item;
- `ShowItemProperties(uris, startup_id)` opens the parent, selects the item and
  opens the existing Properties overlay for the first item.

The service is claimed with `DoNotQueue`. If Nemo (or another provider) owns
`org.freedesktop.FileManager1`, Millscale leaves it alone, logs once and keeps
serving its own name. A user can mask the other service file; the documentation
records the exact path. `startup_id`/`XDG_ACTIVATION_TOKEN` is passed with the
request; X11 sends `_NET_ACTIVE_WINDOW` and the activation token is preserved
for Wayland compositors that support `xdg-activation-v1`.

### Dependency

The integration uses `zbus` 6, a pure-Rust D-Bus implementation, with
`zbus::block_on` on one dedicated service thread. It is the single
desktop-service foundation for later backlog items (notifications, portals,
accessibility, GVFS/udisks, keyring and Tracker). No C/C++ D-Bus library is
linked.

### Desktop identity

The installed desktop ID remains `millscale.desktop`; the Wayland `app_id`
becomes `millscale`, matching the desktop file basename, and X11 keeps
`WM_CLASS` instance `millscale` / class `Millscale`. The entry adds
`StartupWMClass=Millscale`, switches to `%U` and adds New Window/New Tab
Actions. `x-scheme-handler/file` is retained because file URIs now have real
open semantics.

Explicitly out of scope: replacing Nemo as Cinnamon's desktop/panel manager,
registering Millscale as the handler for image/video/document MIME types,
cloud/network protocol engines (MS-29), and publishing, tagging or signing.

## 5. Rationale

The desktop expects one handler process, URI arguments and FileManager1. A
session-bus service satisfies all three with the same primitive and lets the
client receive activation tokens, which a private socket cannot do. It also
avoids a second helper process and a bespoke protocol. `zbus` is pure Rust and
keeps the no-C library rule; its blocking API fits the existing single-threaded
UI model because the bus runtime runs on its own thread and the UI only
receives messages. Keeping external tabs out of the saved session preserves
ADR-0008's placement/session guarantees while satisfying the handler-isolation
requirement.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0027-C01 | No filesystem or session-bus call may run inline on the UI thread; the service thread only posts a `Launch` and the UI applies it through workers. | V01, V02 |
| ADR-0027-C02 | A handler launch MUST NOT restore or save the user's saved session. | V02 |
| ADR-0027-C03 | Tabs opened by an external request MUST NOT be written to `current_session`. | V02 |
| ADR-0027-C04 | Well-known names are requested with `DoNotQueue`; Millscale MUST NOT replace another `org.freedesktop.FileManager1` owner. | V03 |
| ADR-0027-C05 | The D-Bus dependency MUST be pure Rust and MUST NOT introduce a C/C++ library or FFI codec wrapper. | V04 |
| ADR-0027-C06 | Trash, deletion and containment policies remain unchanged. | V05 |

## 7. Consequences and trade-offs

### Positive consequences

- A desktop launch finally opens the requested folder, and a second launch
  reuses one process instead of multiplying decoder workers.
- "Show in folder" can be served by Millscale where no other provider owns the
  FileManager1 name.
- Handler opens cannot clobber the saved layout, and ephemeral tabs are easy to
  identify and discard.

### Negative consequences and risks

- A new dependency graph and a bus service thread; startup must tolerate a
  missing bus and a taken name. The service thread stays inside
  `zbus::block_on` for the life of the process so calls are served.
- Multiple windows remain possible: plain launches start new processes. Only
  handler opens are forwarded.
- FileManager1 can remain owned by Nemo until the user masks its service; the
  documentation must say so rather than claim the name.
- Wayland cannot be raised by an unprivileged client without compositor
  activation; the activation token is forwarded and X11 raises directly.

### Compatibility and product behavior

- The installed desktop ID stays `millscale.desktop`. The Wayland `app_id`
  changes from `org.millscale.Millscale` to `millscale`; that is an intentional
  identity fix, not a stored-data change. `docs/installation.md`,
  `docs/desktop-integration.md`, `design/PACKAGING.md` and `CHANGELOG.md` record
  it.
- Existing `--left`/`--right` launches keep their behaviour. A bare positional
  path no longer restores the saved session; that is the new handler contract.
- No configuration or session format changes. Unknown options now exit 2
  instead of being ignored; the documented command line is the compatibility
  surface.

## 8. Security, privacy and data integrity

The service accepts only URIs/paths from the user's own session bus. Remote
`file://` authorities are rejected. Paths are decoded as bytes, not
lossy strings. The service never opens a file, writes a config or performs an
operation; the UI applies the normal confirmation and worker policies. No
credential is read or logged. The bus name is per-user and the service does not
listen on the network.

## 9. Performance, memory and operational implications

The service is idle when not called and has no polling loop. One bus connection
and the zbus executor thread are per process that owns the name. Decoder worker
counts and memory caps are unchanged; a forwarded open does not multiply them.
No new timer or wakeup is added to the settled event loop; the service thread
wakes the existing self-pipe.

## 10. Implementation, migration and recovery

`ipc.rs` owns name acquisition, the service objects and a bounded request
channel. `main` acquires the service before `App::new`; a forwarded launch exits
after the call. `App` drains the channel in `run` and applies the same
`open_path`/reveal/Trash paths used by the command palette. If the bus is
absent or the name is taken by an incompatible owner, the launch degrades to a
normal process with one diagnostic. No stored state is migrated; the desktop
entry is reinstalled by the package.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01 | `ipc::tests` and `app::tests::{cold_handler_launch_opens_the_directory_in_an_ephemeral_tab, forwarded_launch_adds_an_ephemeral_tab}`; the service thread only sends `Launch` | No UI-thread bus I/O; the requested tab is applied | Passed |
| V02 | C02, C03 | `app::tests::{cold_file_launch_loads_the_parent_and_requests_the_entry, saved_session_does_not_include_ephemeral_tabs}` plus the headless Weston two-process run | Handler launch leaves the saved session untouched; ephemeral tabs are absent | Passed |
| V03 | C04 | `recorded` name acquisition with `RequestNameFlags::DoNotQueue`; `ipc::tests` and the private-bus test | A taken FileManager1 name is reported, not replaced | Passed for the free-name path; Nemo-owned path verified only by code inspection |
| V04 | C05 | `cargo tree -i zbus`; `cargo deny check licenses`; no C D-Bus library in `ldd` | Pure-Rust zbus; licences allowed | Passed (`cargo deny` advisories gate failed on an unrelated advisory; licences and bans passed) |
| V05 | C06 | Full regression suite and unchanged Trash/deletion tests | Existing policies pass unchanged | Passed (`cargo test --locked --workspace --release`) |

Executed evidence:

- `cargo test --locked -p millscale --bin millscale launch --release` → 8 passed.
- `dbus-run-session -- cargo test --locked -p millscale-gui-lib --test
  filemanager1 -- --ignored` → 1 passed.
- Headless Weston cold launch → `AssertEntries(2)`; forwarded launch → second
  process exit 0 in 5 ms, primary `AssertEntries(2)`.
- `desktop-file-validate` exit 0; `appstreamcli validate --no-net` successful.
- `cargo clippy --locked --workspace --all-targets --release -- -D warnings`
  clean.

Not verified: a live Cinnamon Preferred Applications click-through, a
Nemo-owned FileManager1 bus at runtime, and a Wayland xdg-activation token
round trip.

## 12. Related decisions and references

- ADR-0008 (window placement/session), ADR-0012 (network storage), ADR-0019
  (quality gate), ADR-0025 (GUI test harness).
- `crates/millscale-gui/src/app.rs` (`parse_args`, `open_path`, `save_session`),
  `crates/millscale-gui/src/wayland.rs`, `crates/millscale-gui/src/x11.rs`,
  `contrib/millscale.desktop`, `contrib/millscale.spec`,
  `docs/installation.md`, `design/development/ACCEPTANCE-MATRIX.md`.
- Cinnamon `cs_default.py:72` (Preferred Applications row).

Proposed amendments (not yet accepted and not part of the binding decision above):

- [ADR-0031](0031-dbus-activation-and-headless-service.md) — on-demand D-Bus activation,
  a headless `--service` mode and an explicit per-user FileManager1 switch.
- [ADR-0032](0032-virtual-locations-and-trash-tab.md) — virtual-location launches
  and a browseable Trash tab, extending the accepted URI contract beyond local
  `file://` and the Trash overlay.

## 13. Decision authority and lifecycle history

- 2026-12-09: proposed and accepted by Steven Hildreth (maintainer) through the
  direct instruction to complete the Post-alpha hardening backlog. The selected
  direction is the complete desktop-integration contract above; no later
  authorization is implied for publishing, signing or distribution.

## 14. As-built reconstruction and outstanding decisions

This is an ordinary decision record, not an as-built reconstruction. The
implementation, test and manual evidence are linked in section 11 and in the
MS-23 acceptance rows. Outstanding follow-ups are explicitly outside this
decision: a live Cinnamon/RPM install check, xdg-activation on Wayland, and the
packaging-channel work tracked by MS-25/MS-26.
