# Release-candidate artifact manifest — 2026-11-29

Status: **unsigned local release candidate; not published.** No tag, upload,
signature, registry submission or remote push was performed.

## Source

| Item | Value |
|---|---|
| Source revision used for RPM builds | `36f1c781ab8f7d1571850910b2d348c309f68a39` |
| Clean-room source revision | `36f1c78` (same code revision as the reproducible RPM) |
| Code revision for the release binary | `36f1c78` (contrast-test/palette commit) |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25) |
| Version | 0.0.1 |
| License | MIT first-party; notices in `THIRD_PARTY.md` |

## Artifacts and SHA-256

| Artifact | SHA-256 | Notes |
|---|---|---|
| `target/release/millscale` (unsigned ELF) | `ab11477c45c4453c3ddc4f5a6e5c80f252df35c8eb8f160fa9a2285cf5a4a878` | release build at `0578f9a` |
| `dist/deb/millscale_0.0.1_amd64.deb` | `782e0cda026c9a1b525637c48c5423f98e17acca93656aadc6a49a4f3b23bf36` | byte-identical across two builds |
| `dist/repro/millscale-0.0.1-1.fc45.x86_64.rpm` | `76c540ac88bc880d899971a9aaca96f59bbe2d7077c5d3d1f1af5489956744ac` | reproducible pair MATCH |
| `dist/repro/millscale-debuginfo-…rpm` | `d5f971150211080e8dfc2b4efd8f2daf93b56c5fade3bef4745c592d779461ef` | reproducible pair MATCH |
| `dist/repro/millscale-debugsource-…rpm` | `b6292290e3887058927a2ba58eaeb419ef304fba5903124e1a03cd52bd7fdc78` | reproducible pair MATCH |
| `dist/cleanroom/millscale-0.0.1-1.fc45.x86_64.rpm` | `df43718b6b84d9be38d6a88356e8ccc23aef3eb1563c80897a577deeb517015f` | clean-room build; different buildhost |
| `dist/cleanroom/millscale-debuginfo-…rpm` | `25181b4fcca11fc27b5e7ad211287a1eb0c242df58193373c814476d6e3adbc1` | clean-room |
| `dist/cleanroom/millscale-debugsource-…rpm` | `ebcb2fbeb8ab58000950b98274387f17b1454c6ccc9259cded72ade41ec0ea5b` | clean-room |

## Reproduce

```bash
cargo build --release --locked --bins          # binary
scripts/build-deb.sh && scripts/check-deb.sh   # DEB + disposable root
scripts/repro-rpm.sh                           # two RPMs, MATCH required
scripts/cleanroom-rpm.sh                       # rootless install/uninstall
bash scripts/check.sh                          # all quality gates
cargo deny check                               # advisories/bans/licenses/sources
```

## Validation evidence

- DEB: `dpkg-deb --info`, install/run/remove in an empty dpkg root; see
  `evidence/DISTRIBUTION-2026-11-29.md`.
- RPM: `dist/repro/repro.txt` MATCH lines; clean-room `install.log`,
  `summary.txt`, removal assertion `package millscale is not installed`.
- Performance/endurance: `PERF-2026-11-29.md`, `evidence/perf/endurance-final.json`
  (900 s, 18,165 frames, zero worker failures).
- Wayland DnD/viewers/themes: respective evidence documents.
- No artifact is signed; no package/release repository or registry was contacted.

## External gates not satisfied

Independent security signoff and maintainer publication authorization remain
outstanding. ARM64 binaries are not available (x86_64-only inline syscalls), and
COPR/AUR/crates.io need external accounts/decisions.
