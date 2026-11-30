# Release-candidate artifact manifest — 2026-11-29

Status: **unsigned local release candidate; not published.** No tag, upload,
signature, registry submission or remote push was performed.

## Source

| Item | Value |
|---|---|
| Source revision used for RPM builds | `0578f9a96413ca2d723263922dbf56538fdc5936` |
| Clean-room source revision | `52bd7d3` (documentation commits after `0578f9a`; code identical) |
| Code revision for the release binary | `0578f9a` (subsequent commits are documentation only) |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25) |
| Version | 0.0.1 |
| License | MIT first-party; notices in `THIRD_PARTY.md` |

## Artifacts and SHA-256

| Artifact | SHA-256 | Notes |
|---|---|---|
| `target/release/millscale` (unsigned ELF) | `f6f1413ad1356547e9daed794239bbce91bb75c1d98bc9b0f74d58f8510a6d1b` | release build at `0578f9a` |
| `dist/deb/millscale_0.0.1_amd64.deb` | `a10be44e1cb42a99d5b8dad0b0850f4f0d7af46134eea51ad94efd783a98804c` | byte-identical across two builds |
| `dist/repro/millscale-0.0.1-1.fc45.x86_64.rpm` | `b4d78fe4c2964fc554cc1ace1b7a8bedc9ea35aadc18035e017e79d0f2aecd2d` | reproducible pair MATCH |
| `dist/repro/millscale-debuginfo-…rpm` | `be4822326b8ca33d63ccbf16cf9b2a3e8d3a0ee5e3268fcbc5782e26cd5571e4` | reproducible pair MATCH |
| `dist/repro/millscale-debugsource-…rpm` | `92a1dd6f5df787d6dabcb86ea0557465100f95f25b3997b9a972c54b2e39471e` | reproducible pair MATCH |
| `dist/cleanroom/millscale-0.0.1-1.fc45.x86_64.rpm` | `dace93430d168efe71fa99db7a1e8378a5b645ccca8db7951aa79bdf78bc9511` | clean-room build; different buildhost |
| `dist/cleanroom/millscale-debuginfo-…rpm` | `56e3ad88c93dded4c1795ade519e6de796156ea45ef0961775533dd4b690668e` | clean-room |
| `dist/cleanroom/millscale-debugsource-…rpm` | `ad7a0627e077253ac3c153ac9de5f87f2e1c0f7abaa29d0e00fd3064e1f1a3b8` | clean-room |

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
