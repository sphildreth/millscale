# Phase 1 distribution readiness

Status at HEAD `1acfad4`; execution boundaries: no uploads, tags, registry
publication or signing with maintainer credentials.

| Target | Probe | Status | Next actionable step |
|---|---|---|---|
| Linux x86_64 binary | `target/release/millscale`, RPM payload | VERIFIED locally | final rebuild after code freeze; checksum manifest |
| Linux ARM64 binary | none | BLOCKED (local) | add cross-build workflow using `cross`/aarch64 toolchain in CI; do not require ARM hardware for source |
| RPM | `contrib/millscale.spec`, `scripts/repro-rpm.sh`, `scripts/cleanroom-rpm.sh` | VERIFIED at `8b2f5a9`; stale after DnD fix | rebuild at final commit; keep spec + hashes |
| DEB | `scripts/build-deb.sh`, `scripts/check-deb.sh` | VERIFIED locally | reproducible .deb; install/run/remove in disposable dpkg root; add signing/repo metadata only at publication time |
| GitHub Releases | `.github/workflows/release.yml` | PREPARED (no run) | workflow uploads artifacts only; release/tag remains unauthorized |
| cargo-binstall | Cargo.toml metadata + workflow asset names | PREPARED | requires published release assets (maintainer authorization) |
| crates.io | `publish = false`, path deps | NOT READY | decide library publication boundary; add package metadata only if maintainer approves |
| Fedora COPR | `contrib/copr/README.md`, spec | PREPARED (external account required) | maintainer account/credentials needed |
| AUR | `contrib/aur/PKGBUILD` | PREPARED (local) | submission needs maintainer AUR credentials |

All locally buildable artifacts must be validated by install/launch/uninstall in
a disposable root; external channels need maintainer credentials and approval.
