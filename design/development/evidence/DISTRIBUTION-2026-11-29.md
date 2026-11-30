# Distribution artifacts — 2026-11-29

Source: `3896061` plus uncommitted distribution files; release binary is the
current `cargo build --release` output. No upload, tag or registry publication
was performed.

## DEB

`scripts/build-deb.sh` builds `dist/deb/millscale_0.0.1_amd64.deb`, containing
the binary, desktop entry, 512 px icon and MIT copyright. Two consecutive builds
are byte-identical:

```text
6c2fb8293aaca9c66b52313d18c9a43030f4bc8ca23080c6e7c8b22c2fffa213  millscale_0.0.1_amd64.deb
```

`scripts/check-deb.sh` (dpkg from an extracted Fedora `dpkg` package, used
test-only) installed the package into a disposable empty root with
`--force-depends` (dependency packages are not installed in that empty root),
ran the extracted binary's `--help`, removed the package and asserted that the
binary, desktop entry and icon no longer exist.

`dpkg-deb --info` metadata: version 0.0.1, amd64, Section utils, Depends
`libc6, libgcc-s1, libxkbcommon0, libwayland-client0, libx11-6, libxcb1`.

## Other Phase 1 channels

- **GitHub Releases:** `.github/workflows/release.yml` builds x86_64 binary
  tarball, DEB and RPM, plus an aarch64 tarball with a documented cross
  toolchain; it only uploads workflow artifacts (no release/tag/registry).
- **cargo-binstall:** `[package.metadata.binstall]` names
  `millscale-v{version}-{target}.tar.gz`, matching the workflow asset names.
- **AUR:** `contrib/aur/PKGBUILD` prepared; submission needs maintainer AUR
  credentials.
- **Fedora COPR:** `contrib/copr/README.md` documents SRPM/chroot steps; needs
  an external COPR account.
- **crates.io:** root package remains `publish = false`; publishing the
  application or internal path-dependent crates is a maintainer decision, not a
  local action.
- **ARM64:** workflow prepared, but no aarch64 sysroot/cross linker on this
  host, so local execution is not validated. This is the only architecture
  blocker.
