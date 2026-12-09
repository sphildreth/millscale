#!/usr/bin/env bash
# Rootless clean-room RPM build and install/uninstall verification (MS-301).
#
# The build happens in a disposable Fedora root created with dnf --installroot,
# entered through a user namespace (no host root, no sudo). Inside the root only
# the source tarball and the spec are visible under /build; the host source tree
# is not mounted. Package installation, desktop validation, `millscale --help`
# and removal all run inside that same root.
#
# Requirements: unshare from util-linux with --map-users support, a subuid and
# subgid range for the current user, dnf, and network access for the initial
# root bootstrap and cargo crate download.
#
# Set KEEP=1 to keep target/cleanroom for inspection. Artifacts and logs are
# copied to dist/cleanroom/.
set -euo pipefail
cd "$(dirname "$0")/.."

releasever=${RELEASEVER:-45}
work=${WORKDIR:-"$PWD/target/cleanroom"}
dist="$PWD/dist/cleanroom"
root="$work/root"

user=$(id -un)
# Format is user:start:count.
subuid_start=$(awk -F: -v u="$user" '$1 == u { print $2 }' /etc/subuid | head -1)
subuid_count=$(awk -F: -v u="$user" '$1 == u { print $3 }' /etc/subuid | head -1)
subgid_start=$(awk -F: -v u="$user" '$1 == u { print $2 }' /etc/subgid | head -1)
subgid_count=$(awk -F: -v u="$user" '$1 == u { print $3 }' /etc/subgid | head -1)
if [ -z "${subuid_start:-}" ] || [ -z "${subgid_start:-}" ]; then
  echo "cleanroom-rpm: no subuid/subgid mapping for $user; cannot create a rootless root" >&2
  exit 2
fi
command -v unshare >/dev/null || { echo "cleanroom-rpm: unshare is required" >&2; exit 2; }
command -v dnf >/dev/null || { echo "cleanroom-rpm: dnf is required" >&2; exit 2; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tarball="millscale-$version.tar.gz"
commit=$(git rev-parse HEAD)
epoch=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct "$commit")}

mkdir -p "$work" "$dist" "$work/sources"
mkdir -p "$root"

ns=(
  unshare -U
  --map-users="0:$(id -u):1"
  --map-users="1:${subuid_start}:${subuid_count}"
  --map-groups="0:$(id -g):1"
  --map-groups="1:${subgid_start}:${subgid_count}"
  -m
)

# A previous failed run leaves files owned by the subuid range, which the host
# user cannot remove. Remove them through the same mapping.
"${ns[@]}" rm -rf "$work" 2>/dev/null || true
mkdir -p "$work" "$dist" "$work/sources" "$root"
git archive --format=tar.gz --prefix="millscale-$version/" -o "$work/sources/$tarball" "$commit"

echo "cleanroom: bootstrapping Fedora $releasever under $root"
"${ns[@]}" bash -c "
  set -eu
  mount -t proc proc '$root/proc' 2>/dev/null || true
  export HOME=/root
  dnf --installroot='$root' --releasever='$releasever' --use-host-config \
    --setopt=cachedir='$root/var/cache/dnf' \
    --setopt=persistdir='$root/var/lib/dnf' \
    --setopt=install_weak_deps=False --setopt=tsflags=nodocs -y install \
    rpm-build cargo rust gcc gcc-c++ make tar gzip findutils coreutils diffutils \
    desktop-file-utils appstream hicolor-icon-theme util-linux wayland-devel libxkbcommon-devel
" >"$work/bootstrap.log" 2>&1

echo "cleanroom: preparing /build and running rpmbuild"
"${ns[@]}" bash -c "
  set -eu
  mkdir -p '$root/build/SOURCES' '$root/build/BUILD' '$root/build/BUILDROOT' \
           '$root/build/RPMS' '$root/build/SRPMS' '$root/build/SPECS'
  cp '$work/sources/$tarball' '$root/build/SOURCES/'
  cp '$PWD/contrib/millscale.spec' '$root/build/SPECS/millscale.spec'
  cp /etc/resolv.conf '$root/etc/resolv.conf'
  mount -t proc proc '$root/proc' 2>/dev/null || true
  mount --rbind /dev '$root/dev' 2>/dev/null || true
  mount --rbind /sys '$root/sys' 2>/dev/null || true
  chroot '$root' /bin/bash -c '
    set -eu
    export HOME=/root PATH=/usr/local/bin:/usr/bin:/bin
    export SOURCE_DATE_EPOCH='"$epoch"'
    cd /build
    rpmbuild -bb --define \"_topdir /build\" --define \"_sourcedir /build/SOURCES\" \
      --define \"_buildhost cleanroom\" \
      --define \"millscale_version $version\" \
      --define \"use_source_date_epoch_as_buildtime 1\" \
      /build/SPECS/millscale.spec
  '
" >"$work/build.log" 2>&1

echo "cleanroom: install/uninstall verification"
"${ns[@]}" bash -c "
  set -eu
  mkdir -p '$work/out' '$root/out'
  chroot '$root' /bin/bash -c '
    set -eu
    rpm=\$(find /build/RPMS -name \"millscale-${version}-1.fc${releasever}.x86_64.rpm\" | head -1)
    test -n \"\$rpm\"
    rpm -qp --qf \"version=%{VERSION}-%{RELEASE} arch=%{ARCH}\\n\" \"\$rpm\"
    rpm -qpl \"\$rpm\"
    rpm -i --nosignature \"\$rpm\"
    ls -l /usr/bin/millscale /usr/share/applications/millscale.desktop \
          /usr/share/metainfo/org.millscale.Millscale.metainfo.xml \
          /usr/share/man/man1/millscale.1.gz \
          /usr/share/icons/hicolor/512x512/apps/millscale.png
    desktop-file-validate /usr/share/applications/millscale.desktop
    appstreamcli validate --no-net /usr/share/metainfo/org.millscale.Millscale.metainfo.xml
    /usr/bin/millscale --help >/tmp/help.txt 2>/tmp/help.err
    echo \"help-lines=\$(wc -l </tmp/help.txt) help-stderr-bytes=\$(wc -c </tmp/help.err)\"
    rpm -e millscale
    for f in /usr/bin/millscale /usr/share/applications/millscale.desktop \
             /usr/share/metainfo/org.millscale.Millscale.metainfo.xml \
             /usr/share/man/man1/millscale.1.gz \
             /usr/share/icons/hicolor/512x512/apps/millscale.png; do
      test ! -e \"\$f\" || { echo \"STILL PRESENT \$f\"; exit 1; }
    done
    rpm -q millscale || echo package-not-installed
    find /build/RPMS -name '*.rpm' -exec cp {} /out/ \;
  '
  cp '$root/out/'*.rpm '$dist/'
" >"$work/install.log" 2>&1

( cd "$dist" && sha256sum ./*.rpm > SHA256SUMS )
{
  echo "clean-room: rootless user namespace over a disposable Fedora $releasever root"
  echo "source-commit: $commit"
  echo "SOURCE_DATE_EPOCH: $epoch"
} > "$dist/summary.txt"
cp "$work/build.log" "$dist/build.log"
cp "$work/install.log" "$dist/install.log"

echo "cleanroom: artifacts in $dist"
cat "$dist/SHA256SUMS"
if [ "${KEEP:-0}" != "1" ]; then
  "${ns[@]}" rm -rf "$root" 2>/dev/null || echo "cleanroom: root left at $root (cleanup denied)" >&2
fi
