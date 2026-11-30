# Release-candidate artifact manifest — 2026-11-29

Status: **unsigned local release candidate; not published.** No tag, upload,
signature, registry submission or remote push was performed.

## Source

| Item | Value |
|---|---|
| Source revision used for RPM builds | `2f7e16e19456fc68c8c0664343296e0546f59667` |
| Clean-room source revision | `2ddf83b` (same code revision as the reproducible RPM) |
| Code revision for the release binary | `2f7e16e` (scan fast-path partition) |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25) |
| Version | 0.0.1 |
| License | MIT first-party; notices in `THIRD_PARTY.md` |

## Artifacts and SHA-256

| Artifact | SHA-256 | Notes |
|---|---|---|
| `target/release/millscale` (unsigned ELF) | `08792d5f03fc71d0634653cda3556dd46631ba61f796400b29a1738ad577ed32` | release build at `0578f9a` |
| `dist/deb/millscale_0.0.1_amd64.deb` | `a0fea293031ea9e534de90738a6ab0830227c7b3b616cdfb388488dfccb67587` | byte-identical across two builds |
| `dist/repro/millscale-0.0.1-1.fc45.x86_64.rpm` | `482d6331d67a3434738c1ae1c94a872495bdc53d7231ac4aeb453da4fc196eb2` | reproducible pair MATCH |
| `dist/repro/millscale-debuginfo-…rpm` | `e141c399e244e113fba894c2372b923ff7df4e4a3dfb1dd4e8f686cfcca452f9` | reproducible pair MATCH |
| `dist/repro/millscale-debugsource-…rpm` | `d80ff4745447172f562b26380e5f0ee201171387ae4a19bfd65515cfe1251ac5` | reproducible pair MATCH |
| `dist/cleanroom/millscale-0.0.1-1.fc45.x86_64.rpm` | `119c521e5609677bfd27c60a2cc5c273771e21fcdb3548a416b41bd3b8f71cdf` | clean-room build; different buildhost |
| `dist/cleanroom/millscale-debuginfo-…rpm` | `4533ba8bd5d6183fb9ac9531641e2b8adae0f9699ada6df75c8b9c7721c99910` | clean-room |
| `dist/cleanroom/millscale-debugsource-…rpm` | `d9f361bf44e79d40f600744822e8f9a492ca8649645b4a2df4219d8c16e9eb49` | clean-room |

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
