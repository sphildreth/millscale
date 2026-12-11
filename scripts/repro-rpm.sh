#!/usr/bin/env bash
# Reproducible local RPM build (MS-301).
#
# Builds the current commit twice from the same git-archive tarball, in the same
# absolute build directory, with SOURCE_DATE_EPOCH fixed to the commit time (or
# $SOURCE_DATE_EPOCH). Both runs must produce byte-identical RPMs. Artifacts and
# a machine-readable comparison land in dist/repro/.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(pwd)
work=${WORKDIR:-"$root/target/repro-rpm"}
dist="$root/dist/repro"
commit=$(git rev-parse HEAD)
epoch=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct "$commit")}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tarball="millscale-$version.tar.gz"
# The archived tree has no .git, so build.rs would otherwise ask the enclosing
# checkout for HEAD. That makes the two runs disagree when HEAD moves between
# them (and lets a dirty checkout leak into a release build).
export MILLSCALE_BUILD_REVISION=${commit:0:12}

rm -rf "$work" "$dist"
mkdir -p "$work/SOURCES" "$work/top"/{BUILD,BUILDROOT,RPMS,SRPMS,SPECS} "$work/tmp" "$dist"
if [ -n "${MILLSCALE_SOURCE_TARBALL:-}" ]; then
  cp "$MILLSCALE_SOURCE_TARBALL" "$work/SOURCES/$tarball"
else
  SOURCE_DATE_EPOCH=$epoch bash scripts/make-vendored-source.sh \
    "$work/SOURCES/$tarball"
fi

export SOURCE_DATE_EPOCH=$epoch
# The spec names Fedora build requirements (`cargo`, `rust`, `wayland-devel`).
# A non-Fedora build host that already provides those tools can set
# RPMBUILD_FLAGS=--nodeps to skip the RPM dependency solver.
extra=()
if [ -n "${RPMBUILD_FLAGS:-}" ]; then
  read -r -a extra <<<"$RPMBUILD_FLAGS"
fi
runs=${RPM_REPRO_RUNS:-2}
for n in $(seq 1 "$runs"); do
  rm -rf "${work:?}/top"
  mkdir -p "$work/top"/{BUILD,BUILDROOT,RPMS,SRPMS,SPECS}
  if ! rpmbuild -bb "${extra[@]}" \
    --define "_topdir $work/top" \
    --define "_sourcedir $work/SOURCES" \
    --define "_tmppath $work/tmp" \
    --define "_buildhost reproducible" \
    --define "_buildtime $epoch" \
    --define "millscale_version $version" \
    --define "use_source_date_epoch_as_buildtime 1" \
    contrib/millscale.spec >"$work/build$n.log" 2>&1; then
    echo "repro-rpm: rpmbuild failed; build log follows" >&2
    cat "$work/build$n.log" >&2
    exit 1
  fi
  cp -a "$work/top/RPMS" "$work/run$n"
done

find "$work/run1" -name '*.rpm' -printf '%P\n' | sort > "$work/list.txt"
: > "$dist/SHA256SUMS"
status=0
while read -r rel; do
  a="$work/run1/$rel"; b="$work/run2/$rel"
  ha=$(sha256sum "$a" | cut -d' ' -f1)
  if [ "$runs" -eq 1 ]; then
    echo "SINGLE $rel $ha" | tee -a "$dist/repro.txt"
    cp -a "$a" "$dist/"
    echo "$ha  $rel" >> "$dist/SHA256SUMS"
    continue
  fi
  hb=$(sha256sum "$b" | cut -d' ' -f1)
  if [ "$ha" = "$hb" ]; then
    echo "MATCH $rel $ha" | tee -a "$dist/repro.txt"
  else
    echo "DIFF  $rel $ha $hb" | tee -a "$dist/repro.txt"
    status=1
  fi
  cp -a "$a" "$dist/"
  echo "$ha  $rel" >> "$dist/SHA256SUMS"
done < "$work/list.txt"
echo "SOURCE_DATE_EPOCH=$epoch" > "$dist/epoch.txt"
echo "git=$commit" >> "$dist/epoch.txt"
echo "artifacts in $dist"
exit $status
