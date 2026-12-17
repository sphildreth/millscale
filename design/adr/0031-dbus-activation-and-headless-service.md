---
id: ADR-0031
title: "D-Bus activation, a headless service mode and an explicit FileManager1 opt-in"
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
summary: "Start Millscale on demand through a windowless --service mode with packaged org.millscale.Millscale activation and a reversible per-user FileManager1 switch"
date_recorded: "2026-12-17"
date_proposed: "2026-12-17"
date_accepted: "2026-12-17"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Explicit approval of ADR-0031 in the DSH session, 2026-12-17"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Explicit maintainer approval of ADR-0031 in the DSH session, 2026-12-17"
supersedes: []
superseded_by: []
amends:
  - ADR-0027
amended_by: []
refines: []
related_adrs:
  - ADR-0004
  - ADR-0006
  - ADR-0008
  - ADR-0013
  - ADR-0019
legacy_ids: []
qualification: "Accepted 2026-12-17 by explicit maintainer approval in the DSH session; implementation pending."
---

# ADR 0031 — D-Bus activation, a headless service mode and an explicit FileManager1 opt-in

## 1. Context and problem statement

Millscale already owns the session-bus name `org.millscale.Millscale` and serves
`org.freedesktop.FileManager1` while a window is open (ADR-0027). The service is
created inside `App::new`, after the GUI window, session handling and worker
setup. `crates/millscale-gui/src/main.rs` has no headless or service-only mode,
and `contrib/millscale.spec` installs no D-Bus service file. The service therefore
exists only for as long as an already-created window exists.

The reference Fedora 45 Cinnamon desktop has an activatable FileManager1 provider
from Nemo. If Millscale is selected as the file manager but no Millscale window is
open, a browser or portal "Show in Folder" request reaches that other provider,
not Millscale. If the user disables Nemo's service file, the same request fails
when Millscale is closed. Selecting Millscale in **System Settings → Preferred
Applications → System → File Manager** changes the directory association, but it
does not create an on-demand service for the FileManager1 methods.

This record addresses the lifecycle gap, not the existing privacy, containment or
deletion policies. It affects the startup boundary (`main`), the desktop service
(`ipc`), the GUI window/worker construction (`app`), packaging (`contrib/`,
`scripts/build-deb.sh`) and their verification. The existing rule that a handler
launch never restores or saves the user's session and never replaces an existing
FileManager1 owner remains binding.

Observed repository state on 2026-12-17 (base `436b2c9`): `ipc::serve` is called
only from `App::new`; there is no `--service` branch; no file matching
`org.millscale.Millscale.service` exists under `contrib/`; `docs/desktop-integration.md`
documents masking Nemo's service file manually but ships no per-user switch.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Serve FileManager1 when no Millscale window is open | This workstream's acceptance requirement; ADR-0027 | Requires a process that can be activated on demand and can create the window only after a request arrives. |
| A service launch must do no window, worker or polling work before the first request | This workstream; ADR-0004, ADR-0006, ADR-0013 | `--service` must not construct the normal `App`, GUI surfaces, decoder workers, caches, watchers or timers before a request. |
| Handler launches never restore or save the session; external tabs are ephemeral | ADR-0027-C02, ADR-0027-C03, ADR-0008 | The window created from a service `Launch` uses handler semantics; a plain launch keeps its existing policy. |
| Claim names with `DoNotQueue`; never silently replace another FileManager1 owner | ADR-0027-C04 | Packages may ship only Millscale's own activation name. A FileManager1 takeover is a separate, explicit, reversible user action. |
| Do not add C/C++ D-Bus/FFI libraries | AGENTS.md; ADR-0027-C05 | Use the existing pure-Rust `zbus` 6 service thread. |
| No filesystem, bus or GVFS I/O inline on the UI thread | AGENTS.md; ADR-0027-C01 | The service thread only classifies and posts work; the window/worker machinery is unchanged after startup. |
| Desktop identity stays `millscale.desktop`; do not adopt `DBusActivatable` without the needed interface | ADR-0027; this workstream | Keep `Exec=millscale %U`; a separate D-Bus service file does not require `org.freedesktop.Application`. |
| A user must be able to enable the FileManager1 role reversibly without an installer modifying another package | This workstream; ADR-0027 | Provide an explicit per-user helper and document it; never do this in `%post`. |
| Verification uses temporary XDG roots and a private bus | AGENTS.md; ADR-0019 | Cold-activation tests must not touch the operator's home, config, Trash or live session bus. |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep the service window-bound (status quo) | No startup or packaging change | "Show in Folder" still reaches Nemo or fails when Millscale is closed; does not close the stated gap | Rejected |
| Run a permanent user daemon or systemd user unit | Always warm; simple activation | A new background process and unit lifecycle; idles when unused; conflicts with the no-lingering-background expectation | Rejected for this decision; a later measured need could propose it |
| Always load a systemd `SystemdService=` activation unit | Faster restart, service supervision | Extra packaging, unit naming and failure semantics with no demonstrated need; D-Bus activation already provides on-demand start | Deferred |
| Install a package-wide service file whose `Name` is `org.freedesktop.FileManager1` | Automatic takeover after install | Silently replaces the other installed provider and violates ADR-0027-C04 | Rejected |
| Automatically mask Nemo's service file in `%post` or `%pre` | "Just works" after install | Modifies user/system state without consent, is not installer-reversible, and steals the role silently | Rejected |
| Only document manual service-file creation | No new CLI | No reversible helper, no checked file contents, and typo-prone; the existing docs already ask for manual masking | Rejected as the only mechanism |
| Use `DBusActivatable=true` and `org.freedesktop.Application` | Standard desktop activation | Requires implementing and testing a whole application interface; Millscale currently launches through `Exec` | Deferred until the interface exists; desktop entry stays unchanged |
| Headless `--service` mode plus a packaged own-name service and an explicit per-user FileManager1 switch | On-demand activation, no idle workers, reversible opt-in, preserves C04 | Cold start latency for the first request; user files can outlive an uninstall unless the helper is reversed | Selected |

## 4. Decision

### Service mode

`millscale --service` is an on-demand, windowless service mode. It is a distinct
startup path, not a flag that creates the normal application and skips painting.

1. It attempts to acquire `org.millscale.Millscale` and, with `DoNotQueue`, the
   free `org.freedesktop.FileManager1` name using the existing pure-Rust `zbus`
   service thread.
2. Before the first request it creates no window, no window surface, no decoder
   worker, no content/cache/watcher worker and no polling loop or timer. It owns
   the names and waits on the service channel event-driven.
3. When a `Launch` arrives, it creates the GUI window with handler-launch
   semantics: `no_session`, no saved-session restore or save, and ephemeral tabs
   for forwarded targets, per ADR-0027-C02/C03. Subsequent requests use the normal
   running-instance forwarding path.
4. A service process that owns `org.millscale.Millscale` is the only service
   process allowed to create a window. A process activated only for
   FileManager1 that cannot own `org.millscale.Millscale` forwards the request to
   the owner (using the existing `Open`/FileManager1 mapping) and does not create
   its own window; it exits after the activation call has been answered, so the
   bus can re-activate it on the next request.
5. A window-owning service process exits cleanly after its last window closes and
   releases both names. It does not remain as a windowless daemon after a handled
   request. The next request is served by D-Bus activation.
6. A plain launch (no handler target) keeps ADR-0027's policy: it does not forward
   to an existing window and may start its own window. `--new-window` remains
   separate. `--service` is incompatible with open targets and is rejected as a
   usage error when combined with them.
7. If the session bus is unavailable or `org.millscale.Millscale` cannot be
   acquired, `--service` reports the failure and exits non-zero. A taken
   FileManager1 name is not an error for the process; it logs once and continues
   serving its own name, preserving ADR-0027-C04.

### Installed activation files

The packages install exactly one system service file:

`contrib/org.millscale.Millscale.service`

```ini
[D-BUS Service]
Name=org.millscale.Millscale
Exec=/usr/bin/millscale --service
```

`contrib/millscale.spec` installs it under `%{_datadir}/dbus-1/services/` and lists
it in `%files`; `scripts/build-deb.sh` installs the same file under
`/usr/share/dbus-1/services/`. The packages must not install any service file
whose `Name` is `org.freedesktop.FileManager1`, and no scriptlet may modify Nemo's
service files or desktop associations.

### Explicit per-user FileManager1 switch

Millscale provides `millscale --install-filemanager1` and
`millscale --uninstall-filemanager1` as explicit one-shot user commands. They do
not open a window and are never run automatically by a package scriptlet.

On install, the helper:

- uses the user's `$XDG_DATA_HOME/dbus-1/services` directory (default
  `~/.local/share/dbus-1/services`) and only that user-writable tree;
- writes `org.millscale.FileManager1.service` with
  `Name=org.freedesktop.FileManager1` and an absolute `Exec=` path to the
  current Millscale executable followed by `--service`;
- masks the known `nemo.FileManager1.service` user path by linking it to
  `/dev/null`, so the user service is the activation provider;
- refuses to overwrite a pre-existing, different user service file or mask, and
  reports the exact path instead of guessing; and
- records the paths it created in a small Millscale-owned marker under the user's
  data directory so uninstall removes only what this helper created.

On uninstall, the helper removes only the recorded files, leaving a pre-existing
user mask or unrelated service file untouched. The helper never elevates
privileges, never edits system directories and never changes the default
`inode/directory` association. The documentation gives the equivalent manual
commands for users who prefer not to use the flag.

### Desktop identity

`contrib/millscale.desktop` keeps `Exec=millscale %U` and does not set
`DBusActivatable=true`: `org.freedesktop.Application` is not implemented.
`StartupWMClass`, `%U`, the desktop Actions and the MIME entries remain as
processed by ADR-0027. The new service files provide on-demand name activation,
not a second desktop-launch path.

## 5. Rationale

D-Bus activation is the desktop's own on-demand mechanism. A headless service
that owns the two names can answer FileManager1 without forcing a window or any
decoder worker to exist first. Creating the GUI only when a request arrives keeps
the idle-resource contracts that the application already enforces. Exiting after
the last window closes avoids a new long-lived background process and lets the
bus re-activate the service for the next request.

Shipping only Millscale's own activation name and making the FileManager1 switch a
per-user, explicit, reversible action satisfies ADR-0027-C04. It also avoids a
package upgrade silently taking a role the user did not choose. The helper's
marker and refusal behavior are part of the safety of that action: it must not
clobber a user's own mask or a service file installed by another tool.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0031-C01 | `--service` MUST NOT create a window, window surface, decoder worker, content/cache/watcher worker or polling/timer loop before the first request. It uses only the session-bus service thread and its channel while idle. | V01 |
| ADR-0031-C02 | The first `Launch` MUST create the window with handler semantics: no session restore, no session save and ephemeral tabs. Plain launches and `--new-window` keep ADR-0027's behavior. | V02 |
| ADR-0031-C03 | Only the owner of `org.millscale.Millscale` may create a service window. A FileManager1-only activation that cannot own that name MUST forward to the owner and MUST NOT create a second window. | V03 |
| ADR-0031-C04 | Names are requested with `DoNotQueue`; packages MUST NOT install or mask a service file for `org.freedesktop.FileManager1`; Millscale MUST NOT replace another owner. | V04, V05 |
| ADR-0031-C05 | The per-user switch MUST run only on explicit user invocation, write only under the user's data directory, refuse conflicting files, record its creations and remove only those creations. No scriptlet may run it. | V05 |
| ADR-0031-C06 | A window-owning service MUST exit after its last window closes and release both names; a subsequent request MUST be servable by bus activation. | V06 |
| ADR-0031-C07 | No new C/C++/FFI D-Bus library; the existing `zbus` dependency remains the implementation. `DBusActivatable` MUST NOT be enabled without a tested `org.freedesktop.Application` implementation. | V07 |
| ADR-0031-C08 | Service-thread classification and UI/worker work remain separated; no filesystem or session-bus call is added to the UI thread. | V01, V08 |
| ADR-0031-C09 | Activation and helper tests MUST use a private bus, a temporary service directory and temporary XDG roots, never the operator's home, config, Trash or live session bus. | V01–V06 |

## 7. Consequences and trade-offs

### Positive consequences

- `FileManager1` requests can be served when no Millscale window is open, and
  Millscale no longer depends on a pre-warmed window for "Show in Folder".
- Idle activation keeps decoder, cache and window resources at zero until a
  request arrives.
- The installed packages approach Nemo's desktop behavior without silently
  replacing its service; the user can choose and reverse the FileManager1 role.
- The change is visible in one place: the service file, the startup path and a
  documented helper.

### Negative consequences and risks

- The first request after activation pays process start, service setup and window
  creation latency; there is no warm daemon. This is the deliberate consequence of
  avoiding a permanent background process.
- A user-created service file or mask can become stale if Millscale is removed
  without running `--uninstall-filemanager1`. The documentation must tell users to
  reverse it first; packages must not silently edit user files on removal.
- A plain launch while a windowless service owns `org.millscale.Millscale` still
  starts its own window under ADR-0027, so the service remains available and a
  later external request may create its own window. Multiple windows are already
  permitted by ADR-0027; this record does not promise a single window.
- The service process holds one bus connection and one thread while it waits. It
  creates no decoder workers, surfaces or timers, but it is still a process.
- Adoption of `DBusActivatable` is not part of this record; desktop launch continues
  through `Exec=millscale %U`.

### Compatibility and product behavior

No stored configuration or session format changes. Existing launches keep their
behavior when no service file is installed. With the package-installed
`org.millscale.Millscale.service`, a handler launch that previously would have
started a fresh process can instead activate the service and create the window;
the handler session policy is unchanged. The per-user FileManager1 switch is new
opt-in behavior and is reversible. The service file's `Exec` path is the packaged
`/usr/bin/millscale`; the user helper uses an absolute path to the current
executable so a development build also works. CLI help, the man page and
`docs/desktop-integration.md` must document the new modes and the opt-in
relationship with Nemo's service file.

## 8. Security, privacy and data integrity

The activation service is available only on the user's session bus. It accepts
the same launch argument grammar as the existing handler; remote and virtual URI
rules are governed by ADR-0032 when that record is accepted. The service thread
performs no filesystem mutation and never opens a file for writing.

The helper is the only new writer: it may create a user-level D-Bus service file,
a `/dev/null` mask for the known Nemo service file and a Millscale-owned marker
under the user's data directory. It uses no shell, refuses conflicting existing
files and never writes system paths or escalates privilege. Masking Nemo's
service is an explicit user choice that the documentation explains. No
password, credential or session-bus address is written to logs or configuration.
The service does not add network access; D-Bus activation is local to the user
session.

## 9. Performance, memory and operational implications

Before activation resolves, the process keeps one zbus connection and the service
thread. No decoder child processes, content scheduler, cache, window surface,
watch loop or timer exists. After the first request, normal window/worker resource
governance applies unchanged (ADR-0004, ADR-0006, ADR-0013).

Cold activation adds the cost of bus activation plus process startup to the first
request. The existing 5-second readiness bound in `ipc::serve` is not weakened; a
failed activation reports a diagnostic and does not block the UI. No measurement
of cold-start latency is claimed until the implementation runs under a private
bus and the result is recorded. The service thread stays event-driven and adds no
idle wakeup loop.

## 10. Implementation, migration and recovery

Affected boundaries and files:

- `crates/millscale-gui/src/main.rs` — recognize `--service`, validate incompatible
  arguments and wait on the service channel before constructing the GUI.
- `crates/millscale-gui/src/ipc.rs` — expose a pre-window service bootstrap over
  the existing zbus thread, retain `DoNotQueue`, support the FileManager1
  forwarding-only role and report its outcome.
- `crates/millscale-gui/src/app.rs` — construct the window from the first
  `Launch` with handler semantics and exit when its last window closes; preserve
  plain-launch behavior.
- `contrib/org.millscale.Millscale.service`, `contrib/millscale.spec`,
  `scripts/build-deb.sh` — install and list the own-name service file only.
- a user helper path for `--install-filemanager1`/`--uninstall-filemanager1`,
  plus `docs/desktop-integration.md`, `docs/installation.md`, the man page and
  `CHANGELOG.md` under `[Unreleased]`.
- tests: the private-bus `millscale-gui-lib` integration tests, plus the Fedora
  Cinnamon verification script and manual checklist.

There is no stored-data migration. Rollback is removal of the service file and
the CLI/helper code; the helper must first be run in uninstall mode for the user
that enabled it. The required sequence is: accept this record, implement and test
the service mode, then packaging and docs, then the independent live Cinnamon
qualification.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01, C08, C09 | Under a private bus with a temporary service directory, start `--service`; wait for name acquisition; inspect the process tree for decoder children and the compositor for a window before any request. | No window, no decoder worker and no polling/timer work before the first request; only the bus thread exists. | Planned |
| V02 | C02, C09 | Cold activation from a temporary service file; call `ShowFolders`, `ShowItems` and `ShowItemProperties` for synthetic temporary paths; verify the created window opens ephemeral tabs and does not write a saved session. | Methods succeed with no Millscale running beforehand; the window is a handler window; saved session is untouched. | Planned |
| V03 | C03 | Activate both names concurrently and separately; with a FileManager1-only activation while another Millscale owns the own name, verify one window-owning service and forwarding-only behavior. | No second service window; the request reaches the owner. | Planned |
| V04 | C04, C09 | Run with a mock `FileManager1` owner present; verify Millscale keeps its own name, reports the conflict and does not replace the mock owner. | `DoNotQueue` conflict path observed; mock owner remains. | Planned |
| V05 | C04, C05, C09 | Round-trip the helper in a temporary `HOME`/`XDG_DATA_HOME`: install, inspect files, test a pre-existing conflicting file, uninstall; validate package payloads. | Helper writes only the user tree, refuses conflicts, removes only its marker-recorded files; packages install no FileManager1 service file. | Planned |
| V06 | C06 | Close the service-created window and observe process exit and name release; issue another request and observe bus re-activation. | The process exits; a later request is served by activation. | Planned |
| V07 | C07 | `desktop-file-validate`, `appstreamcli validate --no-net`, `cargo tree -i zbus`, dependency/FFI inspection. | `DBusActivatable` is absent; no new C/C++ D-Bus dependency. | Planned |
| V08 | C08 | Review the service-thread/UI-thread boundary and run the full headless GUI suite; confirm no new UI-thread bus or filesystem calls. | Existing no-UI-I/O tests pass and review finds no new inline call. | Planned |

Live Cinnamon Preferred Applications selection, a real Nemo-owned FileManager1
owner and the real user bus remain unverified until the manual checklist in
workstream 4 is run on the Fedora 45 reference workstation. This record does not
claim those results.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Amends | [ADR-0027](0027-desktop-file-manager-integration.md) | Extends the accepted service lifecycle to on-demand activation, a headless mode and an explicit per-user FileManager1 switch. ADR-0027-C01–C06 remain binding; C04 is preserved rather than weakened. |
| Related | [ADR-0004](0004-performance-safety.md), [ADR-0006](0006-decoder-worker-isolation.md), [ADR-0013](0013-worker-aggregate-ceiling.md) | Idle worker, containment and resource guarantees constrain what `--service` may start. |
| Related | [ADR-0008](0008-window-placement-persistence.md) | Session restore/save remains a window-launch policy; service-created handler windows do not restore or save. |
| Related | [ADR-0019](0019-pre-commit-quality-gate.md) | The ADR and tests are part of the required gate. |
| Requirement | `design/development/ACCEPTANCE-MATRIX.md` (MS-23b/MS-23c) | Existing single-instance and FileManager1 evidence that this record extends. |
| Implementation evidence | `crates/millscale-gui/src/main.rs`, `crates/millscale-gui/src/ipc.rs`, `crates/millscale-gui/src/app.rs`, `contrib/millscale.spec`, `scripts/build-deb.sh` | Code and packaging boundaries reviewed for this proposal; no change is made by the proposal itself. |
| Documentation | `docs/desktop-integration.md`, `docs/installation.md` | Current manual Nemo-masking procedure and installation/desktop setup that the implementation must update. |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-17 | Proposed | Coding agent | Phase 0 architectural impact assessment for the Fedora 45 Cinnamon default-file-manager parity workstream. |
| 2026-12-17 | Accepted | Steven Hildreth (maintainer) | Explicit maintainer approval of ADR-0031 in the DSH session; the constraints in §6 become binding. |

Steven Hildreth accepted this record on 2026-12-17. Production code for the service
mode, service files and helper may now land within the constraints in §6; the
record remains binding unless amended or superseded.

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. No production code, service file, helper
or test has been added yet.

Outstanding implementation decisions:

- whether the per-user FileManager1 switch is a CLI flag (proposed) or a separate
  documented shell helper;
- whether the user service file masks only `nemo.FileManager1.service` or also
  records other known providers as they are encountered;
- whether a later measured need justifies a systemd user service for faster warm
  activation (explicitly deferred here).

Remaining verification work after acceptance: implement and run the private-bus
cold-activation tests, then run the live Fedora 45 Cinnamon checklist. Live
desktop, real Nemo coexistence and real user-bus behavior are not claimed by this
record.
