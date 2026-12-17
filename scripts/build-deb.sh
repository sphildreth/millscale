#!/usr/bin/env bash
# Build a locally validated Debian package. No repository upload.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=${DEB_ARCH:-amd64}
binary=${BINARY:-"$root/target/release/millscale"}
epoch=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 0)}
dist="$root/dist/deb"
stage="$root/target/deb-stage"
control="$root/contrib/debian/control"

[ -x "$binary" ] || { echo "build-deb: $binary is missing; cargo build --release first" >&2; exit 2; }

rm -rf "$stage" "$dist"
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" \
  "$stage/usr/share/applications" "$stage/usr/share/metainfo" \
  "$stage/usr/share/dbus-1/services" \
  "$stage/usr/share/man/man1" \
  "$stage/usr/share/icons/hicolor" \
  "$stage/usr/share/doc/millscale" "$dist"
install -m755 "$binary" "$stage/usr/bin/millscale"
install -m644 contrib/millscale.desktop "$stage/usr/share/applications/millscale.desktop"
install -m644 contrib/org.millscale.Millscale.metainfo.xml \
  "$stage/usr/share/metainfo/org.millscale.Millscale.metainfo.xml"
install -m644 contrib/org.millscale.Millscale.service \
  "$stage/usr/share/dbus-1/services/org.millscale.Millscale.service"
install -m644 contrib/millscale.1 "$stage/usr/share/man/man1/millscale.1"
gzip -9n "$stage/usr/share/man/man1/millscale.1"
for size in 16 24 32 48 64 96 128 256 512; do
  install -Dm644 "assets/icons/png/06-app-orange/millscale-$size.png" \
    "$stage/usr/share/icons/hicolor/${size}x${size}/apps/millscale.png"
done
install -m644 LICENSE "$stage/usr/share/doc/millscale/copyright"
install -m644 THIRD_PARTY.md "$stage/usr/share/doc/millscale/THIRD_PARTY.md"
install -m644 vendor/wmv-decoder/LICENSE "$stage/usr/share/doc/millscale/wmv-decoder-LICENSE"

# Control file: version/architecture substituted; dependencies are the Debian
# names for the libs reported by ldd on the release binary.
sed -e "s/@VERSION@/$version/" -e "s/@ARCH@/$arch/" "$control" > "$stage/DEBIAN/control"

find "$stage" -exec touch -h -d "@$epoch" {} +
arroot="$root/target/deb-ar"
rm -rf "$arroot" && mkdir -p "$arroot"
(cd "$stage" && find . -mindepth 1 ! -path './DEBIAN*' -print0 \
  | sort -z | tar --null --no-recursion -T - -czf "$arroot/data.tar.gz" \
      --mtime="@$epoch" --owner=0 --group=0 --numeric-owner)
(cd "$stage/DEBIAN" && tar -czf "$arroot/control.tar.gz" --mtime="@$epoch" --owner=0 --group=0 --numeric-owner control)
printf '2.0\n' > "$arroot/debian-binary"
find "$arroot" -exec touch -h -d "@$epoch" {} +
out="$dist/millscale_${version}_${arch}.deb"
( cd "$arroot" && ar rcsD "$out" debian-binary control.tar.gz data.tar.gz )
(cd "$dist" && sha256sum "$(basename "$out")" > SHA256SUMS)
echo "build-deb: $out"
if command -v dpkg-deb >/dev/null; then
  dpkg-deb --info "$out"
  dpkg-deb --contents "$out" | sed -n '1,20p'
fi
