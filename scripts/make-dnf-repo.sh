#!/usr/bin/env bash
# Build a signed dnf repository from the RPM. Run in a Fedora container with
# createrepo_c, rpm-sign and gnupg2 installed.
#
#   GPG_KEY_ID=<key> scripts/make-dnf-repo.sh
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=${OUT:-"$root/dist/channels/dnf"}
rpm=${RPM:-$(find "$root/dist/rpm-source" "$root/dist/repro" "$root/dist/release" -name "millscale-${version}-*.x86_64.rpm" 2>/dev/null -print -quit)}
[ -n "$rpm" ] && [ -f "$rpm" ] || { echo "make-dnf-repo: no RPM for $version" >&2; exit 2; }
: "${GPG_KEY_ID:?set GPG_KEY_ID to the signing key}"
command -v createrepo_c >/dev/null || { echo "install createrepo_c" >&2; exit 2; }
command -v rpm >/dev/null || { echo "install rpm" >&2; exit 2; }

rm -rf "$out"
mkdir -p "$out/x86_64"
cp "$rpm" "$out/x86_64/"
rpm --define "_gpg_name $GPG_KEY_ID" --addsign "$out/x86_64/$(basename "$rpm")" >/dev/null
createrepo_c --database "$out/x86_64"
gpg --batch --yes --local-user "$GPG_KEY_ID" --armor \
  --detach-sign -o "$out/x86_64/repodata/repomd.xml.asc" "$out/x86_64/repodata/repomd.xml"
gpg --armor --export "$GPG_KEY_ID" > "$out/RPM-GPG-KEY-millscale"
(cd "$out" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
echo "make-dnf-repo: $out"
