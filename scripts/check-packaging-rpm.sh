#!/usr/bin/env bash
# Build, install, validate and remove the RPM. Intended for a clean Fedora
# container with rpm-build, cargo/rust, wayland-devel, libxkbcommon-devel,
# desktop-file-utils and appstream installed. No repository upload.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tarball=${MILLSCALE_SOURCE_TARBALL:-"$root/dist/source/millscale-$version.tar.gz"}
work="$root/target/package-rpm"
out="$root/dist/rpm-source"

[ -f "$tarball" ] || bash scripts/make-vendored-source.sh "$tarball"
rm -rf "$work" "$out"
mkdir -p "$work"/{SOURCES,BUILD,BUILDROOT,RPMS,SRPMS,SPECS,tmp} "$out"
cp "$tarball" "$work/SOURCES/millscale-$version.tar.gz"
rpmbuild -bb --nodeps \
  --define "debug_package %{nil}" \
  --define "_topdir $work" \
  --define "_sourcedir $work/SOURCES" \
  --define "_tmppath $work/tmp" \
  --define "millscale_version $version" \
  contrib/millscale.spec
rpm=$(ls -1 "$work"/RPMS/*/millscale-*.rpm | head -1)
[ -n "$rpm" ]
dnf --setopt=tsflags= install -y "$rpm" desktop-file-utils appstream >/dev/null
millscale --help >/dev/null
desktop-file-validate /usr/share/applications/millscale.desktop
appstreamcli validate --no-net /usr/share/metainfo/org.millscale.Millscale.metainfo.xml
test -f /usr/share/man/man1/millscale.1.gz
rpm -e millscale
if rpm -q millscale >/dev/null 2>&1; then
  echo "check-packaging-rpm: package still installed" >&2
  exit 1
fi
cp "$rpm" "$out/"
echo "check-packaging-rpm: PASS ($rpm)"
