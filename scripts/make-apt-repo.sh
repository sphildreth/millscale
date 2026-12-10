#!/usr/bin/env bash
# Build a signed apt repository from the Debian package. Run in a Debian
# container with dpkg-dev, apt-utils and gnupg installed.
#
#   GPG_KEY_ID=<key> scripts/make-apt-repo.sh
#
# Sources/packages are local; nothing is uploaded.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=${OUT:-"$root/dist/channels/apt"}
deb=${DEB:-$(find "$root/dist/deb-source" "$root/dist/deb" -name "millscale_${version}-*.deb" ! -name '*dbgsym*' 2>/dev/null -print -quit)}
[ -n "$deb" ] && [ -f "$deb" ] || { echo "make-apt-repo: no DEB for $version" >&2; exit 2; }
: "${GPG_KEY_ID:?set GPG_KEY_ID to the signing key}"
command -v apt-ftparchive >/dev/null || { echo "install apt-utils" >&2; exit 2; }
command -v gpg >/dev/null || { echo "install gnupg" >&2; exit 2; }

rm -rf "$out"
mkdir -p "$out/pool/main/m/millscale" "$out/dists/stable/main/binary-amd64"
cp "$deb" "$out/pool/main/m/millscale/"
(
  cd "$out"
  apt-ftparchive packages pool > dists/stable/main/binary-amd64/Packages
  gzip -9nc dists/stable/main/binary-amd64/Packages \
    > dists/stable/main/binary-amd64/Packages.gz
  apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Millscale \
    -o APT::FTPArchive::Release::Label=Millscale \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    -o APT::FTPArchive::Release::Components=main \
    release dists/stable > dists/stable/Release
)
gpg --batch --yes --local-user "$GPG_KEY_ID" --armor \
  --detach-sign -o "$out/dists/stable/Release.gpg" "$out/dists/stable/Release"
gpg --batch --yes --local-user "$GPG_KEY_ID" --clearsign \
  -o "$out/dists/stable/InRelease" "$out/dists/stable/Release"
gpg --armor --export "$GPG_KEY_ID" > "$out/RPM-GPG-KEY-millscale.asc"
(cd "$out" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
echo "make-apt-repo: $out"
