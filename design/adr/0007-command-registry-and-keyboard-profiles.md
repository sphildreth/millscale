# ADR 0007 — One command registry and profile-driven keyboard resolution

- Status: accepted (Session 03)
- Date: 2026-11-28
- Supersedes: none
- Related: ADR 0003 (pane model), ADR 0005 (renderer)

## Context

Session 02 already had a command id enum used by the F-key strip, menu, context
menu and command palette, but keyboard handling was a hard-coded `match` on X11
keysyms. Shortcut text was a single `&'static str` per command, the help dialog
listed every command in a flat two-column list, and the Settings keyboard section
was read-only. That could not support three built-in profiles, user overrides,
multiple shortcuts per command, context protection or live propagation without
duplicating facts in several places.

## Decision

1. **One registry.** `commands.rs` owns the stable command id, display label,
   description, category, canonical F-key slot, per-profile default shortcut
   strings, contexts, destructive/repeatability flags and discoverability flags.
   Execution stays in `App::run_command`; availability stays in
   `App::command_reason`. Every surface invokes that path.
2. **One chord type and normaliser.** `keymap.rs` defines `Key`, `Chord`,
   `from_x11`, parsing/formatting, built-in profiles, the override map, conflict
   detection, export/import and the resolution index. Shifted punctuation is
   folded to the physical key; `+` and `?` are logical keys so shifted `=` and
   keypad `+` agree.
3. **Profiles are data.** Built-in profiles are immutable default lists indexed
   by profile. Custom is a base profile plus `BTreeMap<Cmd, Vec<Chord>>`; an empty
   vector deliberately unbinds. Editing while a built-in profile is active
   switches to Custom and keeps the built-in as its base.
4. **Resolution is indexed.** The map is rebuilt only when a profile or override
   changes. A key press is one hash lookup, not a scan of the registry or a disk
   read. Text controls and modals are checked before the index, and the index
   itself is context-filtered so editing keys cannot leak.
5. **Persistence is additive.** `config` version 2 adds `keyboard_profile`,
   `keyboard_base` and `keyboard_override.<command-id>`. Version 1 files load
   unchanged and receive the Millscale defaults. No old rebindings existed to
   migrate because rebinding was not previously persisted.
6. **Conflict resolution is explicit.** Applying or importing a map that assigns
   one chord to two commands in overlapping contexts is rejected or surfaced as a
   Replace/Choose another/Cancel choice. Built-in profiles are validated in tests.

## Consequences

- Adding a command means one registry entry; the help dialog, settings table,
  palette, menu and strip pick it up automatically.
- A profile is a mapping, not a second implementation. Commander operations work
  identically under every profile.
- The keyboard reference and settings cannot go stale: both resolve through the
  live `Keymap`.
- Write operations remain M3-gated. The registry and clipboard copy/cut path are
  implemented, but paste, rename, copy/move to pane, trash, permanent delete and
  undo/redo report a disabled reason rather than performing filesystem changes.

## Alternatives rejected

- **Separate keyboard crate/framework:** unnecessary dependency and lifecycle for
  a small, testable data model.
- **Per-surface shortcut strings:** exactly the duplication this ADR removes.
- **Mutating built-in profiles:** makes reset and profile switching ambiguous.
- **Silent conflict replacement:** violates the "never guess" safety rule.
