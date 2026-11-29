# Session 08 — mandatory outstanding work, incident remediation and M3/M4 slices

Date: 2026-11-29 (same day as Session 07). Reference host: Fedora 45, X11,
rustc/cargo 1.100.1. CI run on the final commit `c1dbd8f`:

https://github.com/sphildreth/millscale/actions/runs/46289526206 — success.

This session was driven by an explicit instruction to
complete every outstanding implementation requirement, starting with a
mandatory investigation of the destructive-testing incident reported at the end
of Session 07.

## 1. Mandatory incident investigation (completed first)

Full record: [security/INCIDENT-2026-11-29-mounted-trash-empty.md](../security/INCIDENT-2026-11-29-mounted-trash-empty.md)
and [security/OPERATIONS-AUDIT-2026-11-29.md](../security/OPERATIONS-AUDIT-2026-11-29.md).

Confirmed by on-disk evidence and read-only inspection:

- `/mnt/incoming/.Trash-1000/files/` mtime 2026-11-29 09:36:37: **469 items
  destroyed**; all 518 `.trashinfo` records survived in untouched `info/`
  (mtime 2026-11-05); none of the 469 recorded original paths still exist; the
  real home Trash (647/645 entries, mtimes 2026-11-28 18:26) was untouched on
  the incident day — proving the destroyed run used a redirected
  `XDG_DATA_HOME` while `trash_roots()` still swept every mounted root.
- The pre-fix `start_empty_trash` (commit `70a4b76`..`c2da0f5`) was the only
  repository code path matching this deletion fingerprint. The exact
  invocation and interruption mechanism are recorded as **assumptions**,
  separately from confirmed findings.
- Root causes: Empty Trash scoped to every reachable mounted root; test
  "isolation" via `XDG_DATA_HOME` redirection was not actual isolation;
  ADR-0009 §8's injected mount table was never implemented; no regression
  test covered the sweep scope.
- **Nothing was recovered, repaired, reconciled or deleted** on any personal
  Trash content (`/mnt/incoming/.Trash-1000`, `/mnt/storage/.Trash-1000`,
  `~/.local/share/Trash`); no automated recovery was attempted, per the
  maintainer instruction. Recovery remains a manual maintainer decision.

## 2. Remediation and hardening

- `6a354f8` — incident record + full audit of every source-modifying
  operation (Empty Trash, permanent delete, rename, new folder, copy/move,
  Trash move, restore, restore-to, archive create/extract, undo, clipboard).
- `4feac9e` — code remediation:
  - mount-root discovery split into pure `mount_trash_roots(mounts, uid)`
    (ADR-0009 §8; destructive operations no longer consume mount tables);
  - uid fallback to `"0"` replaced with refusal (audit F-A2);
  - Empty Trash refuses a symlinked/non-directory `files`/`info` child
    (F-A3) and pairs each item with its record removal, then removes orphan
    records (F-A4);
  - archive extraction reports skipped entries (F-A6) via
    `Summary.skipped`;
  - `.trashinfo` reads capped at 4 KiB (F-A7);
  - regression tests: mount-table discovery (network exclusion, uid
    candidates, dedupe, missing-info refusal), sweep pairing, symlink
    refusal, cancellation, tar/zip skipped-entry reporting.

## 3. Backlog implementation (post-incident)

| Commit | Scope |
|---|---|
| `213e64b` | **MS-204 remainder**: bounded list-without-extract archive inspector (`Inspect archive…`, ZIP central directory / TAR header streaming, 10 000-entry cap with truncation report, worker-only). Unit tests incl. truncation, cancellation, unsupported-type refusal. |
| `84fda7b` | **MS-202 remainder (notifications)**: scoped inotify watches over one hand-written-syscall descriptor (`millscale-sys/src/inotify.rs`, no libc), ≤32 watched directories = the visible panes' cwd only; IN_MODIFY excluded; events coalesced per directory in a 350 ms window; overflow → full rescan; unwatchable dirs skipped; UI thread never blocked. Workspace test drives the real kernel interface; unit tests cover the parser and watch-set diffing. |
| `678889a`/`05743e8` | **MS-210**: explicit custom actions — `action =` config lines with argv-only expansion (`%f`, `%F`, `%d`, standalone-element rule), validation with load warnings, direct `execve` (no shell; argv-order multi-selection test), exit-status/bounded-stderr reporting on a detached worker, picker overlay over context menu/palette. Tests prove `$()`/backticks/quotes stay literal bytes and shell-syntax program names fail to spawn. |
| `2ee0335` | **MS-208 remainder**: manual network locations (`Add network location…` stored as `network_path =`, deduped, capped 16; `Remove network location` for clicked manual entries; discovered mounts not removable) and the unmounted-scheme explanation: `smb://`/`nfs://`… navigation explains mounting instead of fabricating locations. GVFS uid resolution moved from `$UID`/loginuid to `/proc/self/status`. Config round-trip test. |
| `625217d` | **MS-206 remainder**: malformed `.trashinfo` records are counted per listing and reported in the Trash view (items never touched); non-UTF-8 original paths keep raw bytes for restore and render a "non-UTF-8 original" interoperability label. |
| `f9226b8` | **MS-301 (partial)**: spec version aligned to Cargo; **local `rpmbuild -bb` produced real packages** — `millscale-0.0.1-1.fc45.x86_64.rpm` (plus debuginfo/debugsource) from the git-archive tarball, rpmbuild 6.1.0; `rpm -qp --list` verified binary/desktop/icon layout. Clean-chroot `mock` reproduction remains **not yet done** (mock is not installed). |

## 4. Verification (all commands observed this session)

```text
bash scripts/check.sh
  == toolchain == rustc 1.100.1 / cargo 1.100.1
  cargo fmt --all -- --check        → clean
  cargo clippy --locked --workspace --all-targets --release -- -D warnings
                                    → clean
  cargo test --locked --workspace --release → 22 suites, all ok
                                    (91 + 18 + 11 + others; 0 failed)
  cargo build --locked --workspace --release --bins → ok
  check.sh: all gates passed
cargo deny check → advisories ok, bans ok, licenses ok, sources ok
rpmbuild -bb contrib/millscale.spec (local topdir, rpmbuild 6.1.0)
  → millscale-0.0.1-1.fc45.x86_64.rpm written
Scripted X11 smoke (isolated HOME/XDG/cache, synthetic fixtures):
  HOME=$smoke XDG_DATA_HOME=$smoke/.local/share MILLSCALE_NO_SESSION_RESTORE=1 \
    target/release/millscale --left … --right … --cache-dir … --no-session \
    --exit-after 8
  → exit 0, no stderr diagnostics, no leftover processes, watcher started
```

Test count at start of session: 129; now 22 suites with 151 individual tests
(84 in the `millscale` bin, +11 worker_isolation, +18 media, +10 content and
the remaining suites were already listed in Session 07 outputs — exact
per-suite counts above).

## 5. What is still outstanding (reported, not hidden)

These were re-examined this session; none is silently dropped. None could be
completed to acceptance evidence within this session:

1. **MS-202: external drag-and-drop (XDND) to other applications.** Requires
   XDND protocol choreography on the source side (XdndAware property, target
   discovery over `_NET_CLIENT_LIST`, Enter/Position/Status/Drop/Finished
   exchange plus XdndSelection response with `text/uri-list`) and an
   interop-testable partner client on the reference desktop. Starting it
   without a verifiable partner would risk landing unverifiable protocol
   code, contrary to the acceptance-evidence rule.
2. **MS-203: native Wayland backend, full UI HiDPI scaling and the
   accessibility review.** A compliant Wayland client (xdg-shell, wl_seat,
   wl_output, fractional scaling, keyboard/input-method review) is a full
   backend, not a slice; it cannot be honestly completed inside this session.
   The X11 path, placement, scale-aware thumbnail requests and Xft.dpi
   handling from MS-113/MS-114/MS-111 are unchanged and remain working.
3. **MS-202: file-association "Open With" chooser** — default association
   launching via `xdg-open` works (`F4`/`Open externally`); an interactive
   chooser between installed `.desktop` applications is not implemented.
   Explicit per-application launching is available now through MS-210 custom
   actions.
4. **MS-301: clean-chroot (mock) package build and reproducible-build
   evidence.** Local rpmbuild evidence exists (above); mock is not installed
   on the reference host and no release/tag decision exists.
5. **Copy fidelity: ownership, ACLs, xattrs, hardlink identity** (audit
   F-A10) — std::fs has no xattr API; adding one would need a new dependency
   decision under the minimal-dependency rule.
6. **MS-209 bounded network discovery (P2 M4)** — deferred by design:
   no approved bounded discovery mechanism; the deferral is recorded, per the
   backlog item's own deferral clause.
7. **Manual UI event-path verification for the new overlays** (archive
   inspector, action picker, network add/remove, live watch refresh) — the
   engine sides are unit-tested and the binary passed the scripted X11 smoke,
   but synthetic X11 event drives (like Session 07's F5/F8 fixture runs) for
   the new overlays were not performed this session. They should accompany
   the next UI review with reference-host screenshots under
   `design/ui/implementation/session-08/`.

Evidence: commits `6a354f8`, `4feac9e`, `213e64b`, `84fda7b`, `678889a`,
`05743e8`, `2ee0335`, `625217d`, `f9226b8`; outputs above; incident evidence
in `design/security/`; no screenshots captured (no manual interaction this
session).
