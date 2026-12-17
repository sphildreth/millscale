---
id: ADR-0032
title: "Virtual-location tabs, desktop URI launch and a browseable Trash listing"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - io
  - packaging
categories:
  - integration
  - desktop
  - interfaces
  - ui
  - trash
  - security
summary: "Accept file-manager URI locations and GVFS-backed remote launches as typed virtual tabs, and replace the Trash overlay with a browseable virtual Trash listing that preserves the deletion policy"
date_recorded: "2026-12-17"
date_proposed: "2026-12-17"
date_accepted: "2026-12-17"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Explicit approval of ADR-0032 in the DSH session, 2026-12-17"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Explicit maintainer approval of ADR-0032 in the DSH session, 2026-12-17"
supersedes: []
superseded_by: []
amends:
  - ADR-0012
  - ADR-0027
amended_by: []
refines: []
related_adrs:
  - ADR-0004
  - ADR-0006
  - ADR-0008
  - ADR-0009
  - ADR-0014
  - ADR-0019
  - ADR-0024
legacy_ids: []
qualification: "Accepted 2026-12-17 by explicit maintainer approval in the DSH session; implementation pending."
---

# ADR 0032 — Virtual-location tabs, desktop URI launch and a browseable Trash listing

## 1. Context and problem statement

Millscale's launch contract (ADR-0027) accepts local paths, local `file://` URIs
and `trash://`; every other scheme is rejected with exit code 2. The GUI has no
notion of a location that is not a filesystem directory. `ipc.rs` classifies a
launch by taking a path or rejecting a URI. Cinnamon's panel, menu and Places
shortcuts and other applications can ask the default file manager to open
`computer://`, `recent://`, `network://`, `smb://`, `sftp://`, `dav://`, `davs://`,
`ftp://`, `mtp://` and `gphoto2://`. The current result is a diagnostic and no
window, or a request that still reaches Nemo.

The building blocks for a virtual listing already exist in separate forms:

- `recents::load_from` reads the bounded XBEL recent-files list on the auxiliary
  sidebar worker;
- `mounts::parse` and `devices::list` provide mount and removable/MTP device
  information on the auxiliary worker;
- `gvfs` validates remote locations, rejects embedded passwords and runs bounded
  `gio mount`/`gio mount -u` operations on the auxiliary worker;
- `ops::start_trash_list`, `start_trash_restore`, `start_trash_restore_to`,
  `start_trash_delete` and `start_empty_trash` already implement the
  freedesktop.org Trash engine and its conflict/safety checks.

Those pieces are exposed through the sidebar and modal Trash overlay, not through
the tab model. The overlay has its own selection, scroll and action handlers, so
it is not a first-class browseable location: it cannot share normal sorting,
filtering, selection, Quick Look or Properties, and it cannot be the target of a
`trash://` desktop launch as a directory tab. ADR-0009 keeps the deletion policy
separate from the engine; the existing Trash list and actions already follow its
containment rules. ADR-0024 established typed virtual rows with identity
revalidation for search results; the virtual locations proposed here need the same
kind of identity guard.

This record covers the launch grammar, the typed virtual-tab model, the specific
behaviour of Recent, Computer, Network and remote GVFS locations, and the
browseable Trash surface. It does not change the deletion, confirmation or
credential policies themselves.

Observed repository state on 2026-12-17 (base `436b2c9`): `ipc::uri_to_path_checked`
accepts only local `file://` and rejects other schemes; `trash://` sets the
`Trash` overlay trigger; `TrashState` is a modal struct on `App`, not a `Tab`;
the desktop entry's `MimeType` is `inode/directory;x-scheme-handler/file;`.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Open `recent://`, `computer://` and `network://` as browseable virtual locations | This workstream | Needs a tab location that is not a filesystem path and worker-backed reads. |
| Open remote GVFS locations from a launch; reject embedded passwords without echoing them; never block the UI thread | This workstream; ADR-0012; ADR-0004/0006 | Validation happens off the UI thread; mounting is an auxiliary-worker operation. |
| Keep rejecting `http://`, `javascript:`, remote `file://host/...` and other unsupported/unsafe schemes with exit code 2 | ADR-0027; security requirements | The accepted scheme set remains an allowlist. |
| `trash://` and the sidebar Trash item open a first-class browseable tab with normal sorting/filtering/selection, Quick Look/Properties, Restore, Permanent Delete and Empty Trash | This workstream; R23; ADR-0009 | Replace the overlay's parallel state with a virtual listing and keep its engine calls. |
| Preserve ADR-0009's per-mount `.Trash-$UID`, atomic `.trashinfo`, path confinement, symlink and bounded-read rules | ADR-0009; AGENTS.md | The tab must call the existing engine with identity checks; it must not reimplement Trash semantics. |
| Confirmation policy remains ADR-0014's opt-in `confirm_operations`; a permanent action is always explicit and never a silent fallback | ADR-0014; ADR-0009 | The Trash tab exposes explicit commands; the existing confirmation path is reused. |
| A virtual listing revalidates an entry's identity before acting and refuses stale rows item-specifically | ADR-0024 pattern | Trash rows and device entries carry typed identity rather than a bare path. |
| Handler-opened tabs are ephemeral and never overwrite the saved session | ADR-0027-C02/C03; ADR-0008 | Virtual launch tabs are ephemeral; virtual locations are not written into saved sessions. |
| No C/C++ protocol clients, FFI wrappers or external mounting helper beyond the already documented GVFS/device helper path | AGENTS.md; ADR-0012 | Use `zbus` for any needed service work and existing `gio`/`lsblk` helpers through `Command` without a shell. |
| Desktop scheme handlers should not claim unrelated or dangerous schemes | Security requirements; ADR-0027 | Only the accepted file-manager schemes are added to the desktop entry. |
| Tests use explicit temporary XDG/Trash/XBEL roots and a private bus | AGENTS.md; ADR-0019 | No test may read the operator's real home, Trash, recent list or mount table. |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep rejecting all non-local schemes (status quo) | No new surface | Does not replace Nemo for Cinnamon Places and other URI launchers; `trash://` remains a modal overlay | Rejected |
| Delegate these schemes to Nemo or another helper | Minimal code | Retains the dependency the replacement is meant to remove; different credential/UI path | Rejected |
| Materialize a virtual location as a temporary local directory of symlinks | Reuses local operations | Writes to a temporary tree, creates stale/fake identities, breaks Trash and remote actions, leaks a synthetic path into the session | Rejected |
| Add native SMB/SFTP/WebDAV/FTP/MTP protocol clients | No GVFS dependency | Large security surface, duplicates kernel/GVFS credential handling and contradicts ADR-0012 | Rejected |
| Mount a remote location inline during launch classification | Simplest call site | Blocks the UI/bus thread, violates `ADR-0004`/`ADR-0006`, and can hang behind a credential prompt | Rejected |
| Keep the Trash overlay and add only a Trash tab for desktop launches | Incremental | Two action pipelines, two selection models and two places for restore/delete semantics to drift | Rejected |
| Keep virtual tabs in the saved session | Restores the exact view | Needs a new session representation and may restore stale remote/Trash state; a virtual location is not a durable path | Rejected for this decision |
| Register every known file-manager scheme, including remote and device schemes, in the desktop entry | Makes `xdg-open` route to Millscale | A broader handler surface; only the accepted, validated schemes should be registered | Selected for the accepted scheme set only |

## 4. Decision

### Accepted launch grammar

The accepted URI grammar is extended to:

- local `file://` URIs with an empty or `localhost` authority;
- `trash://` and `trash:`;
- `recent://` and `recent:///`;
- `computer://` and `computer:///`;
- `network://` and `network:///`;
- `smb://`, `sftp://`, `dav://`, `davs://` and `ftp://` remote locations that
  pass the existing `gvfs::validate_target` rules; and
- `mtp://` and `gphoto2://` locations that name a device activation root listed
  by `devices::list` or an already-mounted GVFS device path.

Scheme names are matched case-insensitively and normalized for diagnostics.
`trash:`/`trash://` with an item path, and `trash:///` roots, are accepted for the
Trash location. `recent://`, `computer://` and `network://` accept only an empty
or root path; an authority or subpath is rejected rather than guessed. A remote
location with an embedded `user:password@` authority is rejected with a generic
diagnostic that does not echo the password or the raw target. A remote
`file://` authority, `http://`, `https://`, `javascript:`, `data:` and every
other unlisted scheme are rejected with exit code 2 and a clear diagnostic before
a window is created or a request is forwarded. Local path arguments, `--select`
and the existing local/`file://` forms keep their current semantics.

### Typed virtual locations

A tab location is either a real local directory path or a typed virtual
location. Virtual rows carry their own kind, display fields, identity and allowed
actions; they never masquerade as `/tmp`-style paths, and virtual locations are
never passed to generic path-based copy, move, rename, delete, archive or
permission operations. The listing state and the normal sorting, filtering,
selection and view code are shared; only resolution and actions are
location-specific.

Virtual tabs are not serialized into the session or workspace records. A saved
session restores only local-directory tabs. A tab opened by an external or
D-Bus launch is additionally ephemeral under ADR-0027-C03. Reopening a virtual
location reads current state; it never restores a cached listing.

Every virtual action revalidates the row's identity on the appropriate worker
before changing anything. A Trash row must still resolve to the same Trash entry
and `.trashinfo` record; a device or network row must still name a current
device/mount. A stale row is refused and reported item-specifically, following
the identity discipline of ADR-0024.

### Recent, Computer and Network locations

- `recent://` is a read-only virtual tab loaded through `recents::load_from` on
  the auxiliary worker. It keeps the existing 1 MiB XBEL input bound, deduplicates
  local file entries and displays a bounded number of newest entries (initial
  cap 1,000; the sidebar's existing 10-entry cap is unchanged). Each row exposes
  Open/Reveal; a missing target is shown as unavailable and its action reports the
  missing path. It never writes the XBEL list and never includes remote URIs.
- `computer://` is a virtual tab built on the auxiliary worker from the existing
  mount table and `devices::list`. It lists local mounts and removable/MTP/PTP
  devices, merging duplicate rows and keeping the existing device count bounds.
  Rows support open and mount/unmount/eject where the underlying mount/device
  supports it. It does not probe an unreachable mount path on the UI thread.
- `network://` is a virtual tab that lists already-mounted network locations
  (the existing CIFS/SMB/NFS/SSHFS/rclone/GVFS criteria) and offers the existing
  **Connect to Server** action. It does not trigger discovery, a host scan or a
  periodic probe. Discovery remains the separate, user-initiated command governed
  by ADR-0012 and MS-209.

### Remote GVFS and device launches

A remote URI is an explicit user request to open that location. The launch
classification validates its syntax and allowed scheme; it does not mount, stat
a remote path or block the UI/bus thread. The owning process resolves the
location on the auxiliary worker through the existing `AuxReq::Gvfs` or
`AuxReq::Device` path (or an equivalent bounded worker request):

- an already-mounted GVFS directory is found on the worker and the launch opens
  that local GVFS directory in an ephemeral tab;
- an unmounted `smb://`, `sftp://`, `dav://`, `davs://` or `ftp://` location is
  mounted with the existing bounded `gio mount` helper on the worker; the
  resulting local GVFS directory is opened in an ephemeral tab;
- `mtp://`/`gphoto2://` is routed to the existing device worker only for a
  current activation root/mount, and the resulting mount directory is opened in
  an ephemeral tab; and
- while a mount is pending, the tab shows a loading/connecting state; on failure,
  timeout or unavailable helper it shows the bounded diagnostic with no fake
  local path and no successful-looking empty directory.

Credentials remain entirely with GVFS, the desktop keyring and the device stack.
Millscale does not read, store, print or pass a password, and the `gio`/device
helpers are spawned without a shell. The existing bounded output and 25-second
timeout remain. No automatic mount, discovery or retry loop may run at startup or
in the background.

### Browseable Trash tab

The modal Trash overlay is replaced as the primary Trash surface by a virtual
Trash tab. `trash://`, the sidebar Trash item and the existing Open Trash command
open that tab. A transitional implementation may keep the overlay callable while
parity is being built, but the final surface must have one action pipeline; the
overlay must not remain a parallel path for restore, permanent deletion or empty.

The Trash tab:

- lists home and reachable per-mount Trash entries with the original location,
  deletion date, size and type; it preserves raw original path bytes for the
  action even when the display is lossy, and it reports malformed or unsafe
  records instead of making them actionable;
- supports the standard sort fields, direction, folders-first, filtering,
  selection and multi-selection through the shared tab model;
- supports Quick Look and Properties for trashed entries, with all reads on the
  worker and bounded; Properties is read-only for a trashed entry (no mode/owner
  editor), and Quick Look never follows a symlink out of Trash;
- routes Restore and Restore to through the existing restore engine, retaining
  the conflict workflow, path-confinement checks, missing-parent rules and
  per-mount `restore_prefix` restrictions;
- routes Delete Permanently and Empty Trash through the existing Trash deletion
  engine, with the explicit action and ADR-0014 confirmation policy (the dialog
  is shown when `confirm_operations` is enabled and states irreversibility);
  Empty Trash remains the documented home-Trash operation and the mounted entries
  are deleted individually; and
- performs no `.trashinfo`, directory, size or symlink read on the UI thread and
  preserves the existing bounded enumeration cap and atomic-info invariants.

`trash:///name` may select a uniquely matching entry for an item-level
`ShowItems`/`ShowItemProperties` request; otherwise the Trash root opens and the
miss is reported. It never resolves a name outside the listed Trash entries.

### D-Bus and desktop integration

The existing `org.millscale.Millscale` `Open` method and the FileManager1
`ShowFolders`/`ShowItems`/`ShowItemProperties` methods accept the accepted URI set.
Virtual roots open the corresponding tab; a local file or resolvable Trash item
selects the requested entry. Unsupported, unsafe or malformed URIs are rejected or
ignored without echoing a secret, using the same rule as the CLI. Remote
resolution and mounting are deferred to the worker; the service thread only
validates and posts a launch.

The installed desktop entry adds `x-scheme-handler` MIME types for the accepted
file-manager schemes (`trash`, `recent`, `computer`, `network`, `smb`, `sftp`,
`dav`, `davs`, `ftp`, `mtp`, `gphoto2`), in addition to the existing
`inode/directory` and `x-scheme-handler/file`. It does not register `http`,
`https`, `javascript`, `data` or any other scheme and does not set
`DBusActivatable`. This registration is required for Cinnamon Places and
`xdg-open` parity; users can still override a scheme association with normal
desktop tools.

## 5. Rationale

A typed virtual location is the only representation that keeps the tab model's
selection and view features without inventing filesystem paths. The existing
modules already provide bounded worker-backed reads and the safety rules; this
record ties them into the shared listing instead of adding another modal UI.
Using the existing Trash engine preserves the deletion policy while making
`trash://` a real location. A remote launch mounting through GVFS is the same
user-invoked operation as Connect to Server, merely initiated by the URI; it avoids
a native protocol stack and keeps credentials in the desktop stack. Explicitly
rejecting unsafe schemes and not echoing secrets keeps the desktop integration
from becoming a new trust boundary. Not persisting virtual tabs avoids turning
transient remote/Trash state into session data that can be stale or misleading.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0032-C01 | Only the accepted scheme allowlist above is routed. `http(s)`, `javascript:`, `data:`, remote `file://` authorities, malformed URIs and every other scheme MUST be rejected with exit code 2 and a diagnostic; a secret-bearing URI MUST NOT be echoed. | V01 |
| ADR-0032-C02 | A virtual location MUST be a typed location, never a synthetic local path. Generic path-based file operations MUST NOT run on virtual rows; every action revalidates row identity and reports stale rows. | V02 |
| ADR-0032-C03 | Recent, Computer, Network, Trash and remote mounting/listing work MUST run on a worker, with no UI-thread filesystem, GVFS, device or `.trashinfo` I/O. | V03 |
| ADR-0032-C04 | A remote URI mount MUST occur only after an explicit launch or user action, through the bounded GVFS/device helper path, without a shell and without background discovery or retries. Credentials are never read, stored, passed in argv or logged. | V04 |
| ADR-0032-C05 | The Trash tab MUST use the existing Trash engine and preserve ADR-0009: per-mount `.Trash-$UID` handling, atomic `.trashinfo`, path confinement, symlink semantics, bounded reads, restore conflicts and no silent permanent fallback. Delete Permanently and Empty Trash are explicit actions under ADR-0014. | V05 |
| ADR-0032-C06 | Virtual locations MUST NOT be written to the session or workspace record; external/handler tabs remain ephemeral. No virtual location is represented by a fake `file://` or local path in stored state. | V06 |
| ADR-0032-C07 | The desktop entry MUST register only the accepted file-manager schemes and MUST NOT enable `DBusActivatable`. Desktop metadata must validate. | V07 |
| ADR-0032-C08 | No C/C++ protocol, GVFS-binding or FFI library may be added; remote access uses the already documented `gio`/device helper path or an existing pure-Rust interface. | V03, V04 |
| ADR-0032-C09 | Tests MUST use explicit temporary XDG, Trash, XBEL, mount/device fixtures and a private bus; no test may touch the operator's real home, Trash, recent list or mounts. | V01–V06 |

## 7. Consequences and trade-offs

### Positive consequences

- Cinnamon Places, `xdg-open` and other file-manager URI launchers can reach
  Millscale for the accepted file-manager locations instead of Nemo.
- Recent, Computer, Network and Trash share the normal tab interaction model,
  including sorting, filtering, selection and Quick Look/Properties.
- Trash becomes a browseable location while the recovered-file deletion policy,
  per-mount Trash semantics and conflict handling remain in one engine.
- Remote launch uses the same GVFS/keyring path as Connect to Server, so no new
  credential store or protocol client is introduced.

### Negative consequences and risks

- The remote-launch path can show a GVFS/keyring prompt and take up to the existing
  timeout; the loading tab must make that visible rather than freezing the UI.
- More URI surfaces mean more validation and secret-redaction test cases. The
  allowlist and generic diagnostics are security requirements, not optional.
- Not persisting virtual tabs means a session restore drops a Trash/Recent/remote
  tab. That is deliberate for this decision and can be revisited with a later ADR
  if durable virtual locations are wanted.
- Retiring the modal Trash overlay removes a familiar, smaller surface. The tab
  must keep every action and state, including the empty state, unavailable mount
  state and empty-home-Trash scope, before the overlay is removed.
- Registering scheme handlers gives Millscale the `xdg-open` role for those
  schemes; this is reversible with `xdg-mime` but is a wider default than
  `inode/directory`. The accepted list excludes web/data schemes.
- The initial 1,000-entry Recent bound may hide older entries; the sidebar's
  10-entry bound is deliberately not raised by this record.

### Compatibility and product behavior

Local paths and local `file://` launches are unchanged. `trash://` changes from a
modal overlay to a tab, and the Trash command/sidebar item follow it; the docs and
`CHANGELOG.md` must state this. Previously rejected remote and virtual schemes now
work; previously unsupported schemes still exit 2. The desktop entry gains scheme
handlers for the accepted set. No existing configuration, session or Trash record
format is migrated; virtual tabs are omitted from saved sessions. The Trash view
uses the existing `Empty Trash` scope (home Trash only), and the dialog must keep
that scope visible.

## 8. Security, privacy and data integrity

URI validation is an allowlist. A remote target containing `user:password@` is
rejected before any logging or process spawn, and every error path for a rejected
target must avoid echoing the raw authority or the password. The helper is
spawned with an argv array and no shell; the existing bounded stdout/stderr caps
and deadline apply.

A remote mount is only started by an explicit launch or the existing Connect to
Server action. There is no startup scan, background retry or discovery, and no
credential is stored in Millscale configuration or passed in argv. `mtp://` and
`gphoto2://` are accepted only for a currently listed device root or an existing
GVFS mount, preventing an arbitrary remote target from being handed to the device
helper.

Trash metadata is untrusted input. The tab relies on the existing engine's
percent-decoding, original-path validation, per-mount prefix confinement, atomic
`.trashinfo` write/remove, same-filesystem rename and symlink (`lstat`) rules.
Malformed records are reported and not actionable. Virtual row actions revalidate
identity before use, so a stale Trash entry cannot be restored to a path another
process replaced. No UI-thread read of `.trashinfo`, Trash contents or remote
paths is introduced.

## 9. Performance, memory and operational implications

Every virtual listing has an explicit worker and bound. Recent input is capped at
1 MiB and the tab at 1,000 entries; Trash enumeration keeps the existing 10,000
entry cap; Computer/Network reuse the existing device/mount bounds and merge
duplicates; remote mounting keeps the existing 25-second deadline and output cap.
No virtual location is probed at startup. A pending remote mount occupies one
auxiliary request and one loading tab, not the UI thread.

Virtual rows add a small typed identity/action record per row; metadata and size
reads remain on the worker. Sorting, filtering and selection use the in-memory
tab model. Trash size information keeps the existing non-recursive directory
behaviour (directories report 0), and Quick Look/Properties bounds are unchanged.
No benchmark result is claimed until the implementation measures the listing
latency and memory for a bound-sized fixture.

## 10. Implementation, migration and recovery

Affected boundaries:

- `crates/millscale-gui/src/ipc.rs` — accept the URI grammar, add typed virtual and
  remote launch entries and preserve exit-code-2/secret-redaction behavior;
- `crates/millscale-gui/src/app.rs` and `model.rs` — typed tab locations, virtual
  rows, actions and session exclusion;
- `crates/millscale-gui/src/work.rs`, `gvfs.rs`, `devices.rs`, `mounts.rs` and
  `recents.rs` — worker requests, bounded recent listing and remote/device
  resolution;
- `crates/millscale-gui/src/ops.rs` and `render.rs` — Trash tab engine calls,
  Quick Look/Properties presentation and the retired overlay path;
- `contrib/millscale.desktop`, `contrib/millscale.spec` and
  `scripts/build-deb.sh` — scheme handlers and packaging validation;
- `docs/desktop-integration.md`, `docs/installation.md`, `docs/file-operations.md`,
  `docs/getting-started.md`, the man page and `CHANGELOG.md`; and
- tests in `ipc.rs`, the headless GUI harness and the private-bus integration
  tests, using explicit temporary roots.

There is no data migration. The session writer must ignore virtual tabs rather
than invent a path. The Trash overlay's removal is part of the final
implementation, not a separate format migration. Rollback is removal of the new
routes/surfaces; existing local and Trash record formats remain compatible.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01, C09 | Unit tests for every accepted scheme, root variants, malformed/authority forms, remote `file://`, `http(s)`/`javascript`/unknown schemes and password-bearing `smb://user:secret@host/share`. | Accepted schemes route; rejected forms exit 2; the error text never contains the secret. | Planned |
| V02 | C02, C06 | Headless tab tests with explicit temporary XDG roots and fixture data: open Recent, Computer, Network and Trash; exercise sort/filter/selection; make a row stale and verify refusal; save/load a session and verify no virtual location is written. | Correct rows and actions; stale rows reported; no fake paths; saved session contains local tabs only. | Planned |
| V03 | C03, C04, C08 | Worker-routing tests with fake `gio`/device helpers and a fake recent/mount fixture; verify UI stays responsive while a mount is pending, the child receives argv without secrets, and no UI thread performs the read. | Work runs on the auxiliary worker; no credential in argv/log; bounded failure/timeout. | Planned |
| V04 | C04, C09 | Remote launch tests for already-mounted, mount-success, mount-failure and timeout cases; inspect logs and commands for secrets. | Mount only after a request; success opens the local GVFS path; failure shows a diagnostic without a fake path. | Planned |
| V05 | C05, C09 | Trash tab tests for restore (success, conflict, missing parent, per-mount confinement), permanent delete, empty Trash, malformed records, symlinks, non-UTF-8 paths, stale entry and read-only/unusable roots. | All actions use the existing engine; stale/unsafe rows refuse; no UI-thread Trash I/O; ADR-0009 invariants hold. | Planned |
| V06 | C07 | `desktop-file-validate`, `appstreamcli validate --no-net` and an inspection of the installed `MimeType`/`DBusActivatable` fields. | Entry validates; only accepted schemes are registered; no `DBusActivatable`. | Planned |
| V07 | C09 | Full gate and headless GUI suite; review for any real-home/Trash/XBEL/mount access in tests. | Gates pass; tests use temporary roots only. | Planned |

Live SMB/SFTP/WebDAV keyring prompts, a real MTP device, a real per-mount Trash
and a live Cinnamon Places click-through are not verified by these planned tests;
they belong to the Fedora 45 Cinnamon manual checklist and are not claimed here.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Amends | [ADR-0027](0027-desktop-file-manager-integration.md) | Extends the accepted launch contract beyond local `file://`/`trash://` and changes `trash://` from the modal overlay to a browseable tab. ADR-0027-C01–C06 remain binding; C04/C06 are not weakened. |
| Amends | [ADR-0012](0012-network-storage-integration.md) | §3's "unmounted URI is not a fake connection" is changed for an explicit URI launch: the existing user-invoked GVFS mount helper may be invoked on the auxiliary worker. ADR-0012's OS-mounts-first, no-credential-store, bounded-work and no-background-discovery provisions remain. This record is the approval gate that ADR-0012 §3 requires. |
| Related | [ADR-0009](0009-trash-and-deletion-policy.md) | The Trash tab preserves the deletion engine and safety policy; the presentation changes, not the policy. |
| Related | [ADR-0014](0014-operation-confirmation-is-opt-in.md) | Confirmation remains opt-in; permanent actions remain explicit and are never a silent fallback. |
| Related | [ADR-0024](0024-search-results-virtual-listing.md) | Supplies the typed virtual-row and identity-revalidation pattern; search itself is unchanged. |
| Related | [ADR-0004](0004-performance-safety.md), [ADR-0006](0006-decoder-worker-isolation.md), [ADR-0008](0008-window-placement-persistence.md), [ADR-0019](0019-pre-commit-quality-gate.md) | Worker isolation, session persistence, safety and gate constraints. |
| Implementation evidence | `crates/millscale-gui/src/ipc.rs`, `app.rs`, `model.rs`, `ops.rs`, `gvfs.rs`, `recents.rs`, `devices.rs`, `mounts.rs`, `render.rs`, `contrib/millscale.desktop` | Reviewed boundaries; no production change is made by this proposal. |
| Documentation | `docs/desktop-integration.md` (current explicit limits), `docs/file-operations.md` (Trash/Empty Trash scope), `docs/installation.md` | Must be updated with the implementation. |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-17 | Proposed | Coding agent | Phase 0 architectural impact assessment for the virtual-location and browseable-Trash workstream. |
| 2026-12-17 | Accepted | Steven Hildreth (maintainer) | Explicit maintainer approval of ADR-0032 in the DSH session; the constraints in §6 become binding. |

Steven Hildreth accepted this record on 2026-12-17. Production code for the URI
routing, virtual tabs and Trash tab may now land within the constraints in §6;
the record remains binding unless amended or superseded.

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. No production code, tab model, scheme
handler or test has been added yet.

Outstanding implementation decisions:

- the proposed default Recent cap (1,000) and the proposed desktop-entry scheme
  registration list;
- whether the Trash overlay should be removed in the same change as the Trash tab
  or remain callable during a short transition;
- whether a later change should persist virtual locations in sessions/workspaces;
- the exact item-level `trash:///name` selection semantics if callers pass entry
  URIs beyond the root; and
- live verification of GVFS keyring prompts, per-mount Trash and devices, which
  needs the Fedora 45 Cinnamon checklist.

No result is claimed for those items until the implementation and evidence exist.
