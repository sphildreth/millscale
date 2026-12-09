# Source RPM template. Build with scripts/repro-rpm.sh (reproducible local
# build) or scripts/cleanroom-rpm.sh (rootless clean-room root); no network at
# runtime. SOURCE_DATE_EPOCH and use_source_date_epoch_as_buildtime are set by
# both scripts so build and file timestamps are clamped.
Name:           millscale
%{!?millscale_version:%global millscale_version 2026.12.9}
Version:        %{millscale_version}
Release:        1%{?dist}
Summary:        Native Rust multi-pane file manager
License:        MIT
URL:            https://github.com/sphildreth/millscale
Source0:        %{name}-%{version}.tar.gz
BuildRequires:  cargo rust
BuildRequires:  wayland-devel libxkbcommon-devel
Requires:       hicolor-icon-theme
Requires:       xdg-utils

%description
Millscale is a native Rust, X11 file manager with multi-pane browsing,
in-process thumbnails, bookmarks, file operations, Trash and archive support.

%prep
%setup -q

%build
cargo build --locked --release --bins

%install
install -Dm755 target/release/millscale %{buildroot}%{_bindir}/millscale
# The application re-execs itself as the decoder worker; no separate helper is
# required in the packaged layout.
install -Dm644 contrib/millscale.desktop %{buildroot}%{_datadir}/applications/millscale.desktop
install -Dm644 contrib/org.millscale.Millscale.metainfo.xml \
  %{buildroot}%{_datadir}/metainfo/org.millscale.Millscale.metainfo.xml
# Install the approved application mark from the checked-in icon set.
install -Dm644 assets/icons/png/06-app-orange/millscale-512.png \
  %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/millscale.png

%files
%{_bindir}/millscale
%{_datadir}/applications/millscale.desktop
%{_datadir}/metainfo/org.millscale.Millscale.metainfo.xml
%{_datadir}/icons/hicolor/512x512/apps/millscale.png
%license LICENSE
%doc THIRD_PARTY.md vendor/wmv-decoder/LICENSE

%changelog
* Sun Nov 29 2026 Millscale maintainer <maintainer@example.invalid> - 0.0.1-1
- Initial file-manager alpha package; version aligned with Cargo.
  Build evidence: two byte-identical local builds with SOURCE_DATE_EPOCH, and a
  rootless clean-room chroot build with install/uninstall verification
  (design/development/evidence/PACKAGING-2026-11-29.md).
