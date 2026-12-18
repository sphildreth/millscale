#!/usr/bin/env bash
# Non-destructive verification of the installed Millscale payload and the
# isolated desktop contracts. Run from a source checkout on a Fedora 45
# Cinnamon workstation (or in a matching container). The live interactions that
# need a human are in design/development/FEDORA-45-CINNAMON-CHECKLIST.md.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$(pwd)

fail() {
  echo "verify-fedora-cinnamon: FAIL: $*" >&2
  exit 1
}
need() {
  command -v "$1" >/dev/null 2>&1 || fail "missing required command '$1' ($2)"
}
check_file() {
  [ -f "$1" ] || fail "missing installed file: $1"
}
step() {
  echo
  echo "== $* =="
}
step_ok() {
  echo "PASS: $*"
}

need cargo "install cargo/rust to run the private-bus tests"
need dbus-run-session "install dbus-daemon/dbus-tools"
need desktop-file-validate "install desktop-file-utils"
need appstreamcli "install appstream"
need find "install findutils"
need timeout "install coreutils"
[ -f Cargo.toml ] || fail "run from the Millscale source checkout (Cargo.toml not found)"
[ -x scripts/test-desktop-integration.sh ] || fail "scripts/test-desktop-integration.sh is missing or not executable"

step "Host"
if [ -r /etc/os-release ]; then
  # shellcheck disable=SC1091
  . /etc/os-release
  echo "Host: ${PRETTY_NAME:-unknown}"
fi

prefix=${MILLSCALE_VERIFY_ROOT:-}
prefix=${prefix%/}
if [ -n "$prefix" ]; then
  [ -d "$prefix" ] || fail "MILLSCALE_VERIFY_ROOT is not a directory: $prefix"
  echo "Verifying payload root: $prefix"
else
  need rpm "install rpm"
  package=$(rpm -q millscale 2>/dev/null) || fail "millscale RPM is not installed; install the RPM or set MILLSCALE_VERIFY_ROOT to an extracted payload"
  echo "Installed package: $package"
fi

bin=${MILLSCALE_BIN:-}
if [ -z "$bin" ]; then
  if [ -n "$prefix" ]; then
    bin="$prefix/usr/bin/millscale"
  else
    bin="/usr/bin/millscale"
  fi
fi
[ -x "$bin" ] || fail "binary is not executable: $bin"
echo "Binary: $bin"

step "Installed payload"
check_file "$prefix/usr/bin/millscale"
check_file "$prefix/usr/share/applications/millscale.desktop"
check_file "$prefix/usr/share/metainfo/org.millscale.Millscale.metainfo.xml"
check_file "$prefix/usr/share/dbus-1/services/org.millscale.Millscale.service"
man=$(find "$prefix/usr/share/man/man1" -maxdepth 1 -type f -name 'millscale.1*' -print -quit 2>/dev/null || true)
[ -n "$man" ] || fail "missing installed man page under $prefix/usr/share/man/man1"
for size in 16 24 32 48 64 96 128 256 512; do
  check_file "$prefix/usr/share/icons/hicolor/${size}x${size}/apps/millscale.png"
done

service="$prefix/usr/share/dbus-1/services/org.millscale.Millscale.service"
grep -q '^Name=org.millscale.Millscale$' "$service" || fail "service file has no org.millscale.Millscale name"
grep -q -- '--service' "$service" || fail "service file does not launch --service"

desktop="$prefix/usr/share/applications/millscale.desktop"
grep -q 'inode/directory' "$desktop" || fail "desktop entry does not register inode/directory"
grep -q 'x-scheme-handler/trash' "$desktop" || fail "desktop entry does not register trash://"
if grep -q 'x-scheme-handler/http' "$desktop"; then
  fail "desktop entry registers an unsafe http handler"
fi
if [ -z "$prefix" ]; then
  echo "RPM query: $package"
fi
step_ok "payload, service file, desktop scheme registration, man page and nine icon sizes"

step "Desktop entry and AppStream metadata"
desktop-file-validate "$desktop"
appstreamcli validate --no-net "$prefix/usr/share/metainfo/org.millscale.Millscale.metainfo.xml"
step_ok "desktop-file-validate and appstreamcli validate --no-net"

step "Isolated D-Bus desktop contracts"
MILLSCALE_BIN="$bin" bash "$repo/scripts/test-desktop-integration.sh"
step_ok "cold activation, single-instance forwarding, FileManager1 methods and DoNotQueue conflict"

step "Virtual URI smoke checks"
if [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
  echo "SKIP: no graphical session (DISPLAY/WAYLAND_DISPLAY); run from the Cinnamon desktop to exercise virtual URI launches" >&2
else
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/millscale-verify.XXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  mkdir -p "$tmp/home" "$tmp/config" "$tmp/cache" "$tmp/data" "$tmp/runtime" "$tmp/fixture"
  chmod 700 "$tmp/runtime"
  printf 'fixture\n' >"$tmp/fixture/file.txt"
  cat >"$tmp/data/recently-used.xbel" <<XBEL
<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"><bookmark href="file://$tmp/fixture/file.txt"/></xbel>
XBEL
  mkdir -p "$tmp/data/Trash/files" "$tmp/data/Trash/info"
  printf 'trashed\n' >"$tmp/data/Trash/files/trash-fixture.txt"
  cat >"$tmp/data/Trash/info/trash-fixture.txt.trashinfo" <<TRASHINFO
[Trash Info]
Path=$tmp/fixture/trash-fixture.txt
DeletionDate=2026-12-17T12:00:00
TRASHINFO

  for uri in 'trash://' 'recent://' 'computer://' 'network://'; do
    name=${uri%%://}
    echo "Launching $uri"
    if ! dbus-run-session -- env \
      HOME="$tmp/home" \
      XDG_CONFIG_HOME="$tmp/config" \
      XDG_CACHE_HOME="$tmp/cache" \
      XDG_DATA_HOME="$tmp/data" \
      XDG_RUNTIME_DIR="$tmp/runtime" \
      MILLSCALE_NO_CONFIG=1 \
      MILLSCALE_TRASH_HOME_ONLY=1 \
      timeout 20 "$bin" --exit-after 1 --no-session "$uri" \
      >"$tmp/$name.log" 2>&1; then
      echo "--- $name log ---" >&2
      tail -20 "$tmp/$name.log" >&2 || true
      fail "virtual URI smoke check failed: $uri"
    fi
  done
  step_ok "trash://, recent://, computer:// and network:// under isolated XDG roots"
fi

echo
echo "verify-fedora-cinnamon: PASS"
