# Fedora COPR preparation

The vendored source tarball and `contrib/millscale.spec` are the COPR source.

1. Build `dist/source/millscale-<version>.tar.gz` with
   `scripts/make-vendored-source.sh` and publish it as a release asset (or upload
   it as the COPR source).
2. `rpmbuild -bs contrib/millscale.spec` with `_sourcedir` pointing at the
   tarball; submit the SRPM/the project to COPR for Fedora x86_64 only.
3. The spec builds offline from `vendor/`; COPR needs no network during `%build`.

The COPR project, account and signing key are maintainer-owned; this directory
does not upload or sign anything.
