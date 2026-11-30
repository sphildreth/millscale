# Release-candidate artifact manifest — 2026-11-29

Status: **unsigned local release candidate; not published.** No tag, upload,
signature, registry submission or remote push was performed.

## Source

| Item | Value |
|---|---|
| Source revision used for RPM builds | `6afed5dc2ba149519a236800fc448702f9700876` |
| Clean-room source revision | `bb3ee13b95c438981aec3f78fee0a057d18a999a` |
| Code revision for the release binary | `0e8dd6f` plus documentation-only commits; no code difference |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25) |
| Version | 0.0.1 |
| License | MIT first-party; notices in `THIRD_PARTY.md` |

## Artifacts and SHA-256

| Artifact | SHA-256 | Notes |
|---|---|---|
| `target/release/millscale` (unsigned ELF) | `16fc5437f9b590a331e9cbb9a5f39a638602e85a36ac3020a9e9744d65338700` | 18,556,336 bytes |
| `dist/deb/millscale_0.0.1_amd64.deb` | `4079efd2cdc10648635d7544e1d64bc397b71d42bb7a76141581fe83d3ae66e3` | byte-identical across two builds |
| `dist/repro/millscale-0.0.1-1.fc45.x86_64.rpm` | `636fea2f1e6cf81b20a1749217d1ffeb887205f65b44194ddd51d2e02b7b6634` | reproducible pair MATCH |
| `dist/repro/millscale-debuginfo-…rpm` | `5634d9e03e86e0c5bd173a808dd40b6f34197d57574bdd5d883bc5ccc5870597` | reproducible pair MATCH |
| `dist/repro/millscale-debugsource-…rpm` | `26d8042b874b9f8a225b5d5c3a42cb9198a523af494b3e262920137d7e7d1b90` | reproducible pair MATCH |
| `dist/cleanroom/millscale-0.0.1-1.fc45.x86_64.rpm` | `f485a181e1517a4bac6370577a6b7355709a6fc97cb62f054ba281b1aefdacb2` | clean-room build; different buildhost |
| `dist/cleanroom/millscale-debuginfo-…rpm` | `25e936d0e1eafcca7cb1351f25ec728c421e5f89a6696684f6ce613be26b2087` | clean-room |
| `dist/cleanroom/millscale-debugsource-…rpm` | `3ca0ed0d2b2a736e6c98e3be0c5a164f259eb4a463e8990fd6074c1e80e8c3f4` | clean-room |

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
