# Phase 1 distribution readiness

Status at HEAD `1acfad4`; execution boundaries: no uploads, tags, registry
publication or signing with maintainer credentials.

| Target | Probe | Status | Next actionable step |
|---|---|---|---|
| Linux x86_64 binary | `target/release/millscale`, RPM payload | VERIFIED locally | final rebuild after code freeze; checksum manifest |
| Linux ARM64 binary | none | BLOCKED (local) | add cross-build workflow using `cross`/aarch64 toolchain in CI; do not require ARM hardware for source |
| RPM | `contrib/millscale.spec`, `scripts/repro-rpm.sh`, `scripts/cleanroom-rpm.sh` | VERIFIED at `8b2f5a9`; stale after DnD fix | rebuild at final commit; keep spec + hashes |
| DEB | none | NOT STARTED | add `contrib/debian/` packaging with binary/desktop/icon, install/remove test in isolated root |
| GitHub Releases | none | NOT STARTED | add `.github/workflows/release.yml` producing binary/RPM/DEB/ARM64 assets and SHA256SUMS; no tag/upload until authorized |
| cargo-binstall | none | NOT STARTED | publish signed release assets with `millscale-<target>.tar.gz` naming and add `[package.metadata.binstall]` |
| crates.io | `publish = false`, path deps | NOT READY | decide library publication boundary; add package metadata only if maintainer approves |
| Fedora COPR | none | BLOCKED (external) | prepare COPR project/Makefile; account/credentials from maintainer |
| AUR | none | NOT STARTED | add `contrib/aur/PKGBUILD`; submit only with maintainer credentials |

All locally buildable artifacts must be validated by install/launch/uninstall in
a disposable root; external channels need maintainer credentials and approval.
