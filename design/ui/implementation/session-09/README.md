# Session 09 captures

All captures are real X11 window grabs from the Session 09 build on the
reference host (Fedora 45, X11, 1600x1000 window). Fixtures are disposable
synthetic files under a private `mktemp -d` home; no personal files, filenames
or caches are visible.

| File | State |
|---|---|
| `open-with-chooser.png` | `Open with…` with a synthetic `photo.png` selected: detected MIME `image/png`, recommended applications first, search field, `Default`/`Recommended` badges and the keyboard footer |
| `xdnd-drop-confirm.png` | An external XDND source dropped two synthetic files into the active pane; Millscale negotiated `XdndActionCopy`, received the `text/uri-list`, and asks for explicit confirmation before copying |
| `scale-1.00.png` … `scale-2.50.png` | The same synthetic picture folder at 100%, 125%, 150%, 200% and 250% logical scale (single pane at 250% because the logical width is 640 px). Typography, icons, chrome, rows, columns and thumbnails scale together; the detail columns shrink and ellipsize rather than overlapping |
| `scale-2.00-thumbs.png` | Thumbnail gallery at 200%: decoded thumbnails are requested at physical size and fit their logical cells without clipping, next to a narrow detail pane whose columns stay separated |
| `wayland-app-auto.png` | The real Millscale application running natively under Weston 15 (no XWayland), auto-selected from `WAYLAND_DISPLAY` while an X11 `DISPLAY` was also present |
| `scroll-clip-fix.png` | Thumbnail pane after wheel scrolling; the top partial cell is clipped to the list rectangle instead of painting over the tab/crumb bars (regression fix) |
| `archive-inspector.png` | Archive contents overlay opened through the command palette for a synthetic ZIP fixture |
| `trash-listing.png` | Trash overlay with a single synthetic `.trashinfo` entry, run with mount-trash enumeration disabled for isolation |
| `wayland-app-paste.png` | Native Wayland clipboard: an external `wl-copy` URI list was pasted with Ctrl+V and routed into the normal confirmation dialog |
| `wayland-scale-1.25.png` | Native Wayland at 125% using wp_viewporter and `--ui-scale 1.25`; full two-pane UI in a 1000×700 physical window |
| `wayland-scale-1.50.png` | Native Wayland at 150% (`--ui-scale 1.5`); window extends under the Weston panel at the capture edge |
| `wayland-scale-2.00.png` | Native Wayland on a 200% output after the physical/logical surface split; correct 2x UI, no tiling or crop |
| `wayland-app-scale-2.png` | The same native Wayland application on a 200% Weston output; one correctly scaled UI after the source-stride fix, with pointer-hover tooltip visible |
| `wayland-app-palette.png` | Native Wayland keyboard path: Ctrl+K delivered through wl_keyboard/xkbcommon opened the real command palette |
| `wayland-smoke.png` | Native Wayland: the protocol/dependency smoke client (Smithay client toolkit, xdg-shell, wl_shm) rendering an animated test pattern in a nested Weston compositor. This validates the backend plumbing, not yet the full application |
| `accessibility-focus-ring.png` | Settings → Performance at 125%: the focused row carries the orange focus outline, alongside the category selection, labels and secondary text at the reviewed contrast levels |
| `network-discovery.png` | The bounded SMB/NFS discovery overlay rendered from a synthetic report fixture (no network query): SMB/NFS badges, mounted endpoints with their local paths, unmounted endpoints with canonical remote paths, and the bounds/credentials footer |

Capture method:

```bash
smoke=$(mktemp -d)
mkdir -p "$smoke/pics" "$smoke/.local/share" "$smoke/.config"
printf x > "$smoke/pics/photo.png"
HOME=$smoke XDG_DATA_HOME=$smoke/.local/share XDG_CONFIG_HOME=$smoke/.config \
  XDG_DATA_DIRS=/usr/share MILLSCALE_NO_SESSION_RESTORE=1 \
  target/debug/millscale --left "$smoke/pics" --right "$smoke/pics" \
  --cache-dir "$smoke/cache" --no-session --overlay openwith --exit-after 40
WID=$(xprop -root _NET_CLIENT_LIST | ...)   # matched via WM_CLASS=millsic,Millscale
import -window "$WID" design/ui/implementation/session-09/open-with-chooser.png
```

The chooser state (loading, MIME detection, recommended ordering, search
filtering, default marking) is additionally covered by the `openwith::tests`
unit suite; this capture is the visual/interaction evidence.
