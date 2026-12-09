#!/usr/bin/env python3
"""Set or check the project's calendar version.

Millscale uses CalVer `YYYY.M.D`, with `.N` appended for a second release on the
same calendar day (America/Chicago). The root Cargo package is the product
version; workspace members inherit it. The RPM spec carries the same value as a
fallback for direct `rpmbuild` runs.

Usage:
    python3 scripts/set-version.py 2026.12.9
    python3 scripts/set-version.py --next
    python3 scripts/set-version.py --check
"""

from __future__ import annotations

import argparse
import datetime as dt
import pathlib
import re
import subprocess
import sys
import zoneinfo

ROOT = pathlib.Path(__file__).resolve().parent.parent
CARGO = ROOT / "Cargo.toml"
SPEC = ROOT / "contrib" / "millscale.spec"
ABOUT = ROOT / "crates" / "millscale-gui" / "src" / "about" / "deps_generated.rs"
CALVER = re.compile(r"^(?P<year>\d{4})\.(?P<month>\d{1,2})\.(?P<day>\d{1,2})(?P<suffix>\.\d+)?$")


def parse_version(text: str) -> re.Match[str]:
    match = CALVER.match(text.strip())
    if not match:
        raise SystemExit(f"version {text!r} is not CalVer YYYY.M.D[.N]")
    year, month, day = int(match["year"]), int(match["month"]), int(match["day"])
    try:
        dt.date(year, month, day)
    except ValueError as exc:
        raise SystemExit(f"version {text!r} has an invalid date: {exc}") from exc
    return match


def root_version() -> str:
    text = CARGO.read_text()
    match = re.search(r'^version = "([^"]+)"', text, re.MULTILINE)
    if not match:
        raise SystemExit("Cargo.toml has no [package] version")
    return match.group(1)


def workspace_version() -> str:
    text = CARGO.read_text()
    section = text.split("[workspace.package]", 1)
    if len(section) != 2:
        raise SystemExit("Cargo.toml has no [workspace.package] section")
    match = re.search(r'^version = "([^"]+)"', section[1], re.MULTILINE)
    if not match:
        raise SystemExit("Cargo.toml has no [workspace.package] version")
    return match.group(1)


def spec_version() -> str:
    text = SPEC.read_text()
    match = re.search(r"%global millscale_version ([^}\s]+)", text)
    if not match:
        raise SystemExit("contrib/millscale.spec has no millscale_version fallback")
    return match.group(1)


def about_version() -> str | None:
    if not ABOUT.exists():
        return None
    match = re.search(r'pub const ROOT_VERSION: &str = "([^"]+)"', ABOUT.read_text())
    return match.group(1) if match else None


def check() -> int:
    versions = {
        "Cargo.toml [package]": root_version(),
        "Cargo.toml [workspace.package]": workspace_version(),
        "contrib/millscale.spec": spec_version(),
    }
    about = about_version()
    if about is not None:
        versions["about/deps_generated.rs"] = about
    if len(set(versions.values())) != 1:
        for name, value in versions.items():
            print(f"{name}: {value}", file=sys.stderr)
        print("version mismatch; run scripts/set-version.py <version>", file=sys.stderr)
        return 1
    value = root_version()
    parse_version(value)
    for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        text = manifest.read_text()
        if re.search(r'^version\s*=\s*"', text, re.MULTILINE):
            print(
                f"{manifest.relative_to(ROOT)} has an explicit version; use version.workspace = true",
                file=sys.stderr,
            )
            return 1
    print(f"version {value} is consistent")
    return 0


def next_version() -> str:
    today = dt.datetime.now(zoneinfo.ZoneInfo("America/Chicago"))
    base = f"{today.year}.{today.month}.{today.day}"
    current = root_version()
    match = CALVER.match(current)
    if current == base:
        return f"{base}.1"
    if match and current.startswith(base + "."):
        suffix = int(current[len(base) + 1 :])
        return f"{base}.{suffix + 1}"
    return base


def replace_once(path: pathlib.Path, pattern: str, replacement: str) -> None:
    text = path.read_text()
    updated, count = re.subn(pattern, replacement, text, count=1, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"could not update {path}")
    path.write_text(updated)


def set_version(version: str, generate: bool) -> None:
    parse_version(version)
    replace_once(CARGO, r'^version = "[^"]+"', f'version = "{version}"')
    replace_once(
        CARGO,
        r'(^\[workspace\.package\]\n(?:.*\n)*?version = ")[^"]+(")',
        rf"\g<1>{version}\g<2>",
    )
    replace_once(
        SPEC,
        r"%global millscale_version [^}\s]+",
        f"%global millscale_version {version}",
    )
    if generate:
        subprocess.run(
            ["cargo", "metadata", "--offline", "--format-version", "1"],
            cwd=ROOT,
            check=True,
            stdout=subprocess.DEVNULL,
        )
        subprocess.run(
            ["bash", "scripts/generate-about-deps.sh"],
            cwd=ROOT,
            check=True,
        )
    print(f"version set to {version}")
    if not generate:
        print("run cargo metadata, scripts/generate-about-deps.sh and update CHANGELOG.md before committing")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", nargs="?", help="CalVer YYYY.M.D[.N]")
    parser.add_argument("--next", action="store_true", help="print the next CalVer")
    parser.add_argument("--check", action="store_true", help="check consistency")
    parser.add_argument("--no-about", action="store_true", help="skip About regeneration")
    args = parser.parse_args()

    if args.check:
        return check()
    if args.next:
        print(next_version())
        return 0
    if not args.version:
        parser.error("provide a version, --next or --check")
    set_version(args.version, generate=not args.no_about)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
