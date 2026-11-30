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

## Session 09 refresh — reproducible build at `3e3fe9a`

Local rootless reproducible build (`scripts/repro-rpm.sh`) ran twice from the
same git-archive tarball and the same absolute build directory with
`SOURCE_DATE_EPOCH=1795996760` (commit time). All three artifacts matched
byte-for-byte:

```text
MATCH x86_64/millscale-0.0.1-1.fc45.x86_64.rpm        bd2971015dc5c1a431541a01dc2e8e7dbac32b2ad2b62cdff6f2e302c755227c
MATCH x86_64/millscale-debuginfo-0.0.1-1.fc45.x86_64.rpm 3601a6656899faf07e6d376124e54854368eee6e4e458ee0d09d456126cd776d
MATCH x86_64/millscale-debugsource-0.0.1-1.fc45.x86_64.rpm f67ca32c856ab4e01d7b6fb07fdfde537ef4be64b447bbd11a15d4f97b6f74f9
```

Artifacts are in `dist/repro/` with `SHA256SUMS`, `repro.txt` and `epoch.txt`.
The host build includes the Wayland backend dependencies (SCTK 0.21 /
wayland-client 0.31) in the spec's `BuildRequires` and links no native codec
libraries.

**Caveat:** this build predates the WMV1 truncation hardening (`c4dc56c`) and
later evidence-only commits; a final rerun at the frozen release commit is
required before calling the artifacts release candidates. The reproducible
mechanism itself is verified.

The clean-room run is being retried with DNF cache/persist paths redirected
inside the disposable root (the first attempt failed because DNF tried to write
host `/var/lib/dnf`, which is root-owned). Results will be appended.

## Clean-room build and install/uninstall (source `77f23eb`)

Rootless Fedora 45 root via `unshare -U --map-users ... dnf --installroot`,
build performed inside the chroot by `rpmbuild`, package installed and removed
inside that same root. The run covers the current binary code (includes WMV1
and the scroll-clip fix; only documentation/evidence commits follow it).

```text
da6c998eb49861fa8d3134a52fb1d3a7124fd58686e3d74f173f01d765cf5ca2  millscale-0.0.1-1.fc45.x86_64.rpm
e049c5a9e5513eff2cd6f7ec690ff9e860577d1689196e87682ee02812ddb843  millscale-debuginfo-0.0.1-1.fc45.x86_64.rpm
9297d41f38edc2afdb193cc1ed5bab8afdb9a63bfd59ad462a3d4909c27acb08  millscale-debugsource-0.0.1-1.fc45.x86_64.rpm
```

Installed and validated inside the disposable root:

- `rpm -qp`: `version=0.0.1-1.fc45 arch=x86_64`;
- file list contains the binary, `.build-id`, desktop entry and 512 px icon;
- `rpm -i --nosignature` succeeded;
- `desktop-file-validate` completed without errors (silent);
- `/usr/bin/millscale --help` exited 0, 48 lines, 0 bytes stderr;
- `rpm -e millscale` removed every installed path; `rpm -q millscale` reported
  not installed.

First clean-room attempts failed because DNF tried to use the root-owned host
`/var/lib/dnf` cache; the bootstrap now redirects `cachedir`/`persistdir` into
the disposable root and installs `wayland-devel libxkbcommon-devel` (required
by the spec). A final cleanup bug (removing subuid-owned root files as the host
user) was fixed by deleting through the same user-namespace mapping.

## Final frozen-commit builds (`d1c4c0a`)

Both scripts were rerun against the exact final tree
`d1c4c0afe7bcb029d7a287a1293547591e2805b5`, `SOURCE_DATE_EPOCH=1795998703`.

**Reproducible pair (host toolchain):** all three RPMs matched byte-for-byte:

```text
MATCH millscale-0.0.1-1.fc45.x86_64.rpm        e288a6279c35d6eb120af1979c105b0753e381958eb11cc3775d1eb9dac07e5b
MATCH millscale-debuginfo-...rpm                56eeb433142ae191ec2b29dd1cca88c9134baf8ff49687001042de8fdb102e80
MATCH millscale-debugsource-...rpm              b947b05d6104e2cb18f02304e8e803a398ad21755517472e488d9e7747f33e6f
```

**Clean-room final (rootless Fedora 45, rustc 1.100.0):**

```text
97d9b858da885078382db8fbd1ca7a2313c9d1ce2eae987c4f704fe3a9199340  millscale-0.0.1-1.fc45.x86_64.rpm
9f9e7870e07aef16b681bde14c7ebde54878b467b24cdaec51d41ee2242b57de  millscale-debuginfo-...rpm
d201ef41fcd2d11f174ee2590f69416d652dfce751fe73f2da76ec8471c40046  millscale-debugsource-...rpm
```

Install/uninstall inside the disposable root: file list includes binary, build-id,
desktop entry and icon; `rpm -i --nosignature` succeeded;
`desktop-file-validate` silent; `--help` 48 lines/0 stderr; `rpm -e` removed all
paths; `rpm -q` reports not installed. Artifacts and hashes are in
`dist/repro/` and `dist/cleanroom/`; unsigned, publication remains a maintainer
decision.

## Code-freeze rebuild (`e27c9f9`, archive-library refactor)

Final rebuild after moving archive extraction into `millscale-archive`.
`SOURCE_DATE_EPOCH=1796000562`.

Reproducible pair (all MATCH):

```text
8dd5100dde4dfe8f390ece38faa83baacb43892c2f9c4f8271df20a3dcaf8d9f  millscale-0.0.1-1.fc45.x86_64.rpm
f1f7c6a37e2900bf0a62e474e85a67599912b6ca048e5b83bcb86f46182cf366  millscale-debuginfo-...rpm
b53f27cf7f78bf7da17beba340c425f32d2d2cb579e6b7652cbfdb5feb8a8344  millscale-debugsource-...rpm
```

Clean-room (same source commit; separate toolchain):

```text
b24cd6a2b0510baaa6a67f78b367d46a37ac8886dd750b9c4d4d9c8fc0d3a328  millscale-0.0.1-1.fc45.x86_64.rpm
b3a9654a53d9205edf712fea7a1e06b120f5bbf26b9d0274ceae0723ea92a95f  millscale-debuginfo-...rpm
59dce2f5745cebe147e1dd3487aec715fe0334317fe9fe29933f4b2e8dc20bee  millscale-debugsource-...rpm
```

Install/uninstall in the disposable root passed again (`--help` 48 lines,
`rpm -e` clean, desktop validation silent). These are the release-candidate
artifacts; later commits are documentation/evidence only.

## Final release artifacts (`8b2f5a9`, includes Wayland viewporter scaling)

`SOURCE_DATE_EPOCH=1796001655`. Reproducible pair: all MATCH.

```text
ea969e1c4c01b52cb5787bb637256b5c586fa093a7ff8549042225a560845694  millscale-0.0.1-1.fc45.x86_64.rpm
5461b13de3826c164a1d2fd30bbfcc619eab87bb5a517c421bb33a8618c35b24  millscale-debuginfo-...rpm
8bfc0a64a1f0d15292cacba7fa8f3a9556d744e84df54019e55c375536e9b9e4  millscale-debugsource-...rpm
```

Clean-room (same source commit):

```text
d60962173eec14dd109ba4321f6daafad68e5b87d35f8747752acdd017f04e6b  millscale-0.0.1-1.fc45.x86_64.rpm
320766c94371dae106d9f7584dd148b782403be0c31f830c3073b29faee4a787  millscale-debuginfo-...rpm
9e6f992c6ee191a8a4ee7330373a94e63a7d5f26e8d343080368c1923d8d7071  millscale-debugsource-...rpm
```

Install/uninstall passed again (`--help` 48 lines/0 stderr, `rpm -e` clean).
These supersede the earlier `e27c9f9` pair; later commits are documentation.
