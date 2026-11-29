# Source RPM template. Build in a clean mock/chroot; no network at runtime.
Name:           millscale
Version:        0.0.1
Release:        1%{?dist}
Summary:        Native Rust multi-pane file manager
License:        MIT
URL:            https://github.com/sphildreth/millscale
Source0:        %{name}-%{version}.tar.gz
BuildRequires:  cargo rust
Requires:       hicolor-icon-theme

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
# Install the approved application mark from the checked-in icon set.
install -Dm644 assets/icons/png/06-app-orange/millscale-512.png \
  %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/millscale.png

%files
%{_bindir}/millscale
%{_datadir}/applications/millscale.desktop
%{_datadir}/icons/hicolor/512x512/apps/millscale.png

%changelog
* Sun Nov 29 2026 Millscale maintainer <maintainer@example.invalid> - 0.0.1-1
- Initial file-manager alpha package template; version aligned with Cargo.
  Build evidence: local `rpmbuild -tb` on the reference host; clean-chroot
  (mock) reproduction remains open for MS-301.
