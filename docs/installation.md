# Installation

## Requirements

| Item | Requirement |
|---|---|
| OS | Linux x86_64. x86_64 raw syscalls are currently assumed. |
| Display | Native X11, or native Wayland (xdg-shell/wl_shm). XWayland is not required and not used when a Wayland session is detected. |
| Rust | Current stable toolchain with Cargo (2024 edition). |
| Native build libraries | `libwayland-dev` and `libxkbcommon-dev` (the `wayland-client` and `xkbcommon` pkg-config files). The native Wayland backend is always compiled in, so these are required even on X11-only systems. Debian/Ubuntu package names are shown; Fedora uses `wayland-devel` and `libxkbcommon-devel`. |
| Fonts | One system TTF sans font: DejaVu, Liberation, Noto or FreeSans. Inter and Open Sans are also accepted. |
| Disk | A writable XDG cache directory for thumbnails (optional; browsing works without it). |
| Media | No FFmpeg, GStreamer, libjpeg/libavcodec or external thumbnailer is used at runtime. |
| Terminal (optional) | `xdg-terminal-exec` or a common desktop terminal for **Open in Terminal**. Missing terminals are reported; the setting accepts an absolute executable. |
| Monitors (optional) | The X RandR extension is used to identify displays for window restore; a single-screen fallback is used when unavailable. |

## Build and run

```bash
git clone <repository> millscale
cd millscale
cargo run --release
```

The first build needs network access to fetch the locked crates. Later builds can
use `--locked` and an offline Cargo cache:

```bash
cargo build --locked --release
cargo run --locked --release
```

`cargo run --release` is the intended launcher. There is no install step required
for development. Optional command-line arguments:

```text
--left DIR --right DIR   initial directories (overrides the saved session)
--w N --h N              initial window size (default 1600×1000; the WM may adjust it)
--mode detailed|thumbs   initial view for new panes
--sort name|size|date|type  initial sort for new tabs
--no-session             do not restore the last session
--service                run headless on the session bus until a request needs a window
--install-filemanager1   install the explicit per-user FileManager1 activation files
--uninstall-filemanager1 remove only the files created by --install-filemanager1
--cache-dir DIR          thumbnail cache directory (default $XDG_CACHE_HOME/millscale/thumbs)
--cache-mb N             disk cache budget override (256 MiB in the default config)
--no-cache               disable the persistent thumbnail cache
--clear-cache            clear a Millscale-owned cache at startup
-h, --help               print the complete user-facing option list
```

Advanced and scripted-run options (not needed for normal browsing):

```text
--overlay NAME           open palette|settings|quick|viewer|props|help|diagnostics|openwith|discovery
--ui-scale N             override the logical display scale (1.0–2.5; test harness)
--backend auto|x11|wayland  choose the window-system backend (auto prefers Wayland)
--script FILE            run a deterministic UI script (verification harness)
--script-log FILE        write JSONL step results for --script
--xdnd-drag WINDOW       start an XDND drag of the selection (interop harness)
--discovery-fixture FILE render a synthetic discovery report (documentation harness)
--settings-cat N         open Settings on category N (capture harness)
--exit-after SECS        exit automatically
--dump FILE              write telemetry JSON on exit
--copy-path              copy the selected path once after listing
--copy-kind KIND         full|filename|parent|directory (verification harness)
--select-all             select all entries once (verification harness)
--open-terminal          open a terminal once (verification harness)
--import-bookmarks       import GTK/Nemo bookmarks once (verification harness)
--thumb-box WxH          set the active tab thumbnail box (verification harness)
--folders-first on|off   set the active tab folders-first (verification harness)
--workspace-save NAME    save the current workspace once (verification harness)
--workspace-restore NAME restore a named workspace once (verification harness)
--workspace-rename A=B   rename a named workspace once (verification harness)
--workspace-delete NAME  delete a named workspace once (verification harness)
--scroll-bench SECS      scripted continuous-scroll benchmark
--rescan-every MS        rescan the active pane periodically
--endurance SECS         scripted navigation/scroll/settings soak
--endurance-dirs LIST    colon-separated directories for the soak
--content-workers N      decoder worker pool override for this run (default: workers setting)
--content-queue N        content scheduler queue capacity (default 256)
--content-mem-mb N       content scheduler memory permit estimate (default 320 MiB)
--worker-mem-mb N        hard aggregate decoder-worker address-space cap (default 1536 MiB)
```

## Opening folders from the desktop

See [`desktop-integration.md`](desktop-integration.md) for choosing Millscale
as the File Manager, the launch contract, on-demand D-Bus activation, the
per-user FileManager1 switch and the Nemo coexistence rules.

## Desktop entry and packaging (optional)

`contrib/millscale.desktop` is a ready local launcher; install it into
`~/.local/share/applications/` and adjust `Exec` if the binary is not on `PATH`.
`contrib/millscale.spec` builds a source RPM with
`cargo build --locked --release --bins` and installs the binary, the desktop
entry, the own-name D-Bus activation file and the bundled icons.

Local packaging is verified and reproducible:

```bash
bash scripts/repro-rpm.sh       # two byte-identical builds, artifacts in dist/repro
sudo dnf install ./dist/repro/millscale-2026.12.17-1.fc45.x86_64.rpm
millscale                       # desktop entry and icon are installed too
sudo dnf remove millscale
```

`scripts/cleanroom-rpm.sh` repeats the build and an install/uninstall test inside
a disposable rootless Fedora root (no sudo, no host filesystem writes). Local
artifacts are unsigned; the 2026.12.17 GitHub release publishes unsigned x86_64
artifacts. Distribution signing and package-repository publication remain
maintainer release steps and are not performed by these scripts. See
`design/PACKAGING.md` for the exact isolation and reproducibility guarantees.

```ini
[Desktop Entry]
Type=Application
Name=Millscale
Comment=Engineered for speed. Designed to just work.
Exec=/absolute/path/to/millscale %U
Icon=/absolute/path/to/assets/icons/png/06-app-orange/millscale-256.png
StartupWMClass=Millscale
Terminal=false
Categories=System;FileManager;
MimeType=inode/directory;x-scheme-handler/file;x-scheme-handler/trash;x-scheme-handler/recent;x-scheme-handler/computer;x-scheme-handler/network;x-scheme-handler/smb;x-scheme-handler/sftp;x-scheme-handler/dav;x-scheme-handler/davs;x-scheme-handler/ftp;x-scheme-handler/mtp;x-scheme-handler/gphoto2;
```

Prefer a tagged release or an installed package over copying the repository into
a system directory. The binary also sets the X11 `_NET_WM_ICON`
property from the embedded orange app mark, so window managers and taskbars show
the correct icon even when launched from a terminal. The application performs no
network access and does not check for updates.

## Verify the build

```bash
./scripts/check.sh
```

This runs formatting, Clippy with warnings denied, the locked workspace tests and a
locked release build. Media correctness tests are deterministic and do not require
FFmpeg.

## Uninstall

Development builds leave only:

- the binary/target directory (delete `target/`),
- `$XDG_CONFIG_HOME/millscale/` (settings, session and optional
  `keyboard-shortcuts` export),
- `$XDG_CACHE_HOME/millscale/thumbs/` (thumbnails, marked as Millscale-owned).

Deleting those directories is safe while Millscale is not running. Never point
`--cache-dir` at a directory containing unrelated files: Millscale refuses to claim
a non-empty directory without its ownership marker, and `--clear-cache` only removes
its own shard entries.

## Local packages

Millscale builds two unsigned local package formats from the same binary:

```bash
scripts/repro-rpm.sh                 # dist/repro/*.rpm + SHA256SUMS
scripts/build-deb.sh                 # dist/deb/millscale_<version>_amd64.deb
scripts/check-deb.sh                 # install/run/remove in a disposable root
```

The DEB installs `/usr/bin/millscale`, the desktop entry, the AppStream
metainfo, the man page, all hicolor icon sizes, the MIT copyright,
`THIRD_PARTY.md` and the vendored `wmv-decoder` MPL-2.0 license text. The RPM
installs the same files under its license/doc directories. The packages are
byte-reproducible. The build scripts do not sign or publish; the GitHub release
is unsigned and package-repository publication is a maintainer action.

### Signed third-party channels

`scripts/make-apt-repo.sh` and `scripts/make-dnf-repo.sh` build signed
apt/dnf repositories from the built `.deb`/`.rpm` using a maintainer-owned
OpenPGP key. `scripts/check-apt-repo.sh` and `scripts/check-dnf-repo.sh` install,
validate and remove the package from those repositories in clean containers;
`scripts/test-signing-key.sh` creates a throwaway test key for CI.

The repositories are not published yet. When the maintainer publishes them, the
documented setup is:

```bash
# apt (Debian/Ubuntu)
curl -fsSL https://download.example.invalid/millscale/RPM-GPG-KEY-millscale.asc \
  | sudo gpg --dearmor -o /usr/share/keyrings/millscale-archive-keyring.gpg
echo "deb [signed-by=/usr/share/keyrings/millscale-archive-keyring.gpg] \
  https://download.example.invalid/millscale/apt stable main" \
  | sudo tee /etc/apt/sources.list.d/millscale.list
sudo apt update && sudo apt install millscale

# dnf (Fedora)
sudo rpm --import https://download.example.invalid/millscale/RPM-GPG-KEY-millscale
sudo curl -fsSL https://download.example.invalid/millscale/millscale.repo \
  -o /etc/yum.repos.d/millscale.repo
sudo dnf install millscale
```

The key fingerprint and the real host are **not yet published**; the placeholder
host above is deliberately invalid. COPR/PPA/Flathub publication requires
maintainer accounts, a signing key and explicit authorization
(`design/development/DISTRIBUTION-DECISION.md`), and is not performed by these
scripts. Flatpak manifest: `contrib/flatpak/org.millscale.Millscale.json`;
COPR/PPA notes: `contrib/copr/README.md`, `contrib/ppa/README.md`.

### Deploying to multiple Fedora 45 workstations

Build one reproducible RPM on a build host, then distribute that same artifact:

```bash
bash scripts/repro-rpm.sh
(cd dist/repro && sha256sum -c SHA256SUMS)
rpm -qip dist/repro/millscale-*-1.fc45.x86_64.rpm
```

The main package is
`dist/repro/millscale-<version>-1.fc45.x86_64.rpm`; the debuginfo/debugsource
companions are for debugging and do not need to be installed. Direct install on
each workstation:

```bash
sudo dnf install ./millscale-<version>-1.fc45.x86_64.rpm
rpm -q millscale
millscale --help >/dev/null
bash scripts/verify-fedora-cinnamon.sh    # from a source checkout on that host
```

The verification script needs the source checkout plus `cargo`/`rust`,
`dbus-run-session`, `desktop-file-validate`, `appstreamcli`, `findutils`, `rpm`
and `util-linux`. On Fedora these are provided by `cargo`, `rust`,
`dbus-tools`/`dbus-daemon`, `desktop-file-utils`, `appstream`, `findutils`,
`rpm` and `util-linux`. Its virtual-URI launches need a graphical session; for
an automated headless run use `xvfb-run -a` (packages
`xorg-x11-server-Xvfb` and `xauth`). Minimal container images often enable
`tsflags=nodocs`; install with `dnf --setopt=tsflags= install <rpm>` there so the
man page is present for the payload check.

For a self-hosted local/private repository, sign and index that same RPM with a
maintainer key:

```bash
GPG_KEY_ID=<key-id> bash scripts/make-dnf-repo.sh
# dist/channels/dnf/{x86_64,RPM-GPG-KEY-millscale,SHA256SUMS}
# Verify in a disposable Fedora container with that directory mounted at /repo:
# REPO=/repo bash scripts/check-dnf-repo.sh
```

Serve `dist/channels/dnf/` from an HTTPS host you control (or use a
`file://` path for a mirror on the workstation). A workstation repository file
is:

```ini
[millscale]
name=Millscale
baseurl=https://<host>/millscale/x86_64
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=https://<host>/millscale/RPM-GPG-KEY-millscale
```

Then `sudo rpm --import https://<host>/millscale/RPM-GPG-KEY-millscale`,
install that `.repo` file under `/etc/yum.repos.d/millscale.repo`, and run
`sudo dnf install millscale`. The repository key and any hosted URL are
maintainer-controlled; the scripts create local artifacts and do not upload or
publish them. COPR/PPA/Flathub and public signed channels remain a separate,
maintainer-only release action.

After the package is installed, **each user** chooses Millscale in
**Preferred Applications** and, if they want FileManager1 when Millscale is
closed, runs `millscale --install-filemanager1` once. Package installation does
not change either association or mask Nemo. Cinnamon desktop icons remain
`nemo-desktop`-owned until the user changes **Cinnamon Settings → Desktop**; see
[`desktop-integration.md`](desktop-integration.md). The full manual-qualification
steps are in
[`design/development/FEDORA-45-CINNAMON-CHECKLIST.md`](../design/development/FEDORA-45-CINNAMON-CHECKLIST.md).

### Distribution source packages

Build one offline source tarball with the vendored crates and a
`.cargo/config.toml` source replacement:

```bash
scripts/make-vendored-source.sh
# dist/source/millscale-<version>.tar.gz
```

Debian:

```bash
tar -xzf dist/source/millscale-<version>.tar.gz
cd millscale-<version>
dpkg-buildpackage -us -uc -b -d
lintian --fail-on error ../millscale_*.deb
```

Fedora:

```bash
rpmbuild -bb --nodeps   --define "_sourcedir $PWD/dist/source"   --define "millscale_version <version>" contrib/millscale.spec
```

The source package builds with `CARGO_NET_OFFLINE=true` and fails early if
`vendor/` is missing. `debian/tests/control` runs the installed binary's help
path; the RPM `%check` validates the desktop entry, AppStream metadata and the
binary. CI runs both build/install/remove paths in clean Debian and Fedora
containers (`scripts/check-packaging-deb.sh`,
`scripts/check-packaging-rpm.sh`).
