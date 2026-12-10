#!/usr/bin/env bash
# Create a throwaway OpenPGP key in $GNUPGHOME for channel-repository tests.
# Prints the key ID on stdout. Never use this key for a real release.
set -euo pipefail
[ -n "${GNUPGHOME:-}" ] || { echo "set GNUPGHOME to a disposable directory" >&2; exit 2; }
mkdir -p "$GNUPGHOME"
chmod 700 "$GNUPGHOME"
if ! gpg --batch --list-secret-keys --with-colons 2>/dev/null | grep -q '^sec:'; then
  if ! gpg --batch --pinentry-mode loopback --passphrase '' --quick-gen-key \
    'Millscale Channel Test <test@example.invalid>' default default never; then
    echo "test-signing-key: gpg could not create a test key" >&2
    exit 1
  fi
fi
key=$(gpg --list-secret-keys --with-colons 2>/dev/null | awk -F: '/^sec/{print $5; exit}')
[ -n "$key" ] || { echo "test-signing-key: no secret key was created" >&2; exit 1; }
printf '%s\n' "$key"
