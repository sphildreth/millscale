# Session 02 implementation screenshots

Real captures of the read-only alpha on the reference X11 host. No retouching.
Fixtures are synthetic: generated test-pattern images/videos and files copied from
this public repository. No personal media, paths, caches or logs appear.

| File | State |
|---|---|
| `01-main-dual-pane.png` | 1920-wide dual pane, detailed project listing + thumbnail gallery, active/target chips |
| `02-thumbnail-gallery.png` | Per-pane gallery controls and thumbnail-size slider |
| `03-command-palette.png` | `Ctrl+K` palette with enabled/disabled state and scroll indicator |
| `04-quick-look.png` | Quick Look on a video still with duration/codec/dimensions |
| `05-settings.png` | Preferences-style Settings, General category |
| `06-settings-appearance.png` | Appearance category with live token preview |
| `07-properties.png` | Read-only Properties |
| `08-four-pane-layout.png` | Four-pane workspace |
| `09-wmv1-refused.png` | WMV1 reported as unsupported, no corrupt thumbnail |
| `10-format-coverage.png` | Gallery containing MKV/AVI/HEVC/WMV2 synthetic clips |
| `11-diagnostics.png` | Diagnostics with decoder worker faults and aggregate memory |
| `12-corner-detail.png` | Unretouched 3× pixel enlargement of dialog, focus and button corners |

Capture method:

```bash
XDG_CONFIG_HOME=/tmp/ms-shot-config XDG_CACHE_HOME=/tmp/ms-shot-cache \
  target/release/millscale --left /tmp/ms-showcase/project \
  --right /tmp/ms-showcase/videos --w 1920 --h 1080 --no-session
# window id by _NET_WM_PID, then ImageMagick:
import -window "$WID" design/ui/implementation/session-02/01-main-dual-pane.png
```

Overlays use the deterministic `--overlay palette|settings|quick|props|help|diagnostics`
capture switch. This switch only opens an existing overlay; it does not fake data.
`12-corner-detail.png` is a nearest-neighbour 3× crop of three corners in
`05-settings.png`; it has no resampling, retouching or synthetic pixels.

The 3000-entry gallery and hardlink corpus remain scheduling tests, not evidence of
3000 unique video decodes. Host font is DejaVu Sans, not the references' Inter-like
face; Quick Look deliberately has no playback controls.
