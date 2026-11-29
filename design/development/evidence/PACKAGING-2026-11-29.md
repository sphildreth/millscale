# Packaging evidence — reproducible and clean-room RPM (MS-301)

Date: 2026-11-29. Reference host: Fedora 45, RPM 6.1.0, rustc/cargo 1.100.1.
Nothing was published, signed or uploaded.

## Reproducible local build

Command:

```bash
bash scripts/repro-rpm.sh        # archives HEAD, builds twice in one absolute topdir
```

Source commit: `158c417bc0afa237e7eea603a9bcdb4a8e1510db`
(`SOURCE_DATE_EPOCH=1795991579`). Result (`dist/repro/repro.txt`,
`SHA256SUMS`, `epoch.txt`):

```text
MATCH x86_64/millscale-0.0.1-1.fc45.x86_64.rpm bce1bd72d6746e4087b6b50c7d809c0fc83053dfc687a36aa6acbb35b4f1a3aa
MATCH x86_64/millscale-debuginfo-0.0.1-1.fc45.x86_64.rpm e21173cd45b17a69b08f7dc82b9eeb68cb5ce82c90eb7c283b66c042570cd457
MATCH x86_64/millscale-debugsource-0.0.1-1.fc45.x86_64.rpm dbea3d934bbaf2785cc8a83262d8edb536d121f4a972a2f3f23978c1dece986f
```

Method details:

- source from `git archive` of the recorded commit (tarball verified identical
  across repeated archives);
- `SOURCE_DATE_EPOCH` set to the commit timestamp;
- `use_source_date_epoch_as_buildtime=1`, `_buildhost reproducible`;
- both builds in the **same absolute build directory** (Rust embeds paths in the
  binary/debuginfo, so a different path is expected to differ);
- every RPM compared by SHA-256; non-zero exit on any mismatch.

## Clean-room build and install/uninstall

Command:

```bash
bash scripts/cleanroom-rpm.sh
```

Environment: disposable Fedora 45 root created by `dnf --installroot`, entered
through a user namespace with the current user mapped to root and the
`/etc/subuid`/`/etc/subgid` ranges mapped for package UIDs. No sudo, no host
root writes. Only the source tarball and spec are copied to `/build` inside the
root; the host source tree is not mounted.

Observed (`dist/cleanroom/`):

```text
version=0.0.1-1.fc45 arch=x86_64
/usr/bin/millscale
/usr/lib/.build-id
/usr/lib/.build-id/ab
/usr/lib/.build-id/ab/820b638956a6301abea73d6ac7209b04cb9561
/usr/share/applications/millscale.desktop
/usr/share/icons/hicolor/512x512/apps/millscale.png
-rwxr-xr-x 1 root root 14494440 /usr/bin/millscale
-rw-r--r-- 1 root root      284 /usr/share/applications/millscale.desktop
-rw-r--r-- 1 root root    11923 /usr/share/icons/hicolor/512x512/apps/millscale.png
desktop-valid
help-lines=48 help-stderr-bytes=0
uninstall-verified
package-not-installed
```

Clean-room source commit: `3ae566203fa169f4eeca986d9ba312badb1cc303` (the only
later commits before `158c417` were this packaging script fix and its evidence;
no compiled code changed). Clean-room package hashes (from
`dist/cleanroom/SHA256SUMS`; toolchain is rustc 1.100.0 in the Fedora 45 root,
so these differ from the host-toolchain reproducible build):

```text
e95eb5460598e3d41d4f926759a9fd705ba7488ed4b9141a9e05572576d5754b  millscale-0.0.1-1.fc45.x86_64.rpm
3a1c8366121e444b5f64c06aa16ced14833f1fef0f3e21485f14f41d79055270  millscale-debuginfo-0.0.1-1.fc45.x86_64.rpm
0cad7dd304c126ea2069a33e1ed00ba68aa13159f77f61f87c72ff735a157261  millscale-debugsource-0.0.1-1.fc45.x86_64.rpm
```

Verified inside the clean root:

- build succeeded with no host toolchain or Cargo cache;
- RPM metadata and file list: binary, `.build-id`, desktop entry, 512 px icon;
- `rpm -i --nosignature` installed the package;
- `desktop-file-validate` reported no errors (advisory hints resolved by the
  `Categories` fix);
- `millscale --help` exited 0 with 48 lines and no stderr;
- `rpm -e millscale` removed every installed path; `rpm -q millscale` reported
  not installed.

## Notes and limits

- Local packages are unsigned. Signing and repository publication are
  maintainer release decisions and were not performed.
- Cargo downloads locked crates during the clean-room build because the root
  starts empty; a distribution build could vendor them. The application makes no
  network calls at runtime.
- The reproducibility guarantee is for a fixed build root and toolchain, as a
  distribution build environment provides.
