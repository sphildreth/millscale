# Dependency and fixture provenance

First-party code is licensed MIT; the canonical text is [LICENSE](LICENSE). The
maintainer must confirm ownership and licensing before publication. No first-party
Apache-2.0 license text is supplied and none is claimed.
Cargo.lock remains the authoritative dependency resolution. The earlier PoC reports
pure-Rust video dependencies `oxideav-h264` (MIT), `wmv-decoder` (MPL-2.0, video-only)
and `fast_image_resize`; verify exact versions, feature graph, licenses, build scripts
and source provenance in M0. MPL-2.0 may require making covered source files and
modifications available on distribution; obtain appropriate notices and review actual
redistribution obligations. Do not assume Rust translations of C libraries are free
of the original license. Native system interfaces/toolchain are distinct from codec
FFI. No FFmpeg runtime dependencies are authorized.

The media fixtures in `crates/millscale-media/fixtures/` were described by the PoC as
synthetic FFmpeg-generated clips and reference PPMs. Exact generation commands and
rights were not independently verified. Preserve for private reproducible testing;
confirm provenance before public distribution, or regenerate equivalent legal assets
and rebaseline the correctness tests with matching frame timestamps. A reference
scaled from our own decoded output tests resizing, not independent decode correctness.

M0 audit commands (run with the Rust toolchain installed):

```bash
cargo tree --locked --workspace -e features
cargo metadata --locked --format-version 1
cargo tree --locked -p millscale-media
```

Audit transitive packages and build scripts, not merely direct dependency names.
Record actual dependency/license inventory and required notices before release.

## Vendored `wmv-decoder` safety patch

`wmv-decoder 0.2.0` (MPL-2.0) is vendored at `vendor/wmv-decoder` and selected
through `[patch.crates-io]`. The upstream algorithm and tables are unchanged. The
only modifications are bounds checks in `src/asf.rs` for container-declared
allocation sizes that upstream trusted:

| Field | Limit |
|---|---|
| ASF packet size (`max/min_pktsize`) | ≤ 16 MiB, non-zero |
| Video/audio extradata (`fmt_data_size`, `cb_size`) | ≤ 1 MiB |
| Reassembled media object (`packet_obj_size`) | ≤ 8 MiB |

Rationale: a fuzz-discovered malformed ASF packet declared a ~2.3 GiB media
object; upstream called `Vec::resize` before any check and the process aborted on
allocation failure. The bounds turn that into a normal decode error. The vendored
copy's MPL-2.0 text is included at `vendor/wmv-decoder/LICENSE`; the full patched
source is in this repository, satisfying source-availability obligations. This
should be offered upstream and removed once a fixed release is available. The
decoder can still panic on malformed bitstreams (for example WMV2 IDCT arithmetic
overflow); those panics are contained at the Millscale decode boundary and
covered by regression fixtures.

## Fuzz-generated regression fixtures

`crates/millscale-media/fixtures/asf_oversized_object.wmv` and
`asf_wmv2_idct_panic.wmv` are minimized/sanitized mutations of the synthetic
FFmpeg-generated fixture, retained solely to keep the bounds and panic-containment
tests honest. They contain no personal data. Generate them again from the
synthetic seed; do not substitute user files.
