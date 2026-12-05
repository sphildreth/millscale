# Session 11 captures — fresh directory load selection

Real X11-backend window grabs under a nested Weston/Xwayland session at
1600×1000. The fixture is synthetic and isolated:

```text
root/
  B/            (folder; listed first by folders-first)
    b1.txt … b5.txt
  a1.txt … a3.txt
```

Both panes started in `root`; the script pressed Enter on the first row (`B`).
No personal files, directories or caches are visible.

| File | State |
|---|---|
| `before-fresh-load-highlights-file.png` | Before this change: the list correctly shows `B` first, but the cursor and status line name `a1.txt` (the scan worker's first name), leaving the first folder row unselected. |
| `after-fresh-load-highlights-folder.png` | After the change: `B` is the first row and is selected; the status line names the folder `B`. |
| `after-enter-b-highlights-first-row.png` | After Enter on `B`: the new listing shows `b1.txt … b5.txt` and the first row `b1.txt` is selected. |

Capture method (throwaway fixture, headless Weston with Xwayland; the app ran
with `--backend x11`):

```bash
# B/ + a1..a3, then run the X11 backend with the fixture in both panes
DISPLAY=:1 HOME=$smoke XDG_DATA_HOME=$smoke/.local/share \
  XDG_CONFIG_HOME=$smoke/.config MILLSCALE_NO_CONFIG=1 \
  target/release/millscale --backend x11 --left "$smoke/root" \
  --right "$smoke/root" --cache-dir "$smoke/cache" --no-session
DISPLAY=:1 import -window 0x400000 "$out.png"
```
