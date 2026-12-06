#!/usr/bin/env bash
# CI and plain-output quality gate.
#
# The gate inventory and progress UI live in scripts/do-precheck.py so this
# wrapper and the local pre-commit gate cannot drift apart. Use
# `python3 scripts/do-precheck.py` directly for interactive rich progress.
set -euo pipefail
cd "$(dirname "$0")/.."

command -v python3 >/dev/null || { echo 'Install Python 3 first.' >&2; exit 127; }
exec python3 scripts/do-precheck.py --ci "$@"
