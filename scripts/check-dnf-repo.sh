#!/usr/bin/env bash
# Verify the signed dnf repository in a clean Fedora container. Run as root.
set -euo pipefail
repo=${REPO:-/repo}
key="$repo/RPM-GPG-KEY-millscale"
[ -f "$key" ] || { echo "check-dnf-repo: missing $key" >&2; exit 2; }
rpm --import "$key"
cat > /etc/yum.repos.d/millscale.repo <<REPO
[millscale]
name=Millscale
baseurl=file://$repo/x86_64
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=file://$key
REPO
dnf --setopt=tsflags= install -y millscale
millscale --help >/dev/null
desktop-file-validate /usr/share/applications/millscale.desktop
appstreamcli validate --no-net /usr/share/metainfo/org.millscale.Millscale.metainfo.xml
test -f /usr/share/man/man1/millscale.1.gz
rpm -K "$repo"/x86_64/millscale-*.rpm >/dev/null
dnf remove -y millscale
if rpm -q millscale >/dev/null 2>&1; then echo "check-dnf-repo: still installed" >&2; exit 1; fi
echo "check-dnf-repo: PASS"
