# Architecture decision records

These proposed foundational ADRs consolidate the user's product direction and PoC
lessons. Treat accepted directions as constraints; implementation details remain
subject to verification and explicit maintainer approval. Supersede rather than
rewrite decisions when evidence changes.

| ADR | Decision |
|---|---|
| [0001](0001-rust-linux.md) | Rust-native, Linux-first, minimal dependencies |
| [0002](0002-native-content.md) | Application-owned pure-Rust media and thumbnail engine |
| [0003](0003-pane-model.md) | Multi-pane state, explicit target, shared resources |
| [0004](0004-performance-safety.md) | Evidence-driven performance, safety and resource contracts |
| [0005](0005-renderer.md) | Retain proven renderer; portable backend boundary |
| [0006](0006-decoder-worker-isolation.md) | Decoder isolation in Millscale-owned worker processes |
| [0007](0007-command-registry-and-keyboard-profiles.md) | One command registry and profile-driven keyboard resolution |

Open decisions: precise minimum supported Rust/kernel versions; dependency provenance
and packaging; process-isolation implementation; final UI/branding; Wayland backend;
future standalone media release. No speculative framework or dependency selection.
