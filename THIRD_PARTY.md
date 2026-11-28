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
