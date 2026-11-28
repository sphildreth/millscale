# README capture set

These are actual captures of the 0.0.1 build on 2026-11-28, X11 (`DISPLAY=:0`),
1600×1000 logical pixels and the default dark theme. They are used by the root
[`README.md`](../../../../README.md). No mockups were produced.

The fixture tree under `/tmp/ms-readme` contained only synthetic data:

- `photos/`: generated gradient images with neutral study names.
- `videos/`: the public synthetic media fixtures copied from
  `crates/millscale-media/fixtures`.
- `project/` and `docs/`: public repository files, used for detailed listings.

No personal media, home paths or caches appear. The application ran with isolated
`XDG_CONFIG_HOME`/`XDG_CACHE_HOME`, `--no-cache`, and the session below. Captures
were taken with `import -window <id>` against the actual application window.

| File | State |
|---|---|
| `millscale-main.png` | Image gallery left, detailed video listing right, image selected |
| `millscale-quick-look.png` | `--overlay quick` on the selected image |
| `millscale-command-palette.png` | `--overlay palette` |
| `millscale-four-pane.png` | Four-pane session: photos, videos, project files and documentation |
| `demo.gif` | 12 s, 1400×875 looping tour of the four stills |

The animated tour was assembled from the PNGs; all stills remain available for
readers who block animation. `millscale-main.png` is the current primary still.
