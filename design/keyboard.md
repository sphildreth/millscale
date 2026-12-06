# Keyboard and command architecture

Status: implemented in Session 03, except filesystem-changing operations, which
remain gated by the M3 approval rule in `AGENTS.md`.

This document describes the actual implementation. User-facing documentation is
in [`docs/keyboard-shortcuts.md`](../docs/keyboard-shortcuts.md).

## 1. Command registry

`crates/millscale-gui/src/commands.rs` is the only command table.

Each `Command` has:

- stable namespaced id (`file.rename`, `navigation.back`, …), never localised;
- label and description;
- `Category` (Navigation, File operations, Clipboard, Selection, Preview, Panes
  and layouts, Tabs and windows, View and sorting, Tools, Application);
- canonical F-key slot (for the strip) or none;
- three immutable default shortcut lists (Millscale, Classic Commander, Linux
  Desktop);
- execution contexts (`FileListing`, `TextInput`, `Modal`);
- destructive and repeatable flags;
- palette and reference discoverability.

`App::run_command(Cmd)` is the single dispatcher. `App::command_reason(Cmd)` is
the single availability authority. Menus, context menus, the palette, the F-key
strip, tooltips and keyboard events all call these. No UI surface implements file
operations separately.

## 2. Chords and normalisation

`keymap::Key` covers printable characters, function keys, navigation keys,
`Menu`, `Space` and keypad variants. `Chord` carries `Ctrl`, `Alt`, `Shift` and
`Super`.

`keymap::from_x11` normalises a keysym plus modifier state:

- `Ctrl+Shift+1` arrives as `!` on a US layout and is folded to `Ctrl+Shift+1`;
- `Ctrl+Plus` accepts both shifted `=` and keypad `+`;
- `Ctrl+Question` accepts `?` regardless of the physical layout used to type it;
- letters are lowercased and `Shift` remains part of the chord;
- numeric-keypad digits, operators and Enter are mapped to their logical keys.

Canonical text form is `Ctrl+Alt+Shift+Super+Key`, parsed by `parse_chord` and
used by config, export/import and the UI. Display order is Ctrl, Alt, Shift,
Super, key. No persistence format stores a keysym.

## 3. Profiles and resolution

`keymap::Profile` is `Millscale`, `ClassicCommander`, `LinuxDesktop` or `Custom`.
`Keymap` stores the active profile, the custom base and overrides.

```
effective(cmd) = overrides[cmd]            when active == Custom
               = defaults[base][cmd]       otherwise
```

`effective` is materialised into `BTreeMap<Cmd, Vec<Chord>>` and a reverse
`HashMap<Chord, Cmd>` when the profile or an override changes. Resolution is a
single lookup; conflict detection iterates only on capture/import, not on key
presses.

Context handling happens before/around resolution:

- `edit.is_some()` routes to text editing, so `Ctrl+C`, `Ctrl+X`, `Ctrl+V`,
  `Ctrl+A`, `Ctrl+Z`, Space, Delete and arrows never reach file commands;
- an open modal routes to `overlay_key`; destructive listing commands cannot leak;
- shortcut capture consumes the event before dispatch and never executes it;
- the listing resolves only commands whose contexts include `FileListing`;
- key auto-repeat is ignored for non-repeatable and destructive commands. The
  pressed-key set is maintained from X11 KeyPress/KeyRelease events.

## 4. Conflict handling

`Keymap::conflict(cmd, chord)` returns the other owner when contexts overlap.
`Keymap::ambiguities()` enumerates duplicates for tests and import validation.

- Built-in profiles must be unambiguous; a unit test asserts this for all three.
- Capturing a conflicting chord opens a card naming the chord, the existing owner
  and the intended command. The user chooses Replace assignment, Choose another
  or Cancel. Replace removes the chord from the previous owner before assigning.
- Import validates structure, version, command ids, chord syntax and conflicts
  before replacing the live `Keymap`. A rejected import leaves the working config
  untouched.

## 5. Persistence and migration

`config` version 2 stores:

```
keyboard_profile = millscale|classic-commander|linux-desktop|custom
keyboard_base = millscale|classic-commander|linux-desktop
keyboard_override.<command-id> = Chord[, Chord...]
```

An empty value is an explicit unbind. Absence means inherit. Unknown command ids
produce a warning and are skipped. Version 1 files have no keyboard fields and
therefore load the Millscale defaults, which is the documented migration policy.
`Config::keymap()` and `Config::set_keymap()` are the only bridge.

Export/import uses `$XDG_CONFIG_HOME/millscale/keyboard-shortcuts`, a versioned
`key = value` document with `profile`, `base` and `bind.<command-id>` lines. It
contains no paths, history, credentials or unrelated settings. `Keymap::export`
and `Keymap::import` are pure and unit-tested.

## 6. Interaction surfaces

All of these read the live `Keymap`:

- keyboard dispatch (`App::key`);
- F-key strip (`App::fkey_command`, `Command::short_label`);
- menu and context menu (`App::shortcut_text`);
- command palette (search over label, description, category and active shortcuts);
- keyboard help dialog (`help_sections` filters through `Keymap::effective`);
- Keyboard Shortcuts settings;
- pane `ACTIVE`/`TARGET`/`SET TARGET` chips.

Changing a profile or override calls `save_keymap`, which updates `Config`,
persists (unless `MILLSCALE_NO_CONFIG`), and invalidates the window. There is no
second cached display list.

## 7. Multi-pane model

`PaneId` identity and `LayoutNode` predate this work (ADR 0003). Additions:

- `active` is the keyboard pane; `target` is the destination.
- Two visible panes: the non-active pane is always the destination.
- Three/four panes: the destination is explicit and kept across focus changes. A
  non-destination pane renders a `SET TARGET` control; clicking it changes the
  destination without stealing focus. `Next destination pane` is also a palette
  command (no default shortcut).
- Traversal order is `LayoutNode::leaves()`: reading order. The four-pane preset
  is built as two rows so the order is top-left, top-right, bottom-left,
  bottom-right.
- Layout changes grow the pane vector instead of destroying it; existing tabs,
  histories, view modes, sorting and hidden-file state survive. Target is
  validated against the visible set; invalid or self targets are resolved to a
  visible non-active pane.
- `Ctrl+U` swaps the two pane workspaces and focus, not just directory paths.
- `Ctrl+Shift+L` navigates only the destination pane and does not change focus.

## 8. Clipboard

`Ctrl+C`/`Ctrl+X` claim X11 `CLIPBOARD` and advertise:

- `TARGETS`;
- `UTF8_STRING`, `STRING`, `text/plain;charset=utf-8` (newline-separated paths);
- `text/uri-list` (RFC 3986 `file:` URIs, CRLF terminated);
- `x-special/gnome-copied-files` (`copy`/`cut` line followed by URIs);
- `application/x-kde-cutselection` (`1`/`0`).

`path_to_uri` percent-encodes non-unreserved bytes, preserving spaces, `%`,
Unicode and non-UTF-8 names. `uri_to_path` validates and decodes; it is retained
for the M3 paste path and covered by unit tests. Selection-clear drops the stored
payload and the cut state. No file content is read for copy/cut.

`F5`/`F6` do not touch the clipboard. `Ctrl+Shift+C` sets only text; it removes the
file payload so the clipboard is not ambiguously both a file list and a path list.

Paste, copy-to-pane, move-to-pane, rename, new folder, trash and permanent delete
are implemented as commands with availability reasons and execute through the
operation worker. Undo and redo operate on bounded operation groups (ADR 0017):
rename, move, Trash and new folder are redoable; copy and archive operations are
undo-only because they are not replayed. Availability is reported honestly.

## 9. Testing

Unit coverage in `keymap.rs`:

- unique/well-formed ids, category references, F-key uniqueness, discoverability;
- chord parse/format round trips;
- X11 normalisation of shifted punctuation, keypad and uppercase letters;
- every Millscale default resolves to the intended command;
- no ambiguous defaults in any built-in profile;
- Linux Desktop F5=Refresh with Copy still discoverable;
- Classic selection/preview overrides;
- custom add/remove/unbind, profile switch-triggered Custom, conflict reporting;
- text/modal context protection;
- export/import round trip and atomic rejection.

`config.rs` adds version 1 → Millscale migration and keyboard override round-trip
tests. `x11.rs` covers URI encoding/decoding including Unicode, spaces, `%` and
non-UTF-8 bytes. `model.rs` covers reading-order traversal for every layout.

Not covered automatically: real desktop clipboard interoperability (Dolphin,
Nautilus, Thunar), because those applications are not part of the test harness.
It must be verified manually and reported honestly.

## 10. Performance

- No filesystem or config read on the key path.
- Index rebuild only on profile/override change.
- Registry is a static slice.
- Palette/help/settings derive their lists on demand from that static slice and
  the current effective map; no duplicate caches.
- Command availability is a small match with no I/O.
- Existing asynchronous directory/metadata/thumbnail work is unchanged.
