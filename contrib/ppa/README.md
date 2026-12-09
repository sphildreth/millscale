# Ubuntu PPA preparation

The Debian source package in `debian/` is the source for an Ubuntu PPA:

1. Build the vendored source tarball with `scripts/make-vendored-source.sh`.
2. `debuild -S -sa` from the extracted source to create the source upload.
3. `dput <ppa> millscale_<version>-1_source.changes`.

A Launchpad account, PPA and signing key are maintainer-owned; this directory
does not upload or sign anything. The package targets Debian testing/trixie and
Ubuntu 26.04+ because the project's Rust 1.100 MSRV is newer than Ubuntu 24.04's
toolchain (see `design/development/DISTRIBUTION-DECISION.md`).
