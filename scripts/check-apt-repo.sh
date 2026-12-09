#!/usr/bin/env bash
# Verify the signed apt repository in a clean Debian container. Run as root.
set -euo pipefail
repo=${REPO:-/repo}
key="$repo/RPM-GPG-KEY-millscale.asc"
[ -f "$key" ] || { echo "check-apt-repo: missing $key" >&2; exit 2; }
export DEBIAN_FRONTEND=noninteractive
command -v gpg >/dev/null || apt-get install -y --no-install-recommends gnupg ca-certificates >/dev/null
gpg --dearmor < "$key" > /usr/share/keyrings/millscale-archive-keyring.gpg
echo "deb [signed-by=/usr/share/keyrings/millscale-archive-keyring.gpg] file:$repo stable main" \
  > /etc/apt/sources.list.d/millscale.list
# The container images may exclude man/doc paths; that is unrelated to the repo.
rm -f /etc/dpkg/dpkg.cfg.d/docker /etc/dpkg/dpkg.cfg.d/docker-apt-speedup
apt-get update
apt-get install -y --no-install-recommends millscale
millscale --help >/dev/null
desktop-file-validate /usr/share/applications/millscale.desktop
appstreamcli validate --no-net /usr/share/metainfo/org.millscale.Millscale.metainfo.xml
test -f /usr/share/man/man1/millscale.1.gz
apt-get remove -y millscale
if dpkg -s millscale >/dev/null 2>&1; then echo "check-apt-repo: still installed" >&2; exit 1; fi
echo "check-apt-repo: PASS"
