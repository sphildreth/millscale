#!/usr/bin/env bash
# Build, lint, install, validate and remove the Debian package. Intended for a
# clean Debian container with build-essential, debhelper, cargo/rustc, lintian,
# desktop-file-utils and appstream installed. No repository upload.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tarball=${MILLSCALE_SOURCE_TARBALL:-"$root/dist/source/millscale-$version.tar.gz"}
work="$root/target/package-deb"
out="$root/dist/deb-source"

[ -f "$tarball" ] || bash scripts/make-vendored-source.sh "$tarball"
rm -rf "$work" "$out"
mkdir -p "$work" "$out"
tar -xzf "$tarball" -C "$work"
src="$work/millscale-$version"
cd "$src"

# Official Debian container images exclude /usr/share/man and
# /usr/share/doc via dpkg path filters; remove that so the install test really
# sees the packaged man page and copyright.
rm -f /etc/dpkg/dpkg.cfg.d/docker /etc/dpkg/dpkg.cfg.d/docker-apt-speedup

dpkg-buildpackage -us -uc -b -d
deb=$(ls -1 "$work"/millscale_*.deb | grep -v dbgsym | head -1)
[ -n "$deb" ]
# The debug-symbol package is a build by-product; lint it too but install the
# main package first so its dependency is satisfied.
for package in "$work"/millscale_*.deb; do
  lintian --fail-on error "$package"
done
cp "$deb" "$out/"
apt-get install -y --no-install-recommends "$deb"
millscale --help >/dev/null
desktop-file-validate /usr/share/applications/millscale.desktop
appstreamcli validate --no-net /usr/share/metainfo/org.millscale.Millscale.metainfo.xml
test -f /usr/share/man/man1/millscale.1.gz
dpkg -r millscale
if dpkg -s millscale >/dev/null 2>&1; then
  echo "check-packaging-deb: package still installed" >&2
  exit 1
fi
echo "check-packaging-deb: PASS ($deb)"
