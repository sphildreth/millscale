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
| [0008](0008-window-placement-persistence.md) | Persist window placement in a separate record and clamp against current monitors (accepted X11) |
| [0009](0009-trash-and-deletion-policy.md) | freedesktop.org Trash; deletion policy separate from the safety engine |
| [0010](0010-native-archive-engine.md) | Pure-Rust archive engine inside the MS-201 write pipeline |
| [0011](0011-adaptive-thumbnail-sizing.md) | Per-pane logical thumbnail boxes with scale-aware native-size requests (accepted) |
| [0012](0012-network-storage-integration.md) | OS-mounted network storage first; bounded discovery later; no credential store |
| [0013](0013-worker-aggregate-ceiling.md) | Derive per-worker RLIMIT_AS from one aggregate decoder budget |
| [0014](0014-operation-confirmation-is-opt-in.md) | Operation confirmation is opt-in (`confirm_operations`, default off); conflicts always prompt |
| [0015](0015-drag-move-source-disposal.md) | An outgoing drag-move sends the originals to Trash via the operation worker; permanent disposal is opt-in (`dnd_move_source`) |
| [0016](0016-bounded-recursive-search.md) | Recursive find/content search runs as one cancellable, bounded worker and never on the UI thread |
| [0017](0017-operation-journal-and-redo.md) | One journal group per operation; operation-scoped undo and safe redo; bounded history |

ADRs 0008 (X11 placement), 0011 (thumbnail sizing) and 0013 (worker ceiling) were
implemented in Sessions 04–05. ADRs 0009, 0010 and 0012 remain proposed because they cover M3 write
operations, archives or network connection management, which are not approved. Open decisions: precise minimum supported Rust/kernel
versions; dependency provenance and packaging; final UI/branding review; Wayland
backend; future standalone media release; archive dependency approval; network
discovery mechanism. No speculative framework or dependency selection.
