# Session 04 captures

All images use synthetic directories under `/tmp` and generated JPEG gradients.
No personal media, filenames or paths are included.

| File | Shows | Capture |
|---|---|---|
| `sort-menu.png` | Bookmarks with labels and a dimmed unavailable target; pane-header sort menu; adjacent direction control | `millscale --no-session --left /tmp/ms-fixture --right /tmp/ms-fixture/album --mode thumbs --overlay sort` at 1600×1000 |
| `thumbnail-presets-settings.png` | Settings → Thumbnails with editable Small/Medium/Large/Extra-large/XXL logical boxes | `--overlay settings --settings-cat 2` |
| `four-pane-independent.png` | Four panes with different sort fields, folders-first states and 150×112 / 221×166 / 320×240 / 500×375 logical thumbnail boxes; 3840×2160 window, `Xft.dpi: 120` | Session v3 with four tabs, restored on launch |
| `final-main.png` | Final release-binary smoke run: labelled bookmarks, dimmed unavailable target, XXL gallery, per-pane slider | `--no-session --mode thumbs --thumb-box 400x300` at 1600×1000 |
| `slow-mount-isolation.png` | Delayed SFTP/FUSE mount on the left (metadata pending, UI responsive), local fixture on the right | rclone SFTP + 300 ms delay proxy, 1600×1000 |
| `workspace-restore.png` | Named workspace restored; status bar shows “Restored workspace Two” | `--workspace-restore Two`, 1600×1000 |
| `mouse-buttons-settings.png` | Settings → Desktop with configurable mouse back/forward button rows | `--overlay settings --settings-cat 4`, 1600×1000 |
| `mouse-button-capture.png` | Capture card after clicking “Mouse back button”; next side button is assigned | `--overlay settings --settings-cat 4`, 1200×800 |

The 4K capture intentionally shows small UI text: thumbnail requests honour the
display scale, but whole-UI HiDPI scaling remains MS-203. The window decoration is
provided by the desktop and is not part of Millscale's theme.
