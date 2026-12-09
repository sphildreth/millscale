#!/usr/bin/env bash
# Validate a built .deb in a disposable dpkg root. Requires dpkg/dpkg-deb.
set -euo pipefail
cd "$(dirname "$0")/.."
deb=${1:-"$(ls -1 dist/deb/millscale_*_amd64.deb | head -1)"}
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir -p "$root/var/lib/dpkg"/{info,updates,triggers}
: > "$root/var/lib/dpkg/status"
export PATH
dpkg-deb --info "$deb" >/dev/null
dpkg --root="$root" --admindir="$root/var/lib/dpkg" --force-not-root \
  --force-depends -i "$deb"
test -x "$root/usr/bin/millscale"
test -f "$root/usr/share/applications/millscale.desktop"
test -f "$root/usr/share/metainfo/org.millscale.Millscale.metainfo.xml"
test -f "$root/usr/share/man/man1/millscale.1.gz"
test -f "$root/usr/share/icons/hicolor/512x512/apps/millscale.png"
"$root/usr/bin/millscale" --help >/dev/null
dpkg --root="$root" --admindir="$root/var/lib/dpkg" --force-not-root -r millscale
for f in usr/bin/millscale usr/share/applications/millscale.desktop \
         usr/share/metainfo/org.millscale.Millscale.metainfo.xml \
         usr/share/man/man1/millscale.1.gz \
         usr/share/icons/hicolor/512x512/apps/millscale.png; do
  test ! -e "$root/$f" || { echo "still present: $f" >&2; exit 1; }
done
echo "deb: install/run/remove verified: $deb"
