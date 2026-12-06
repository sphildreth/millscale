# Implementation screenshots — index

| Capture set | Contents |
|---|---|
| [`readme/`](readme/README.md) | Current landing-page stills and animated tour, used by the root README |
| [`session-03/`](session-03/README.md) | Keyboard reference, profile selector, shortcut capture/conflict and active/target pane evidence |
| [`session-09/`](session-09/README.md) | XDG `Open with…` chooser, MIME detection and recommended/default application evidence |
| [`refresh-icon/`](refresh-icon/README.md) | Before/after refresh glyph and the in-app pane control |
| [`about/`](about/README.md) | About Millscale in all six themes, transitive attribution, Copy Info, scaling and native Wayland |
| [`session-02/`](session-02/README.md) | Visual refinement, per-pane controls, settings, properties, diagnostics and format coverage |
| Root `*.png` files below | Session 01 foundation captures, retained as historical evidence |

The root README uses the current capture set in [`readme/`](readme/README.md).
These are real captures of the Session 01 build on the reference X11 host, not
mockups. They use only synthetic fixtures generated locally:
`/tmp/ms-showcase` (project files copied from this public repository, generated
gradient images, FFmpeg-generated test-pattern clips) and `/tmp/ms-perf/mixed3000`
(2000 synthetic gradient photo entries plus 1000 hardlinks to a generated 1 s
test clip). No personal media, home paths, filenames, logs or caches appear.

| File | State |
|---|---|
| `01-main-dual-pane.png` | 1920-wide dual pane, detailed project listing + video gallery, left active, right target |
| `02-command-palette.png` | `Ctrl+K` palette with help selected |
| `03-quick-look.png` | `Space` Quick Look on an H.264 clip with duration/codec metadata |
| `04-settings-appearance.png` | `Ctrl+,` → Appearance category |
| `05-thumbnail-gallery-3000.png` | Single pane, 3000-entry mixed gallery filtered to 1000 videos |
| `06-four-pane-layout.png` | Four-pane grid with project, videos and pictures |

Capture method:

```bash
XDG_CONFIG_HOME=/tmp/ms-shot-config XDG_CACHE_HOME=/tmp/ms-shot-cache \
  target/release/millscale --left /tmp/ms-showcase/project \
  --right /tmp/ms-showcase/videos --w 1920 --h 1080
# window id by _NET_WM_PID, then ImageMagick:
import -window "$WID" design/ui/implementation/01-main-dual-pane.png
```

Synthetic video fixtures were produced with FFmpeg (`testsrc2`, `smptehdbars`,
`rgbtestsrc`, `testsrc`) only as development fixtures; they are not runtime
dependencies and are not committed. The four-pane capture was resized by the
divider drag test and uses the live session state (no retouching).

Known visual differences from the approved references (also listed in
`DESIGN-SYSTEM.md`): the host font is DejaVu Sans rather than Inter; Quick Look has
no playback controls by design; the screenshots show the sidebar expanded rather
than the master mockup's icon rail. Session 07 file-operation dialogs are under
`session-07/`.
