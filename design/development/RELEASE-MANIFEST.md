# Release-candidate artifact manifest — 2026-11-29

Status: **unsigned local release candidate; not published.** No tag, upload,
signature, registry submission or remote push was performed.

## Source

| Item | Value |
|---|---|
| Source revision used for RPM builds | `6fbe2d615713e099be782b1686cc8268fc9afe3f` |
| Clean-room source revision | `6fbe2d6` (same code revision as the reproducible RPM) |
| Code revision for the release binary | `6fbe2d6` (asynchronous DnD source write) |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25) |
| Version | 0.0.1 |
| License | MIT first-party; notices in `THIRD_PARTY.md` |

## Artifacts and SHA-256

| Artifact | SHA-256 | Notes |
|---|---|---|
| `target/release/millscale` (unsigned ELF) | `3617a8c649bfcc51a957354e2fe7ac2c90f76a6139084ca4866f722e522d0abf` | release build at `0578f9a` |
| `dist/deb/millscale_0.0.1_amd64.deb` | `c5a16aa79411d51dd5d4f7a28de4d7e3f8cac4cf04577a6d24cbb7453e1966a6` | byte-identical across two builds |
| `dist/repro/millscale-0.0.1-1.fc45.x86_64.rpm` | `130871672bb41d7ac044e300f43e2b52b462be8dd944070336b8da873c3395dd` | reproducible pair MATCH |
| `dist/repro/millscale-debuginfo-…rpm` | `aa129874a6c5e9a2e100dc0f369d4af55aed56bf279421760b562040768cbd07` | reproducible pair MATCH |
| `dist/repro/millscale-debugsource-…rpm` | `da29c1c23ffcb18548ff6ebe3a787ef49d090ffc3b5ac6d699aee77513e3f351` | reproducible pair MATCH |
| `dist/cleanroom/millscale-0.0.1-1.fc45.x86_64.rpm` | `5a77afb182ef58d4daec021c6ef7ecee9d40de25f3a5975da120913062566e03` | clean-room build; different buildhost |
| `dist/cleanroom/millscale-debuginfo-…rpm` | `07e3c7da44649b64664a7c25d6a9854b954fdac100d5194e9a484afba6a384f8` | clean-room |
| `dist/cleanroom/millscale-debugsource-…rpm` | `34836f2c5dde8b733730855a802932d444b2b7717afb39c1881677509ec7d663` | clean-room |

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
