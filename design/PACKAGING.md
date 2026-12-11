# Packaging, reproducibility and clean-room verification (MS-301)

Status: local packaging pipeline implemented and verified 2026-12-11 for RPM and
Debian binary packages. The 2026.12.11 GitHub release publishes unsigned x86_64
artifacts; no package repository, registry or signing key is published.

## Layout

| Path | Purpose |
|---|---|
| `contrib/millscale.spec` | Fedora source-RPM definition. Builds offline from the vendored tarball with `cargo build --locked --release --bins`, installs the binary, desktop entry, AppStream metainfo, man page and all hicolor icons. |
| `debian/` | Debian source package: `control`, `rules`, `changelog`, `copyright`, `source/format`, `watch`, autopkgtest and `README.source`. |
| `scripts/make-vendored-source.sh` | Build the offline source tarball (tracked tree + `vendor/` + `.cargo/config.toml`) used by both package formats. |
| `scripts/check-packaging-deb.sh`, `scripts/check-packaging-rpm.sh` | Container-side build, lint, install, validate and remove gates. |
| `contrib/millscale.desktop` | Desktop entry (`Categories=System;FileManager;FileTools;`, `StartupWMClass=Millscale`, `%U`, New Window/New Tab Actions). |
| `contrib/org.millscale.Millscale.metainfo.xml` | AppStream metadata with the `millscale.desktop` launchable. |
| `assets/icons/png/06-app-orange/millscale-512.png` | Installed hicolor icon. |
| `scripts/repro-rpm.sh` | Two-run reproducible local build from a `git archive` tarball. |
| `scripts/cleanroom-rpm.sh` | Rootless clean-room Fedora root: bootstrap, build, install, desktop validation, `--help`, uninstall. |
| `THIRD_PARTY.md`, `vendor/wmv-decoder/LICENSE` | Third-party provenance and the vendored MPL-2.0 text, installed by both package formats and copied into release tarballs. |

`dist/` is generated, ignored by Git, and never published. The vendored source
tarball is large (about 66 MB compressed) and is generated rather than committed;
`scripts/make-vendored-source.sh` writes it under `dist/source/`.

## Reproducible build

`scripts/repro-rpm.sh`:

1. archives `HEAD` with `git archive` (deterministic; verified byte-identical
   across runs);
2. sets `SOURCE_DATE_EPOCH` to the commit timestamp unless overridden;
3. builds twice in the **same absolute topdir** with
   `--define "_buildhost reproducible"` and
   `--define "use_source_date_epoch_as_buildtime 1"`;
4. compares SHA-256 for every RPM and exits non-zero on any difference.

The same absolute build path matters: Rust embeds source paths in the binary and
debuginfo. Building at a different path is expected to differ unless
`--remap-path-prefix` is used; reproducibility is claimed for a fixed build root,
which is what a distribution build environment provides.

Observed result (final commit for this evidence):

| Package | Result |
|---|---|
| `millscale-0.0.1-1.fc45.x86_64.rpm` | byte-identical across both runs |
| `millscale-debuginfo-…rpm` | byte-identical |
| `millscale-debugsource-…rpm` | byte-identical |

`dist/repro/SHA256SUMS`, `repro.txt` and `epoch.txt` are the machine-readable
evidence; the log is `design/development/evidence/PACKAGING-2026-11-29.md`.

## Clean-room build

`scripts/cleanroom-rpm.sh` does not use sudo or the host root filesystem for the
build:

1. creates a disposable Fedora `--releasever 45` root under
   `target/cleanroom/root` with `dnf --installroot` and only the build toolchain
   (`rpm-build`, `cargo`, `rust`, `gcc`, `gcc-c++`, `make`, core utilities,
   `desktop-file-utils`, `hicolor-icon-theme`);
2. enters it through a user namespace with the current user mapped to root and
   the `/etc/subuid`/`/etc/subgid` range mapped for package UIDs, then
   `chroot`s;
3. copies only the source tarball and the spec to `/build`; the host source tree
   is not mounted into the root;
4. builds with `SOURCE_DATE_EPOCH`, then installs the resulting RPM with
   `rpm -i --nosignature`, validates the desktop entry with
   `desktop-file-validate`, runs `millscale --help`, removes the package with
   `rpm -e`, and asserts each installed path is gone.

Cargo fetches the locked crates during this build (the root starts with an empty
Cargo cache); a distribution build may instead vendor them. The application
itself still makes no network calls at runtime.

## Desktop integration checklist

- binary at `%{_bindir}/millscale`;
- desktop entry at `%{_datadir}/applications/millscale.desktop`, validated with
  no errors (`desktop-file-validate` prints only advisory hints, if any);
- icon at `%{_datadir}/icons/hicolor/512x512/apps/millscale.png`;
- `Requires: hicolor-icon-theme`;
- `StartupWMClass=Millscale` matches `WM_CLASS`;
- `MimeType=inode/directory;x-scheme-handler/file;`;
- `THIRD_PARTY.md` and the vendored `wmv-decoder` MPL-2.0 text are present in
  the installed documentation/license payload;
- package install/remove leaves no listed path behind;
- no signature is produced locally; distribution signing remains a maintainer
  release step.

## Install and uninstall (local)

```bash
bash scripts/repro-rpm.sh          # dist/repro/*.rpm
sudo dnf install ./dist/repro/millscale-*.x86_64.rpm
millscale --version  # (help)
sudo dnf remove millscale
```

The clean-room script performs the equivalent without touching the host root.

## Calendar versioning and changelog

The product version is CalVer `YYYY.M.D`, using the release date in
`America/Chicago`; a second release on the same day appends `.1`, `.2`, … . The
root `Cargo.toml` is authoritative, workspace crates inherit it with
`version.workspace = true`, and `contrib/millscale.spec` carries the same
fallback. The RPM scripts pass the version explicitly.

`scripts/set-version.py` updates the root/workspace versions, the spec fallback,
`Cargo.lock` and the generated About metadata:

```sh
python3 scripts/set-version.py --next
python3 scripts/set-version.py 2026.12.10
python3 scripts/set-version.py --check
```

`CHANGELOG.md` is product-facing. Add entries under `## [Unreleased]` in the same
commit as the change; when the version moves, rename that section to
`## [<version>] - <YYYY-MM-DD>`. The pre-commit gate runs `--check`, so a partial
version edit fails the gate. A version bump prepares a candidate; it does not
tag, publish or authorize uploads.

## Maintainer release steps

Publishing, signing, tagging, uploads and repository metadata require maintainer
authorization. The maintainer authorized the 2026.12.11 GitHub release on
2026-12-11. That release publishes unsigned x86_64 artifacts (binary tarball,
DEB, RPM/debug companions, `SHA256SUMS`, `rpm-repro.txt` and `rpm-epoch.txt`).
No package repository, registry, COPR/AUR/Flathub upload or signature was
created. Before a candidate: update `CHANGELOG.md`, run
`scripts/set-version.py`, rebuild, and run the full gate.

## Final local artifacts (2026-11-29)

Built at `d1c4c0a` (`SOURCE_DATE_EPOCH=1795998703`):

- `dist/repro/` — two byte-identical builds; main RPM
  `e288a6279c35d6eb120af1979c105b0753e381958eb11cc3775d1eb9dac07e5b`.
- `dist/cleanroom/` — rootless Fedora 45 build/install/uninstall evidence; main
  RPM `97d9b858da885078382db8fbd1ca7a2313c9d1ce2eae987c4f704fe3a9199340`.
- Both are unsigned. Full hashes, file lists, validation and install/remove logs:
  `design/development/evidence/PACKAGING-2026-11-29.md`.

They are locally validated artifacts, not a published release.

### Code-freeze rebuild (`e27c9f9`)

After the archive-library refactor the pair was rebuilt once more:
`dist/repro/` main
`8dd5100dde4dfe8f390ece38faa83baacb43892c2f9c4f8271df20a3dcaf8d9f`;
`dist/cleanroom/` main
`b24cd6a2b0510baaa6a67f78b367d46a37ac8886dd750b9c4d4d9c8fc0d3a328`.
Both runs install/uninstall cleanly; these are the release-candidate artifacts.
