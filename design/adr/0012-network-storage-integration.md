# ADR 0012 — Network storage through OS mounts first, bounded discovery later

- Status: partially accepted (Session 07 mounted locations); discovery and connection UI remain
- Date: 2026-11-28
- Related: R24, MS-208, MS-209, MS-032, MS-040, ADR 0001, ADR 0004
- Supersedes: none
- Proposed amendment: ADR 0032 (pending acceptance) adds an explicit-launch URI route to the existing GVFS mount helper; see §3. This record remains binding until that proposal is accepted.

## Context

Millscale's Devices list is built from `/proc/self/mounts` but admits only local
filesystems, so mounted SMB/NFS shares are invisible and there is no Network
section. The requirement asks users to discover, connect to, browse and bookmark
network storage (SMB/CIFS and NFS first), with manual entry always available,
bounded/cancellable discovery, secure credentials and no UI freeze on slow or
disconnected shares.

The PRD already says mounted SMB/NFS browsing is in scope and a native protocol
implementation is not required. Writing an SMB or NFS client would be a large,
security-sensitive protocol stack that bypasses the kernel's mount, cache,
credential and permission model. The product also forbids mandatory dependencies
and plugin runtimes, and "no unexpected network traffic".

## Decision

1. **Operating-system mounts are the supported connection mechanism.** Millscale
   browses ordinary filesystem paths. The Network section lists existing mounts
   whose filesystem type is `cifs`, `smb3`, `nfs`, `nfs4`, `fuse.sshfs` (plus a
   user-configurable allowlist), and reachable `/run/user/$UID/gvfs` mounts when
   present. Local filesystems stay in Devices. Manual absolute mount paths are
   always accepted.
2. **No credential store, no secrets in the application.** Authentication is
   delegated to the kernel mount helper, GVFS or the desktop's credential stack.
   Millscale does not read, write or prompt for passwords itself; passwords never
   appear in `config`, argv, logs or diagnostics. Diagnostics continue to redact
   paths unless the user explicitly exports them.
3. **An unmounted URI is not a fake connection.** If a user enters `smb://server/
   share` that is not already mounted, Millscale explains that the location must be
   mounted by the desktop/OS and offers a documented, user-invoked system helper
   only if the maintainer approves that helper at implementation time. It does not
   spawn a privileged or interactive mount behind the user's back.
4. **Mount enumeration is bounded and asynchronous.** Reading `/proc/self/mounts`
   is cheap; probing whether a mount point is reachable can block. Enumeration and
   any `stat`/read of network mounts run on worker pools with per-mount
   backpressure and abandonment bounds. The existing rule that a hard NFS operation
   may remain blocked in the kernel is stated in the UI as stale/unavailable; other
   panes remain interactive.
5. **Discovery is a separate, later, user-initiated action.** MS-209 (M4) may add
   mDNS/SMB host browsing or a bounded helper, but only with an explicit action, a
   documented time bound, cancellation, no periodic/background scanning and
   ephemeral results. Manual entry is never disabled. No credentials are sent by
   discovery.
6. **No general protocol-provider framework.** If a native first-party provider is
   ever justified by measured need, it must fit the same `millscale-io` safety and
   worker contracts and must not become a plugin runtime. The current decision is
   deliberately narrower: kernel mounts first, no SMB/NFS client in this milestone.
7. **Bookmarks and network paths.** Remote paths are ordinary absolute paths for
   bookmarks and navigation (MS-109). An unavailable remote bookmark uses the same
   visual treatment as an unavailable local one; it does not trigger a blocking
   mount attempt at startup.

## Consequences

- Users get network browsing without a new protocol stack, password store or
  privileged helper, and mount permissions/caching remain the system's.
- The Network section can only show what the OS has mounted. Users who expect
  Millscale to mount shares must use their desktop's connection UI. This limitation
  is documented, not hidden.
- Discovery is not part of the initial delivery; M3 delivers mounted locations and
  manual paths. That is an explicit deferral with a backlog ID, not a silent gap.
- Slow-mount behaviour is an acceptance dependency on MS-032/MS-040 evidence; a
  network feature cannot claim responsiveness while the foundation still lacks the
  isolation proof.
- No credential can leak because none is handled; the remaining risk is path/log
  exposure, covered by existing diagnostics redaction.

## Alternatives rejected

- **Bundle a native SMB/NFS client crate:** large dependency/security surface,
  duplicates kernel/desktop behaviour, and contradicts the PRD's stated boundary.
- **Shell out to `smbclient`/`mount` with credentials:** password in argv,
  interactive prompts, external runtime dependency and unpredictable privilege
  behaviour.
- **Store credentials in `config` or a Millscale keyring:** duplicates the desktop
  credential stack and creates a new secret at rest.
- **Scan the network at startup for convenience:** unexpected traffic, battery/
  privacy cost and unbounded latency; violates the "no unrequested network traffic"
  principle.
- **Discover once and cache results as mounts:** stale, misleading and writes
  configuration the user did not approve.

## Verification

- Mount fixture: synthetic `/proc/self/mounts` parser tests for local/network/
  duplicate/escaped mount-point names; configured allowlist; GVFS path presence.
- Credential audit: written `config`/logs/argv contain no password field; a fake
  credential-bearing URI is rejected or passed only as an inert path, and is not
  logged.
- Slow-mount harness: delayed worker responses prove the UI and a second pane stay
  responsive, with a reported abandonment bound. Evidence must be real commands and
  observed latency, not an assertion.
- MS-209 (if approved): explicit-action, cancel, timeout, empty result and
  no-post-cancel-work tests; manual entry remains available in every failure case.
- Reference-host manual run against an existing mounted share, reported with the
  mount type and redacted path. No personal server data is committed.
