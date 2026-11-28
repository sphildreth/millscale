# Session 03 — keyboard and command UI evidence

All screenshots were captured from the running release binary on 2026-11-28,
X11 (`DISPLAY=:0`), 1600×1000 logical pixels, default dark theme.

Isolation: the application was launched with `MILLSCALE_NO_CONFIG=1`,
`XDG_CONFIG_HOME=/tmp/ms-shots/cfg`, `XDG_CACHE_HOME=/tmp/ms-shots/cache`,
`--no-cache`, `--no-session`, and synthetic directories under `/tmp/ms-shots`.
No personal files are visible or used.

```bash
XDG_CONFIG_HOME=/tmp/ms-shots/cfg \
XDG_CACHE_HOME=/tmp/ms-shots/cache \
MILLSCALE_NO_CONFIG=1 \
./target/release/millscale --no-session --no-cache \
  --left /tmp/ms-shots/left --right /tmp/ms-shots/right \
  --overlay help --exit-after 400
```

Screenshots were taken with `import -window <id>` on the application window.
Keyboard/mouse states were driven through XTEST against the live window; no
mockups were produced.

| File | State |
|---|---|
| `01-keyboard-help.png` | Keyboard shortcuts reference, Millscale profile, categorized, no disabled graying |
| `02-keyboard-help-custom.png` | Same dialog after Rename was rebound to `Ctrl+R`; profile footer reads Custom |
| `03-keyboard-help-search.png` | Search `copy` → Copy to pane, Copy, Copy path |
| `04-settings-keyboard.png` | Settings → Keyboard Shortcuts: profile chips, search, filters, command table |
| `05-profile-selector.png` | Linux Desktop selected; F5 now Refresh in the strip and table; inactive custom overrides are not marked changed |
| `06-shortcut-capture.png` | Capture card for Rename, including the separate **Assign Escape** control |
| `07-shortcut-conflict.png` | `Ctrl+R` conflict: existing owner Refresh, target Rename, three resolutions |
| `08-customized-settings.png` | Conflict resolved; profile Custom, Rename = `Ctrl+R`, changed marker |
| `09-command-palette-custom.png` | Command palette displays the customized `Ctrl+R` shortcut |
| `10-fkey-default.png` | Default Millscale function-key strip: Help, Rename, Viewer, Edit, Copy, Move, New Folder, Trash, Terminal, Menu |
| `11-fkey-linux-desktop.png` | Linux Desktop strip: F5 is Refresh, not Copy |
| `12-three-pane-active-target.png` | Three panes: left ACTIVE, right-top TARGET →, right-bottom SET TARGET |
| `13-four-pane-active-target.png` | Four panes after designating bottom-left: bottom-left TARGET →, other non-active panes SET TARGET |

## Not captured

- **Light theme:** this build has a single dark theme; there is no light theme to
  capture. Reported as unsupported rather than fabricated.
- **Desktop clipboard interoperability:** Dolphin, Nautilus and Thunar are not
  available in the automated harness. The X11 payloads are unit-tested for
  encoding/decoding, but cross-application copy/move is not claimed as verified.
- **File-operation dialogs and undo/redo:** write operations are M3-gated and
  intentionally disabled; there is no operation to confirm or undo.

## Observations

- Categories stay together when columns are packed; headers are not separated
  from their rows.
- The F-key strip resolves through the active profile (F5 Copy vs F5 Refresh).
- The help reference hides unassigned commands (for example Refresh after its only
  shortcut moved to Rename) while Settings still lists them under Unassigned.
- Active/destination state is textual (`ACTIVE`, `TARGET →`, `SET TARGET`) as well
  as coloured.
