# Fedora source-RPM definition. Build from the vendored source tarball produced
# by scripts/make-vendored-source.sh; the build itself is offline.
Name:           millscale
%{!?millscale_version:%global millscale_version 2026.12.17}
# Fedora's shebang mangle pass mistakes Rust inner attributes (`#![...]`) in
# vendored sources copied into debugsource for shebangs. The package installs no
# scripts, so disabling the pass is safe and keeps the debug companions buildable.
%global __brp_mangle_shebangs %{nil}
Version:        %{millscale_version}
Release:        1%{?dist}
Summary:        Native Rust multi-pane file manager
License:        MIT
URL:            https://github.com/sphildreth/millscale
# The release asset contains the upstream tree plus vendor/ and
# .cargo/config.toml, so the build needs no network.
Source0:        https://github.com/sphildreth/millscale/releases/download/v%{version}/%{name}-%{version}.tar.gz
ExclusiveArch:  x86_64
BuildRequires:  cargo rust
BuildRequires:  wayland-devel libxkbcommon-devel
BuildRequires:  desktop-file-utils appstream
Requires:       hicolor-icon-theme
Requires:       xdg-utils

%description
Millscale is a native Rust, X11 and Wayland file manager with multi-pane
browsing, in-process thumbnails, bookmarks, safe file operations, Trash,
archive support and desktop file-manager integration. Decoding and filesystem
work run on bounded workers.

%prep
%autosetup -n %{name}-%{version}

%build
export CARGO_NET_OFFLINE=true
cargo build --locked --release --bins

%check
desktop-file-validate contrib/millscale.desktop
appstreamcli validate --no-net contrib/org.millscale.Millscale.metainfo.xml
./target/release/millscale --help >/dev/null

%install
install -Dm755 target/release/millscale %{buildroot}%{_bindir}/millscale
install -Dm644 contrib/millscale.desktop \
  %{buildroot}%{_datadir}/applications/millscale.desktop
install -Dm644 contrib/org.millscale.Millscale.metainfo.xml \
  %{buildroot}%{_datadir}/metainfo/org.millscale.Millscale.metainfo.xml
install -Dm644 contrib/org.millscale.Millscale.service \
  %{buildroot}%{_datadir}/dbus-1/services/org.millscale.Millscale.service
install -Dm644 contrib/millscale.1 %{buildroot}%{_mandir}/man1/millscale.1
for size in 16 24 32 48 64 96 128 256 512; do
  install -Dm644 assets/icons/png/06-app-orange/millscale-$size.png \
    %{buildroot}%{_datadir}/icons/hicolor/${size}x${size}/apps/millscale.png
done

%files
%{_bindir}/millscale
%{_datadir}/applications/millscale.desktop
%{_datadir}/metainfo/org.millscale.Millscale.metainfo.xml
%{_datadir}/dbus-1/services/org.millscale.Millscale.service
%{_mandir}/man1/millscale.1*
%{_datadir}/icons/hicolor/*/apps/millscale.png
%license LICENSE
%doc THIRD_PARTY.md vendor/wmv-decoder/LICENSE

%changelog
* Thu Dec 17 2026 Steven Hildreth <sphildreth@gmail.com> - 2026.12.17-1
- CalVer 2026.12.17: on-demand D-Bus activation and headless --service mode,
  per-user FileManager1 helper, typed virtual locations and browseable Trash
  tab, Wayland activation tokens, X11 drag-out Move and Fedora 45 qualification
  tooling.
* Wed Dec 16 2026 Steven Hildreth <sphildreth@gmail.com> - 2026.12.16-1
- CalVer 2026.12.16: custom Open With items, their application picker and
  manager, and automatic closure of clean successful copy and move reports
  with an opt-in setting to retain them.
* Fri Dec 11 2026 Steven Hildreth <sphildreth@gmail.com> - 2026.12.11-1
- CalVer 2026.12.11: column/tree/group-by views, AT-SPI accessibility,
  localization and RTL/complex-script text, broader media/PDF/Office previews,
  removable devices and network integration, and the Shift-key rename fix.
* Wed Dec 09 2026 Steven Hildreth <sphildreth@gmail.com> - 2026.12.9-1
- CalVer 2026.12.9: operation queue, Properties 2.0, search actions, archive
  metadata, desktop file-manager integration, AppStream and man page.
