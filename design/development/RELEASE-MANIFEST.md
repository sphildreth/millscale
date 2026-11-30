# Release-candidate artifact manifest — 2026-11-29

Status: **unsigned local release candidate; not published.** No tag, upload,
signature, registry submission or remote push was performed.

## Source

| Item | Value |
|---|---|
| Source revision used for RPM builds | `2ddf83be6ed669dc4c423fbff7dc4b81c60d569f` |
| Clean-room source revision | `6fbe2d6` (same code revision as the reproducible RPM) |
| Code revision for the release binary | `2ddf83b` (mouse-drag viewer selection) |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25) |
| Version | 0.0.1 |
| License | MIT first-party; notices in `THIRD_PARTY.md` |

## Artifacts and SHA-256

| Artifact | SHA-256 | Notes |
|---|---|---|
| `target/release/millscale` (unsigned ELF) | `0f58bd90293d148823cd39101deb75a2b6472f0f703b7a754d9ec8945a5b519b` | release build at `0578f9a` |
| `dist/deb/millscale_0.0.1_amd64.deb` | `12c31d92e73c086c7d8291a8f3e19e05319dd3ad8ab207b06b7ed210fe5facf0` | byte-identical across two builds |
| `dist/repro/millscale-0.0.1-1.fc45.x86_64.rpm` | `f94f5364fd7fb8e481dace7f7f53102df1d9dfcf91092142ef653d948db1cf10` | reproducible pair MATCH |
| `dist/repro/millscale-debuginfo-…rpm` | `b2952e9470127678570dfa9a6c926afb6ebbef52faeb8dcb2e6e5d21cfd7571c` | reproducible pair MATCH |
| `dist/repro/millscale-debugsource-…rpm` | `9ee42ae0ef787afe26e898a886c22622f016bf73ef9e7153e096bbea0f4c22f6` | reproducible pair MATCH |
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
