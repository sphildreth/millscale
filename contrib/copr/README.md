# Fedora COPR preparation

The existing `contrib/millscale.spec` is the source of truth. To build in COPR:

1. Create/own a COPR project (maintainer account required; not done here).
2. Point the project at a public source repository or upload the SRPM:
   `rpmbuild -bs contrib/millscale.spec` with `_sourcedir` containing the
   `millscale-<version>.tar.gz` produced by `scripts/repro-rpm.sh`.
3. Configure chroots for Fedora 45 x86_64 and aarch64 and enable the build.
4. Publish only after the maintainer authorizes the external submission.

The spec already declares the Rust/Wayland build dependencies. Nothing in this
directory uploads or authenticates.
