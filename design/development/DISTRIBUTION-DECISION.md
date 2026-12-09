# Official distribution inclusion: Debian, Ubuntu, Fedora and EPEL

Decision record, 2026-12-09. Scope: whether Millscale should pursue official
distribution packaging now, defer it, or rely on third-party signed channels.
This is an engineering decision, not a release authorization.

## Decision

**Defer official Debian/Ubuntu and Fedora/EPEL inclusion for the current CalVer
line.** The supported install paths are:

1. building and installing the local RPM/DEB described in `docs/installation.md`;
2. the signed third-party apt/dnf/Flatpak channels delivered by MS-26 once the
   maintainer publishes them.

Official inclusion remains a tracked follow-up. This decision authorizes no
upload, signing, tag or distribution-channel submission.

## Why defer

### Rust toolchain

- Millscale requires Rust **1.100** (`Cargo.toml` `rust-version`), because the
  sidebar probe uses `AtomicUsize::try_update` and the locked dependency set
  declares newer MSRVs.
- Debian 13 `trixie` ships `rustc 1.85.1`; Ubuntu 24.04 ships 1.75.x. A Debian
  source package cannot build with the distribution compiler today. Using a
  vendored rustup toolchain inside a distribution build is not acceptable for
  official archives.
- Fedora 45 has a suitable compiler, but Fedora packaging expects individually
  packaged Rust crates or an approved vendoring exception; the current dependency
  graph is large and changes often.

### Codec and patent policy

- The native media engine includes H.264, HEVC, VC-1 and WMV decoding paths.
  Fedora's patent policy excludes several of these codecs; Debian and Ubuntu
  reviewers would require a legal/codec decision, likely optional codec
  subpackages or removing decode support from the official build.
- Millscale deliberately has no FFmpeg runtime or external thumbnailer, so a
  distribution cannot simply point it at a system codec package.
- This needs a maintainer legal decision and a compatibility plan before a
  review request; it is not a packaging-file change.

### Maintenance and security response

- Official inclusion implies stable-branch maintenance, CVE response and
  rebuilds across supported distributions. A single maintainer with a
  fast-moving CalVer release cadence has not yet committed to that service
  level.
- The project's security model (worker containment, Trash/containment policy,
  decoder isolation) is documented, but no independent security signoff exists.

### What is already ready

- Repo-ready Debian and RPM packaging, AppStream metadata, man page, a vendored
  offline source tarball, lintian/desktop/AppStream validation and clean-container
  install/remove tests (MS-25).
- A written packaging policy and reproducible local artifacts (ADR-0026,
  `design/PACKAGING.md`).

Those reduce the future work to a compiler/toolchain review, a codec/legal
decision and a maintainer service commitment.

## Alternatives considered

| Alternative | Outcome |
|---|---|
| Pursue Debian/Ubuntu now with a vendored rustup build | Rejected: not acceptable to official archives; Debian 13/Ubuntu 24.04 cannot satisfy the MSRV. |
| Pursue Fedora/EPEL now | Deferred: compiler is available, but codec patent policy and crate/vendoring review remain; the same codec decision is required. |
| Ship only third-party signed channels and revisit official inclusion later | Selected: users get packages, and the project keeps control of codec and release policy. |
| Keep local packages only | Rejected as the long-term path; third-party channels are the minimum distribution promise. |

## Follow-up

- **MS-26** delivers and documents the signed third-party channels, key
  fingerprint and upgrade/rollback procedure.
- Revisit official inclusion when all of the following hold:
  1. Debian testing/unstable ships `rustc >= 1.100` (or the project can drop the
     MSRV with a measured, approved alternative);
  2. the codec/patent decision is recorded and an official build policy exists;
  3. a Debian/Fedora sponsor and a long-term maintainer/security-response
     commitment are in place.
- Track the codec decision as a separate item when the media roadmap is next
  revised; do not silently remove decode support from the official build.

## Evidence

- `design/PACKAGING.md` (layout, offline build, verification).
- `design/development/ACCEPTANCE-MATRIX.md` rows PKG-DEB, PKG-RPM, PKG-OFFLINE.
- `Cargo.toml` `rust-version = "1.100"`; `rust-toolchain.toml`.
- `docs/installation.md` (local package and source-package path).
- MS-26 for the third-party channel scope.
