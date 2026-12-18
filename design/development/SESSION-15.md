# Session 15 — Fedora 45 Cinnamon default-file-manager parity, Phase 0

Date: 2026-12-17. Base commit: `436b2c9` (release 2026.12.16). Reference target:
Fedora 45, Cinnamon, X11, with Wayland parity where the platform exposes it.
Maintainer instruction: close the remaining integration, URI, desktop-parity and
verification/deployment gaps so Millscale can replace Nemo as the default file
manager, following the repository ADR policy.

This is the Phase 0 audit and decision record. **No production code, packaging,
CLI flag, service file, desktop handler, verification script or checklist was
implemented in Phase 0.** ADR-0031, ADR-0032 and ADR-0033 were proposed and then
explicitly accepted by the maintainer on 2026-12-17 in the DSH session. The
implementation phases may now proceed within the accepted constraints.

## 1. Documents and records reviewed

Read before editing:

- `AGENTS.md`, `README.md`, `CHANGELOG.md`;
- `design/PRD.md`, `design/SPEC.md`, `design/IMPLEMENTATION.md`,
  `design/PERFORMANCE.md`;
- `design/development/ACCEPTANCE-MATRIX.md`;
- `design/adr/README.md`, `design/adr/0000-template.md`;
- ADR-0004, ADR-0006, ADR-0008, ADR-0009, ADR-0012, ADR-0013, ADR-0014, ADR-0015,
  ADR-0018, ADR-0019, ADR-0024, ADR-0027 and the current index.

Source reviewed for the assessment: `crates/millscale-gui/src/{main,app,ipc,model,ops,render,x11,wayland,platform,gvfs,recents,devices,mounts,work}.rs`,
`crates/millscale-gui-lib/tests/filemanager1.rs`, `contrib/millscale.desktop`,
`contrib/millscale.spec`, `scripts/build-deb.sh`,
`scripts/test-desktop-integration.sh` and `scripts/check-packaging-rpm.sh`.

## 2. Architectural impact assessment by workstream

| Workstream | Affected crates/boundaries | Requirements and ADRs reviewed | Decision classification | ADR required? | Conflict / approval status | Planned verification |
|---|---|---|---|---|---|---|
| 1. D-Bus activation and headless service | `main` startup, `ipc` service, `App` window/worker construction; packaging service files; `docs/` | MS-23b/MS-23c; ADR-0027 (accepted), ADR-0004, ADR-0006, ADR-0008, ADR-0013, ADR-0019 | `new` — service lifecycle and a per-user FileManager1 opt-in are not authorized by ADR-0027 | Yes, ADR-0031 | Accepted 2026-12-17; ADR-0027-C04 (`DoNotQueue`) preserved, no package-wide FileManager1 name, no `%post` action | Private-bus cold activation, idle worker/window check, `DoNotQueue` conflict, helper round-trip, lifecycle re-activation, full gate |
| 2. Virtual URI schemes and browseable Trash | `ipc` classification, tab model, worker requests, Trash engine calls, sidebar/rendering, desktop entry, packaging | MS-23, R23, R24; ADR-0027 (accepted), ADR-0012 (accepted), ADR-0009, ADR-0014, ADR-0024, ADR-0008, ADR-0004/0006, ADR-0019 | `new` — the accepted launch grammar rejects non-local schemes and ADR-0012 requires an approval gate for the unmounted-URI helper; ADR-0027 documents the Trash overlay | Yes, ADR-0032; amends ADR-0027 and ADR-0012 | Accepted 2026-12-17; credential policy, ADR-0009 deletion policy and ADR-0014 confirmation stay unchanged | URI/secret/unsupported-scheme unit tests, headless virtual-tab tests with temporary roots, Trash restore/delete/empty tests, worker timeout/argv tests, desktop validation |
| 3. Window-system and desktop interaction parity | X11 source state machine, platform event interface, shared disposal plan; Wayland `xdg-activation-v1` implementation; docs | ADR-0027 (Wayland activation token/raise), ADR-0015 (accepted; X11 provision 5 says Copy-only), ADR-0009, ADR-0014, ADR-0004, ADR-0019 | Wayland raise: `none` (implementation of ADR-0027's accepted token/raise intent). X11 Move: `new`/`amending` ADR-0015 | Yes for X11 Move, ADR-0033; no ADR for the Wayland raise and the Cinnamon desktop-icon documentation | Accepted 2026-12-17; default Trash and explicit permanent opt-in preserved; incoming drags remain Copy-only | Wayland activation token/fallback tests; X11 XDND state-machine tests; live peer drag in the manual checklist |
| 4. Fedora 45 verification, packaging ergonomics and matrix hygiene | `scripts/`, `design/development/` checklist, packaging docs; no new product architecture | ADR-0019, ADR-0026, Fedora 45 Cinnamon requirements | `none` for the verification harness/checklist/deployment docs; IME follow-up is a separate decision requiring its own ADR if implemented | No ADR for scripts/docs; IME scope recorded as MS-213 follow-up | Accepted; all four workstreams implemented; live manual checklist pending | Script under private bus/temp XDG roots; manual checklist; `repro-rpm`/`check-packaging-rpm`; IME remains explicitly unimplemented |

## 3. Proposed decisions

- [ADR-0031](../adr/0031-dbus-activation-and-headless-service.md) —
  `--service` mode, packaged `org.millscale.Millscale.service`, and the explicit
  per-user FileManager1 switch. It amends ADR-0027's service lifecycle.
- [ADR-0032](../adr/0032-virtual-locations-and-trash-tab.md) —
  accepted file-manager URI locations, worker-backed remote GVFS/device launch,
  and the browseable Trash tab. It amends ADR-0027's launch grammar and ADR-0012's
  unmounted-URI provision.
- [ADR-0033](../adr/0033-x11-drag-move-negotiation.md) — outgoing X11
  `XdndActionMove` negotiation gated on `XdndFinished(success, Move)`, using the
  existing Trash-default/opt-in-permanent disposal. It amends ADR-0015 provision 5.

The single index in `design/adr/README.md` is updated. ADR-0027 records the two
proposed amendments and its qualification notes that they are not yet binding.
ADR-0012 and ADR-0015 are legacy records; their reciprocal amendment links will
be added when their proposed successors are accepted.

Approval status: **accepted 2026-12-17 by Steven Hildreth (maintainer)** through
explicit approval of each record in the DSH session. The acceptance is recorded
in each ADR's lifecycle history and in the ADR index. No agent accepted its own
proposal.

## 4. IME follow-up scope (not implemented)

IME support is not claimed and the existing `TEXT-*` matrix rows remain partial.
The workstream requirement allows documenting the exact scope instead of a
partial implementation; that is what this phase does. A separate backlog item,
MS-213, records it in `design/ROADMAP.md`.

What a future implementation would cover:

- **X11:** text-field input through a pure-Rust IME path — preferably an IBus
  D-Bus input context (`org.freedesktop.IBus`) using the existing `zbus`
  dependency, or an XIM protocol client if a later compatibility review selects
  it. It must route key events to the context, display preedit and commit text in
  Millscale's own text fields, tell the input method the cursor rectangle, enable
  the context only while a Millscale text field has focus, and keep candidate
  windows owned by the IME/desktop. No C/C++ IM library or FFI wrapper is
  permitted.
- **Wayland:** bind `zwp_text_input_manager_v3`/`zwp_text_input_v3` through
  `smithay-client-toolkit`/wayland-protocols and handle enable/disable,
  `preedit_string`, `commit_string`, `delete_surrounding_text` and cursor
  rectangle events for Millscale text fields. No C library or XWayland path is
  introduced.
- **Both:** consistent behaviour for path entry, rename/new-name fields, searches,
  dialogs and text editors; preedit must not be treated as committed text or
  stored in config; shortcuts must not steal IME keys; failures fall back to
  ordinary key input and are reported without blocking the UI thread.
- **Out of scope for the first item:** rendering or positioning candidate
  windows, IME configuration UI, full bidi editing, and changing the existing
  shaping/localization behavior.

The work needs its own architectural record before production code because it
adds a platform input interface and changes the text-field event architecture.
Until then the matrix stays explicit: IME preedit/commit is not implemented.

## 5. Verification performed in this phase

Phase 0 changes only ADR and planning records. The commands run and their observed
results:

- `python3 scripts/adr-check.py` → `adr-check: OK — 33 records (17 legacy, 16
  templated); index complete`.
- `python3 scripts/do-precheck.py` → `PASS: Millscale pre-commit gate (11/11
  gates) in 146.5s.` with `locked tests: 937 tests passed` and `release build:
  release binaries built` (final rerun after the documentation-only verification
  notes were appended).
- `bash scripts/test-desktop-integration.sh` → the existing
  `filemanager1_methods_publish_the_expected_launch` test passed:
  `test result: ok. 1 passed; 0 failed; 0 ignored`.
- `bash scripts/check-packaging-rpm.sh` inside a disposable `fedora:latest`
  (Fedora 45) container with the current pre-commit source tarball →
  `check-packaging-rpm: PASS (/work/target/package-rpm/RPMS/x86_64/millscale-2026.12.16-1.fc45.x86_64.rpm)`;
  RPM `%check` ran `desktop-file-validate` and `appstreamcli validate --no-net`
  (validation successful, one pedantic note). The package payload was unchanged
  by these docs/ADR edits.

The live Fedora 45 Cinnamon Preferred Applications, Nemo coexistence, USB/MTP,
SMB/SFTP keyring, `pkexec`, notification, IME and Wayland activation checks are
**not** verified here. They remain for the manual checklist to be added in
workstream 4.

## 6. Next action

ADR-0031, ADR-0032 and ADR-0033 were accepted on 2026-12-17. Proceed with:

1. implement Workstream 1 with the private-bus tests and packaging changes;
2. implement Workstream 2 with virtual-tab/Trash tests using temporary roots;
3. implement Workstream 3 (Wayland activation under ADR-0027, X11 Move under
   ADR-0033);
4. implement Workstream 4's verification script, manual checklist, deployment
   docs, matrix updates and the IME follow-up record.

Each implementation phase must update `CHANGELOG.md` under `[Unreleased]`,
`docs/` and `design/development/ACCEPTANCE-MATRIX.md`, and run the pre-commit
gate before its commit.

## 7. Workstream 1 implementation (2026-12-17)

Approved by ADR-0031 and implemented as one cohesive change:

- `--service` in `main.rs`/`app.rs`: a pre-window service bootstrap acquires
  `org.millscale.Millscale` and FileManager1 with `DoNotQueue`, blocks on the
  service channel until the first request, then constructs the GUI with handler
  semantics. A primary exits when its window closes; a FileManager1-only
  forwarder forwards to the primary and exits without creating a window.
- `ipc.rs` adds the service role, a notifier slot installed after the window is
  constructed, and the per-user `--install-filemanager1` /
  `--uninstall-filemanager1` helpers with conflict refusal, a creation marker and
  rollback. The helpers never touch a system directory and are never called by a
  package scriptlet.
- `App::new_with_ipc` installs the event-loop waker on a pre-acquired service.
- `contrib/org.millscale.Millscale.service` is installed by the RPM spec and
  Debian build script. No package installs a system-wide FileManager1 service.
- `docs/desktop-integration.md`, `docs/installation.md`, `contrib/millscale.1` and
  `CHANGELOG.md` describe the new modes and the explicit FileManager1 switch.
- Tests: three helper unit tests plus four private-bus integration tests
  (`filemanager1_methods_publish_the_expected_launch`,
  `cold_activation_serves_own_name_and_filemanager1`,
  `idle_service_has_no_decoder_workers_before_a_request` and
  `filemanager1_forwarder_does_not_replace_a_primary_millscale`). The
  desktop-integration script now builds the binary and passes
  `MILLSCALE_BIN`; observed `test result: ok. 4 passed; 0 failed`.

Observed on 2026-12-17: `bash scripts/test-desktop-integration.sh` → 4 passed,
0 failed, 1.18 s. `python3 scripts/do-precheck.py` → 11/11 gates, 943 tests
passed. `bash scripts/check-packaging-rpm.sh` inside a disposable Fedora 45
container, using a source tarball built from the staged tree → `check-packaging-rpm:
PASS`. The DEB built by `scripts/build-deb.sh` contains
`usr/share/dbus-1/services/org.millscale.Millscale.service`.

Not verified here: live Cinnamon Preferred Applications selection, a real Nemo
coexistence session, a real user-bus activation, and the window-close lifecycle
with a real display. Those remain on the Fedora 45 Cinnamon checklist.

## 8. Workstream 2 implementation (2026-12-17)

Approved by ADR-0032 and implemented as one cohesive change:

- `ipc.rs` now classifies local `file://`, `trash:`, `recent://`, `computer://`,
  `network://` and the validated GVFS/device schemes. Malformed, credential-
  bearing and unsupported URIs are rejected without echoing the secret.
  `Entry::Virtual` carries the typed location through the existing launch and
  Open plumbing; FileManager1 item/property methods accept the same locations.
- `Tab` has a typed virtual kind, typed `VirtualRow` identity/display fields,
  virtual sorting and a dedicated detailed renderer showing name, type,
  original/location, date and size. Virtual rows never enter generic
  path-based operations; the command allowlist blocks file mutations and
  generic drags. `Tab::begin_virtual` clears the previous local listing.
- Recent uses the bounded XBEL reader (1 MiB input, 1,000-entry tab cap) on the
  auxiliary pool. Computer/Network reuse the mount/device/gvfs worker readers.
  Trash uses the existing freedesktop engine through a new explicit-root list
  function; `.trashinfo` and file reads stay on workers. Trash listing keeps
  the 10,000-entry bound and reports malformed records as diagnostics.
- Trash is now a browseable tab: the sidebar item, `trash://` and `Open Trash`
  open it. Restore (original and to...), Delete permanently and Empty Trash use
  the existing operation pipeline; Enter restores selected rows and the Trash
  delete keys require the ADR-0014 confirmation policy. Quick Look/Properties
  read the trashed file's typed source path; generic rename/copy/move/archive
  actions are unavailable on virtual rows. Trash tabs are not serialized.
- Remote launches resolve/mount through the auxiliary pool and convert the
  pending tab to the returned local GVFS directory; the URI grammar accepts
  the device schemes only after validation and password rejection. The desktop
  entry registers the accepted file-manager scheme handlers.
- Docs and changelog updated: `docs/desktop-integration.md`,
  `docs/installation.md`, `docs/file-operations.md`, `docs/getting-started.md`
  and `CHANGELOG.md`.

Automated evidence added in this workstream:

- `ipc::tests::{supported_virtual_and_remote_schemes_classify,malformed_virtual_and_unsafe_uris_are_rejected}`
- `gvfs::tests::remote_validation_accepts_device_locations_and_rejects_passwords`
- `recents::tests::tab_reader_honours_its_explicit_cap_and_file_argument`
- `ops::tests::trash_listing_reports_typed_rows_and_malformed_records_from_explicit_roots`
- `app::tests::{virtual_launch_opens_typed_tabs_and_renders_rows,virtual_tabs_are_not_serialized_in_the_saved_session,trash_tab_restores_and_permanently_deletes_selected_entries,remote_launch_tab_becomes_local_after_worker_resolution}`

The tests use explicit temporary XBEL and Trash roots where those readers are
exercised; no test points them at the operator's home or Trash. The Trash tab
paint test uses the headless window. Live GVFS/SMB/SFTP/MTP mounts, per-mount
Trash and the Cinnamon Places/Preferred Applications click-through remain manual
Fedora 45 checks and are not claimed here.

Observed on 2026-12-17 for this workstream: `python3 scripts/do-precheck.py` →
`PASS: Millscale pre-commit gate (11/11 gates)` with 959 tests passed;
`bash scripts/test-desktop-integration.sh` → `4 passed; 0 failed`;
`bash scripts/check-packaging-rpm.sh` in a disposable Fedora 45 container →
`check-packaging-rpm: PASS`; the DEB built by `scripts/build-deb.sh` carries the
updated desktop entry with the accepted scheme handlers. The desktop entry's
`desktop-file-validate` run exited 0.

## 9. Workstream 3 implementation (2026-12-17)

**Impact assessment.** Reviewed AGENTS.md and the repository contract, ADR-0006
(worker isolation), ADR-0008 (window placement), ADR-0009 (Trash/deletion),
ADR-0012 (network storage), ADR-0014 (confirmation), ADR-0015 (drag-move source
disposal), ADR-0024 (search virtual rows), ADR-0027 (desktop file-manager
integration) and ADR-0033 (X11 drag move). Affected crates: `millscale-gui` only
(`wayland.rs`, `platform.rs`, `x11.rs`, `app.rs`). Boundaries: no worker,
D-Bus, persistence, protocol or package format change. ADR-0027 already
authorizes launch activation; ADR-0033 already authorizes outgoing X11 Move and
the recoverable-by-default disposal policy. No new ADR or policy change was
required, and no Accepted ADR was rewritten. The incoming target stays Copy-only.

Implementation:

- `wayland.rs` now binds `xdg-activation-v1` through SCTK 0.21
  (`ActivationState`/`ActivationHandler`) and submits a non-empty startup token
  to `activate` for the window surface. A missing protocol or token degrades to
  a no-op; the launch still opens the target tab.
- `platform.rs` and `x11.rs` thread `Option<&str>` through `Window::raise`.
  `App` stores the launch `startup_id` and consumes it on the first activation
  paint; X11 `_NET_ACTIVE_WINDOW`, stacking and input-focus behavior are
  unchanged. The headless test window records activation tokens and outbound
  XDND actions/answers so state-machine tests do not need a display server.
- X11 source drag state records the proposed and status actions. Modifier intent
  is read on X11 pointer/key events: no modifier or Ctrl proposes Copy, Shift
  proposes Move. A changed target or action sends a fresh XdndPosition. A
  disposal plan is queued only for an accepted, sent drop whose XdndFinished
  reports success with Move. Copy, failure, cancellation, timeout or a stray
  finished message leaves the originals untouched. Disposal uses
  `dnd_move_disposal`: recoverable Trash by default, permanent only for the
  explicit `Settings → Desktop → Drag-out move` opt-in. Incoming drags remain
  Copy-only.
- `docs/desktop-integration.md` now documents Cinnamon `nemo-desktop` ownership:
  Preferred Applications changes the folder-opening association, while desktop
  icons/context menus remain Cinnamon/Nemo-owned and can still open Nemo until
  the user disables desktop icons in Cinnamon Settings → Desktop. User docs for
  X11 Shift/Ctrl and the opt-in permanent policy were updated.

Automated evidence added:

- `wayland::tests::activation_token_requires_a_non_empty_launcher_value`
- `platform::tests::headless_window_raise_records_startup_tokens_for_backend_propagation`
- `app::tests::launch_startup_token_is_forwarded_to_window_activation`
- `app::tests::{x11_source_move_finished_requires_success_and_a_sent_drop, x11_outgoing_drag_uses_modifier_action_and_renegotiates, incoming_x11_drag_reply_stays_copy_even_when_the_source_requests_move}`

Manual check on 2026-12-17: a private-bus + headless Weston run started the
release binary with an isolated HOME/XDG runtime and a temporary fixture.
`GetConnectionUnixProcessID` for both `org.millscale.Millscale` and
`org.freedesktop.FileManager1` returned the app PID, and
`FileManager1.ShowFolders` succeeded. Weston advertised no
`xdg_activation_v1` global, and `WAYLAND_DEBUG=1` contained zero
`xdg_activation` requests, exercising the absent-protocol no-op path without a
crash. A compositor that advertises `xdg-activation-v1` was not available, so
token submission and the resulting focus change remain unverified.

Not verified here: a live Wayland compositor issuing/accepting an activation
token, focus changes under Cinnamon/Wayland, a live third-party X11 drag target,
real X11 modifier key events, or a live Trash/permanent disposal from a drag.
The drag tests inspect the queued plan and never touch the operator's Trash.

Observed on 2026-12-17 for this workstream: `python3 scripts/do-precheck.py` →
`PASS: Millscale pre-commit gate (11/11 gates)` with 971 tests passed;
`bash scripts/test-desktop-integration.sh` → `4 passed; 0 failed`;
`bash scripts/check-packaging-rpm.sh` in a disposable Fedora 45 container →
`check-packaging-rpm: PASS`. No package, tag or release was published.

## 10. Workstream 4 implementation (2026-12-17)

**Impact assessment.** Reviewed AGENTS.md, the acceptance matrix, ADR-0019
(packaging/deployment) and the MS-213 scope in this session. This workstream
changes scripts, tests and documentation only: no product architecture,
runtime dependency, worker, D-Bus or protocol change. No new ADR was required.
IME remains the already-recorded, explicitly unimplemented MS-213 follow-up
(pure-Rust X11 IBus/XIM or XWayland-free input context and Wayland
`zwp_text_input_manager_v3`/`zwp_text_input_v3`; separate ADR before
implementation). No matrix row for IME is promoted.

Implementation:

- `scripts/verify-fedora-cinnamon.sh` validates the installed payload (binary,
  desktop entry, AppStream metadata, own-name service file, man page and all
  nine hicolor icon sizes), runs `desktop-file-validate` and
  `appstreamcli validate --no-net`, invokes the isolated private-bus suite and
  smoke-launches `trash://`, `recent://`, `computer://` and `network://` under a
  temporary HOME/XDG tree. The GUI smoke step requires a display; the other
  checks do not. It never installs, masks, signs or publishes anything.
- `design/development/FEDORA-45-CINNAMON-CHECKLIST.md` records the live
  workstation checks: Preferred Applications, desktop-icon boundary, cold and
  running FileManager1, USB/MTP mounts, SMB/SFTP keyring, PolicyKit, desktop
  notifications, X11 Shift/Ctrl drag negotiation, optional Wayland activation
  and the IME gap. It distinguishes PASS from KNOWN GAP.
- `scripts/test-desktop-integration.sh` now uses a supplied `MILLSCALE_BIN`
  (for example the installed `/usr/bin/millscale`) instead of forcing a debug
  rebuild. The private-bus suite now also covers normal CLI single-instance
  forwarding and the `DoNotQueue` conflict when a mock process owns
  `org.freedesktop.FileManager1`.
- `docs/installation.md` and `docs/desktop-integration.md` document the
  multi-workstation workflow: one reproducible RPM, direct install or
  self-hosted signed DNF repository via `scripts/make-dnf-repo.sh`, per-user
  Preferred Applications/FileManager1 choices and the repository/signing
  boundary. Public COPR/PPA/Flathub publication remains maintainer-only.

The manual checklist is a document, not a passed live qualification. The
automated script was executed separately; see the evidence below.


Observed on 2026-12-17 for Workstream 4:

- Host: Fedora Linux 45 (Cinnamon), X11 session, extracted RPM payload
  (the package was not installed system-wide) and the host-built
  `target/release/millscale`. Command:
  `MILLSCALE_VERIFY_ROOT=<extracted-rpm-root> MILLSCALE_BIN="$PWD/target/release/millscale" bash scripts/verify-fedora-cinnamon.sh`.
  Result: `verify-fedora-cinnamon: PASS`; payload/metadata checks passed, 6
  private-bus tests passed, and `trash://`, `recent://`, `computer://` and
  `network://` smoke launches passed under isolated XDG roots.
- Disposable `fedora:45` container with the RPM installed
  (`millscale-2026.12.16-1.fc45.x86_64`) and `xvfb-run -a bash
  scripts/verify-fedora-cinnamon.sh`. Result: `verify-fedora-cinnamon: PASS`;
  payload/metadata checks passed, 6 private-bus tests passed, and the four
  virtual-URI launches passed. The container image's `tsflags=nodocs` required
  installing the RPM with `dnf --setopt=tsflags= install` so the man page was
  present.
- `design/development/FEDORA-45-CINNAMON-CHECKLIST.md` was created but the
  live hardware/desktop rows were not executed in this session. They remain
  IMPLEMENTED BUT UNVERIFIED in the acceptance matrix. IME remains the
  documented, unimplemented MS-213 follow-up.

Final Workstream 4 gate evidence on 2026-12-17:

- `python3 scripts/do-precheck.py` → `PASS: Millscale pre-commit gate (11/11
  gates)` with 971 tests passed.
- `bash scripts/test-desktop-integration.sh` → 6 passed; 0 failed.
- `bash scripts/check-packaging-rpm.sh` in a disposable `fedora:45` container
  with the WS4 source tarball → `check-packaging-rpm: PASS`.
- `bash scripts/verify-fedora-cinnamon.sh` → `verify-fedora-cinnamon: PASS` on
  the Fedora 45 Cinnamon X11 host with an extracted RPM root, and in a
  disposable `fedora:45` container with the RPM installed and `xvfb-run -a`.
  Both runs exercised the 6 private-bus tests and the four virtual-URI smoke
  launches. The manual checklist remains unexecuted.
