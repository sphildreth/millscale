# Session 03 — keyboard, commands and usability overhaul

Date: 2026-11-28. Reference host: Linux x86_64, X11, rustc/cargo 1.100.0.

This record is engineering progress, not milestone acceptance. The repository
contract in `AGENTS.md` still says **M3 write operations remain unapproved**. That
governs the status of every filesystem-changing feature below.

## 1. What was asked and what was allowed

The task specification covers command history, file clipboard paste, copy/move to
pane, rename, new folder, trash, permanent delete and undo/redo. Those are M3
operations. Implementing them would violate the project contract, so they were
not enabled. Instead:

- every command exists in the registry with its intended default shortcuts;
- availability reports an explicit reason instead of doing nothing;
- the command palette, help, Settings, menus and strip expose them;
- non-destructive clipboard copy/cut, navigation, selection, layouts, tabs,
  profiles, customization, persistence and migration were completed.

Undo/redo was not simulated. With no executable write operation there is no
journal entry, so the commands report that state.

## 2. Baseline

Before changes:

- `cargo test --locked --workspace --release` passed (all existing targets).
- The release binary launched on X11 with synthetic directories.
- The keyboard was a hard-coded keysym `match` in `App::key`; `Command.shortcut`
  was one string; the help dialog listed every command flat; Settings → Keyboard
  was read-only.

No failing baseline test was suppressed.

## 3. Implemented work packages

| Package | Status | Evidence |
|---|---|---|
| KB-01 audit/baseline | complete | baseline tests/build/launch; inventory summarized in `design/keyboard.md` |
| KB-02 command architecture | complete | `commands.rs` registry, `App::run_command`, `App::command_reason` |
| KB-03 resolution/context | complete | `keymap.rs`, X11 normalisation, text/modal protection, repeat suppression, conflict detection |
| KB-04 default bindings | read-only commands complete; write commands reserved/disabled | profile tables + tests in `keymap.rs` |
| KB-05 clipboard/file ops | partial: URI copy/cut complete; paste/write ops blocked by M3 | `x11.rs` `path_to_uri`/`uri_to_path` tests; disabled reasons |
| KB-06 multi-pane interaction | complete for navigation/destination/swap/sync/state; writes blocked | `model.rs` traversal test; screenshots 12–13 |
| KB-07 profiles/persistence/migration | complete | config v2 tests, export/import tests |
| KB-08 help redesign | complete | screenshots 01–03 |
| KB-09 shortcuts settings | complete | screenshots 04–08 |
| KB-10 application integration | complete | menu/context/palette/F-key strip read the live keymap |
| KB-11 testing/accessibility | partial | automated unit coverage; desktop clipboard interoperability not automated |
| KB-12 docs/verification | complete except M3-dependent claims | `docs/keyboard-shortcuts.md`, `design/keyboard.md`, ADR 0007, screenshots |

## 4. Binding changes

Preserved: F1 help, F2 rename, F3 viewer, F4 edit, F5 copy, F6 move, F7 new
folder, F8 trash, F9 terminal, F10 menu, Enter open, Alt+Left/Right/Up history
and parent, Ctrl+L/F/H/R, Ctrl+T/W, Ctrl+A, Ctrl+I properties, Ctrl+Q quit.

Changed defaults:

| Binding | Before | Now |
|---|---|---|
| Ctrl+1 | detailed | thumbnail view |
| Ctrl+2 | thumbnails | detailed view |
| Ctrl+I | properties | properties (retained) + Alt+Enter alias |
| Ctrl+Shift+D | diagnostics | no default; still in menu/palette and assignable |
| Ctrl+Shift+L | — | synchronize destination directory |
| Ctrl+Shift+1..5 | — | single / dual-h / triple / quad / stacked |
| Ctrl+U | — | swap pane workspaces |
| Ctrl+Shift+T | — | reopen closed tab |
| Ctrl+N | — | new window |
| Ctrl+Space | — | toggle selection |
| Ctrl+Shift+A | — | invert selection |
| Ctrl+Plus/Minus/0 | — | thumbnail size in/out/reset |
| Alt+Enter | — | properties |
| Shift+Delete | — | permanent delete (disabled, M3) |
| Shift+F10 / Menu | — | context menu |

New profiles: Millscale (default), Classic Commander, Linux Desktop, Custom.
Linux Desktop moves F5 to Refresh and leaves Copy available only through menus,
palette and customization. Classic uses Space/Insert for selection and
Shift+Space for Quick Look.

Migration: config version 2 adds keyboard fields. Version 1 files load with the
Millscale defaults; unrelated settings are preserved. `config.rs` tests this.

## 5. Commands actually run and results

```text
$ cargo fmt --all -- --check
(no output; pass)

$ cargo clippy --locked --workspace --all-targets --release -- -D warnings
(no errors or warnings)

$ cargo test --locked --workspace
millscale-content lib: 16 passed
millscale GUI:         35 passed
worker_isolation:       9 passed
millscale-media:       22 passed
other targets:          0 passed, 0 failed
total:                 82 passed, 0 failed

$ cargo build --locked
Finished `dev` profile [unoptimized + debuginfo]

$ cargo build --locked --release
Finished `release` profile [optimized]

$ ./scripts/check.sh
== format ==
== clippy (warnings denied) ==
== locked tests ==
== locked release build ==
check.sh: all gates passed

$ ./target/release/millscale --no-session --no-cache \
    --left /tmp/ms-shots/left --right /tmp/ms-shots/right --overlay help
(window launched; screenshots captured with import -window on the live window)
```

The earlier `--release` builds in this session also completed successfully; the
final gate ran after all code and documentation changes. The later window-icon
commit (`2818141`) added two `brand` tests. A later documentation audit found that
the persisted `workers` setting was not wired to the engine; that was fixed and
covered by one regression test. The current workspace total is 85 passing tests
(16 content, 38 GUI, 9 worker-isolation, 22 media correctness).

## 6. Automated coverage added

- registry: unique namespaced ids, non-empty metadata, every command reachable,
  unique F-key slots;
- chord parse/format round trips, invalid input rejection;
- X11 normalisation: Ctrl+Shift+1, Ctrl+Plus (shifted and keypad), Ctrl+Comma,
  Ctrl+Shift+C, Ctrl+Question, Ctrl+Shift+Tab;
- all Millscale defaults resolve to the intended command;
- no ambiguous defaults in any built-in profile;
- Linux Desktop F5 = Refresh with Copy still discoverable;
- Classic selection/preview overrides;
- custom override add/remove/unbind, switch-to-Custom, conflict reporting;
- text/modal context protection (Ctrl+A/C/X/V, Space, Delete, F8);
- export/import round trip; malformed/unknown id/schema/version rejection;
- config v1 → Millscale migration, keyboard override persistence, unrelated
  setting preservation;
- file URI encoding/decoding: spaces, Unicode, `%`, non-UTF-8, malformed and
  remote URIs;
- reading-order pane traversal for all five layouts.

## 7. Manual verification performed

On the live release binary with synthetic directories:

- F1 opens the reference; typing filters it; Escape/F1 closes it.
- Settings → Keyboard Shortcuts: search, filters, profile chips, capture card,
  conflict card, Replace/Choose another/Cancel, reset command, reset all.
- Custom Rename = Ctrl+R appears immediately in Settings, the help dialog, the
  command palette and the F-key strip (F2 slot disappears).
- Switching to Linux Desktop changes the F5 strip label to Refresh and removes
  the misleading “changed” marker for inactive overrides.
- Three- and four-pane layouts show ACTIVE / TARGET → / SET TARGET; clicking
  SET TARGET designates a destination without stealing focus.
- Ctrl+1/Ctrl+2 switch view; Ctrl+Shift+3/4 switch layouts; Tab/pane focus and
  line navigation remain responsive.

Clipboard was verified live with `xclip` against the running window (isolated
config, synthetic files):

```text
$ xclip -selection clipboard -t TARGETS -o
UTF8_STRING
STRING
TARGETS
text/plain;charset=utf-8
text/uri-list
x-special/gnome-copied-files
application/x-kde-cutselection

$ xclip -selection clipboard -t text/uri-list -o
file:///tmp/ms-shots/left/alpha.txt^M
file:///tmp/ms-shots/left/beta.txt^M
file:///tmp/ms-shots/left/gamma.txt^M
file:///tmp/ms-shots/left/sub^M

$ xclip -selection clipboard -t x-special/gnome-copied-files -o
cut
file:///tmp/ms-shots/left/alpha.txt
...

$ xclip -selection clipboard -t application/x-kde-cutselection -o
1
```

`F5` (disabled Copy to pane) left the cut payload untouched. `Ctrl+Shift+C`
replaced the payload with text only: `TARGETS` contained UTF8/STRING/TARGETS/
text-plain and no URI or GNOME/KDE targets.

Not verified manually: Dolphin/Nautilus/Thunar clipboard round trips (those
applications are not driven by the harness), and any file-changing operation
(blocked by M3).

## 8. Visual evidence

`design/ui/implementation/session-03/` contains 13 screenshots from the running
application, listed in its README. There is no light theme in this build, so no
light-theme screenshot exists.

## 9. Known limitations and remaining work

- **Write operations blocked.** Paste, rename, copy/move to pane, new folder,
  trash, permanent delete and undo/redo need M3 approval and a safety design.
- **Clipboard interoperability unverified across desktops.** X11 payload
  serialization/deserialization is tested; GNOME/KDE application round trips are
  not.
- **External text paste in fields** uses Millscale's own text clipboard; reading
  arbitrary external UTF-8 selections into an edit field is not implemented.
- **New window** spawns a second process with a fresh workspace rather than a
  shared multi-window model, so shortcut edits are not live-synced across
  existing windows (they share the persisted configuration on next start).
- **Recursive search** does not exist; Ctrl+F remains a current-directory filter.
- **Some commands remain disabled for reasons older than M3:** external editor
  (F4) and terminal (F9) launch.
- **No light theme.**
- **No independent reviewer pass** for this session.

## 10. Files changed (functional summary)

- `crates/millscale-gui/src/commands.rs` — registry, metadata, categories, ids,
  per-profile defaults, short labels, registry tests.
- `crates/millscale-gui/src/keymap.rs` — new chord/profile/resolver/persistence
  model and tests.
- `crates/millscale-gui/src/app.rs` — dispatcher, key routing, text/modal
  protection, repeat suppression, help search, keyboard settings, capture,
  conflict, reset, import/export, pane destination/swap/sync/tabs/zoom, view
  defaults.
- `crates/millscale-gui/src/config.rs` — keyboard persistence, v2 format,
  migration tests.
- `crates/millscale-gui/src/x11.rs` — URI list, GNOME/KDE clipboard targets,
  key release/repeat tracking, URI tests.
- `crates/millscale-gui/src/model.rs` — four-pane reading order, traversal test.
- `crates/millscale-gui/src/render.rs` — categorized/keycap help, keyboard
  settings, conflict/capture cards, profile-aware strip/menu/palette, pane role
  chips.
- `docs/keyboard-shortcuts.md`, `docs/configuration.md`,
  `docs/getting-started.md`, `docs/troubleshooting.md`, `README.md`.
- `design/keyboard.md`, `design/adr/0007-…md`, `design/adr/README.md`,
  `design/IMPLEMENTATION.md`, `design/ROADMAP.md`, `design/ui/UX-SPEC.md`,
  `design/ui/implementation/session-03/`.
