#!/usr/bin/env python3
"""Millscale pre-commit quality gate.

Run this before committing or pushing. It executes every gate the project
requires, in the same order and with the same commands as CI, and stops at the
first failure:

    python3 scripts/do-precheck.py              # interactive pre-commit gate
    python3 scripts/do-precheck.py --ci         # plain CI mode (no rich UI)
    python3 scripts/do-precheck.py --no-rich    # plain output on a terminal
    python3 scripts/do-precheck.py --list       # show the gate inventory
    python3 scripts/do-precheck.py --only adr   # debug one gate (partial gate)

`scripts/check.sh` delegates to this runner, so the local pre-commit gate and
the CI gate cannot drift apart.

Gates:

* toolchain — rustc, cargo, rustfmt and clippy are available;
* pending-diff whitespace — `git diff --check HEAD`;
* shell syntax — every tracked or untracked non-ignored `*.sh` file parses
  with `bash -n`;
* credential scan — tracked and untracked non-ignored text files contain no
  high-confidence credential signatures;
* ADR governance — `python3 scripts/adr-check.py`;
* dependency metadata — `scripts/generate-about-deps.sh --check`;
* format — `cargo fmt --all -- --check`;
* clippy — `cargo clippy --locked --workspace --all-targets --release -- -D warnings`;
* locked tests — `cargo test --locked --workspace --release`;
* release build — `cargo build --locked --workspace --release --bins`.

`rich` is optional (requirements-dev.txt). On an interactive terminal it shows a
live progress bar per gate; otherwise, and always with `--ci`, output stays plain
so CI logs are stable. No network access is required once dependencies are cached.

This is a local and CI structural gate, not a release qualification. It does not
sign, package, publish or run the fuzz targets.
"""
from __future__ import annotations

import argparse
import contextlib
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Iterable

ROOT = Path(__file__).resolve().parents[1]
SELF_PATH = "scripts/do-precheck.py"
SECRET_SCAN_LIMIT = 4 * 1024 * 1024

try:  # optional interactive dependency; plain and CI logs never require it
    from rich.console import Console
    from rich.progress import (
        BarColumn,
        MofNCompleteColumn,
        Progress,
        SpinnerColumn,
        TextColumn,
        TimeElapsedColumn,
    )
    from rich.table import Table

    _HAVE_RICH = True
except ImportError:
    _HAVE_RICH = False


# High-confidence credential signatures. Deliberately narrow: a scanning gate
# that cries wolf gets disabled. The patterns are checked against file content,
# so this script (the only file embedding them) is excluded by identity.
SECRET_PATTERNS = (
    (
        "private key block",
        re.compile(r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----"),
    ),
    ("AWS access key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    ("GitHub token", re.compile(r"\bgh[pousr]_[A-Za-z0-9]{20,}\b")),
    ("Slack token", re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b")),
    ("Google API key", re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b")),
)


@dataclass
class GateResult:
    """Outcome of one gate."""

    ok: bool
    summary: str
    output: str = ""
    show_output: bool = False


@dataclass
class Gate:
    """One pre-commit gate: a command or an internal scan."""

    key: str
    title: str
    command: str
    run: Callable[[Callable[[int], None]], GateResult]
    total: int = 1


def run_process(command: list[str], cwd: Path = ROOT) -> tuple[int, str]:
    """Run a child process with captured, colour-free output."""
    env = os.environ.copy()
    env["CARGO_TERM_COLOR"] = "never"
    completed = subprocess.run(
        command,
        cwd=str(cwd),
        env=env,
        capture_output=True,
        text=True,
        errors="replace",
    )
    output = ((completed.stdout or "") + (completed.stderr or "")).rstrip()
    return completed.returncode, output


def printable_command(command: Iterable[str]) -> str:
    return shlex.join(str(part) for part in command)


def git_files(*patterns: str, extra: tuple[str, ...] = ()) -> list[str]:
    """Every selected git path, NUL-safe, relative to the repository root."""
    command = ["git", "-C", str(ROOT), "ls-files", "-z", *extra]
    if patterns:
        command.extend(["--", *patterns])
    completed = subprocess.run(command, capture_output=True, check=False)
    if completed.returncode != 0:
        detail = completed.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"git ls-files failed: {detail}")
    return sorted(
        name.decode("utf-8", "surrogateescape")
        for name in completed.stdout.split(b"\0")
        if name
    )


def last_line(output: str) -> str:
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    return lines[-1] if lines else "completed"


def summarize_tests(output: str) -> str:
    passed = sum(
        int(match.group(1))
        for match in re.finditer(r"test result: ok\. (\d+) passed", output)
    )
    return f"{passed} tests passed" if passed else "tests passed"


def command_gate(
    key: str,
    title: str,
    command: list[str],
    summarize: Callable[[str], str],
    show_output: bool = False,
) -> Gate:
    """Create a gate that runs one external command."""

    def run(_tick: Callable[[int], None]) -> GateResult:
        try:
            returncode, output = run_process(command)
        except FileNotFoundError:
            return GateResult(
                False,
                f"command not found: {command[0]}",
                f"$ {printable_command(command)}\ncommand not found: {command[0]}",
            )
        except OSError as error:
            return GateResult(
                False,
                f"could not run {command[0]}: {error}",
                f"$ {printable_command(command)}\n{error}",
            )
        if returncode != 0:
            return GateResult(
                False,
                f"exit status {returncode}",
                f"$ {printable_command(command)}\n{output}".rstrip(),
            )
        return GateResult(True, summarize(output), output, show_output)

    return Gate(key, title, printable_command(command), run)


def toolchain_gate() -> Gate:
    """Check the Rust toolchain components the other gates need."""
    commands = (
        ["rustc", "-Vv"],
        ["cargo", "-V"],
        ["cargo", "fmt", "--version"],
        ["cargo", "clippy", "--version"],
    )

    def run(_tick: Callable[[int], None]) -> GateResult:
        chunks: list[str] = []
        for command in commands:
            try:
                returncode, output = run_process(command)
            except FileNotFoundError:
                return GateResult(
                    False,
                    f"missing tool: {command[0]}",
                    "\n\n".join(chunks + [f"$ {printable_command(command)}\nnot found"]).strip(),
                )
            chunks.append(f"$ {printable_command(command)}\n{output}".rstrip())
            if returncode != 0:
                return GateResult(
                    False,
                    f"{printable_command(command)} failed",
                    "\n\n".join(chunks),
                )
        rustc = re.search(r"^rustc (\S+)", chunks[0], re.MULTILINE)
        cargo = re.search(r"^cargo (\S+)", chunks[1], re.MULTILINE)
        version = " / ".join(
            part
            for part in (
                f"rustc {rustc.group(1)}" if rustc else "",
                f"cargo {cargo.group(1)}" if cargo else "",
            )
            if part
        )
        return GateResult(
            True,
            version or "Rust toolchain ready",
            "\n\n".join(chunks),
            show_output=True,
        )

    return Gate("toolchain", "toolchain", "rustc -Vv; cargo -V; cargo fmt/clippy --version", run)


def whitespace_gate() -> Gate:
    """Reject whitespace errors in the pending diff."""

    def run(_tick: Callable[[int], None]) -> GateResult:
        returncode, output = run_process(["git", "diff", "--check", "HEAD"])
        if returncode == 128:  # unborn branch or no HEAD yet
            returncode, output = run_process(["git", "diff", "--check"])
        if returncode != 0:
            return GateResult(
                False,
                "whitespace errors in the pending diff",
                output or "git diff --check reported an error",
            )
        return GateResult(True, "no whitespace errors in the pending diff")

    return Gate("pending-diff", "pending-diff whitespace", "git diff --check HEAD", run)


def shell_syntax_gate(files: list[str]) -> Gate:
    """Parse every tracked or untracked non-ignored shell script; do not execute it."""

    def run(tick: Callable[[int], None]) -> GateResult:
        problems: list[str] = []
        for name in files:
            tick()
            try:
                returncode, output = run_process(["bash", "-n", name])
            except FileNotFoundError:
                return GateResult(False, "bash is not installed", "bash not found")
            if returncode != 0:
                problems.append(f"{name}:\n{output}")
        if problems:
            return GateResult(
                False,
                f"{len(problems)} of {len(files)} shell scripts failed",
                "\n\n".join(problems),
            )
        return GateResult(
            True,
            f"{len(files)} shell scripts parse",
        )

    return Gate(
        "shell-syntax",
        "shell syntax",
        "bash -n <tracked and untracked *.sh>",
        run,
        total=max(1, len(files)),
    )


def secret_scan_gate(files: list[str]) -> Gate:
    """Scan tracked and untracked non-ignored text files for credentials."""

    def run(tick: Callable[[int], None]) -> GateResult:
        problems: list[str] = []
        scanned = 0
        for name in files:
            tick()
            if name == SELF_PATH:
                continue
            path = ROOT / name
            if path.is_symlink():
                continue
            try:
                with path.open("rb") as handle:
                    data = handle.read(SECRET_SCAN_LIMIT)
            except OSError:
                continue
            if b"\0" in data[:8192]:  # binary artifact; not a text credential target
                continue
            scanned += 1
            text = data.decode("utf-8", errors="replace")
            for label, pattern in SECRET_PATTERNS:
                if pattern.search(text):
                    problems.append(f"{name}: {label}")
                    break
        if problems:
            return GateResult(
                False,
                f"{len(problems)} credential-like match(es)",
                "Credential-like content in tracked files:\n"
                + "\n".join(f"  {problem}" for problem in problems),
            )
        return GateResult(
            True,
            f"{scanned} text files scanned; no credential patterns",
        )

    return Gate(
        "secret-scan",
        "credential scan",
        "scan tracked and untracked non-ignored text files",
        run,
        total=max(1, len(files)),
    )


def adr_gate() -> Gate:
    return command_gate(
        "adr",
        "ADR governance",
        [sys.executable, "scripts/adr-check.py"],
        last_line,
    )


def dependency_gate() -> Gate:
    return command_gate(
        "dependency-metadata",
        "dependency metadata",
        ["bash", "scripts/generate-about-deps.sh", "--check"],
        last_line,
    )


def version_gate() -> Gate:
    return command_gate(
        "version",
        "version consistency",
        ["python3", "scripts/set-version.py", "--check"],
        lambda _output: "CalVer consistent",
    )


def format_gate() -> Gate:
    return command_gate(
        "format",
        "format",
        ["cargo", "fmt", "--all", "--", "--check"],
        lambda _output: "formatting clean",
    )


def clippy_gate() -> Gate:
    return command_gate(
        "clippy",
        "clippy",
        [
            "cargo",
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--release",
            "--",
            "-D",
            "warnings",
        ],
        lambda _output: "no warnings",
    )


def tests_gate() -> Gate:
    return command_gate(
        "tests",
        "locked tests",
        ["cargo", "test", "--locked", "--workspace", "--release"],
        summarize_tests,
    )


def build_gate() -> Gate:
    return command_gate(
        "release-build",
        "release build",
        ["cargo", "build", "--locked", "--workspace", "--release", "--bins"],
        lambda _output: "release binaries built",
    )


def build_gates() -> list[Gate]:
    """Build the gate inventory from the current worktree."""
    shell_files = git_files(
        "*.sh", extra=("--cached", "--others", "--exclude-standard")
    )
    all_files = git_files(
        extra=("--cached", "--others", "--exclude-standard")
    )
    return [
        toolchain_gate(),
        whitespace_gate(),
        shell_syntax_gate(shell_files),
        secret_scan_gate(all_files),
        adr_gate(),
        dependency_gate(),
        version_gate(),
        format_gate(),
        clippy_gate(),
        tests_gate(),
        build_gate(),
    ]


class GateRunner:
    """Run gates sequentially with rich progress or plain text."""

    def __init__(self, gates: list[Gate], use_rich: bool, verbose: bool):
        self.gates = gates
        self.use_rich = use_rich
        self.verbose = verbose
        self.console = Console() if use_rich else None
        self.progress: Progress | None = None
        self.results: list[tuple[Gate, GateResult, float]] = []

    @contextlib.contextmanager
    def _live(self):
        if self.use_rich:
            self.progress = Progress(
                SpinnerColumn(),
                TextColumn("[bold]{task.description}"),
                BarColumn(bar_width=20),
                MofNCompleteColumn(),
                TimeElapsedColumn(),
                console=self.console,
            )
            self.progress.start()
        try:
            yield
        finally:
            if self.progress is not None:
                self.progress.stop()
                self.progress = None

    def _print(self, text: str) -> None:
        if not text:
            return
        if self.console is not None:
            self.console.print(text, markup=False, highlight=False, soft_wrap=True)
        else:
            print(text)

    def _run_one(self, index: int, gate: Gate) -> tuple[GateResult, float]:
        total = max(1, gate.total)
        task_id: int | None = None
        if self.progress is not None:
            task_id = self.progress.add_task(gate.title, total=total)

            def tick(step: int = 1) -> None:
                self.progress.advance(task_id, step)
        else:
            print(
                f"[{index}/{len(self.gates)}] {gate.title} ... ",
                end="",
                flush=True,
            )

            def tick(step: int = 1) -> None:
                _ = step

        started = time.monotonic()
        try:
            result = gate.run(tick)
        except KeyboardInterrupt:
            raise
        except Exception as error:  # a gate bug must fail the gate, not traceback
            result = GateResult(False, f"{type(error).__name__}: {error}")
        elapsed = time.monotonic() - started

        if self.progress is not None:
            description = (
                f"[green]✓[/] {gate.title}"
                if result.ok
                else f"[red]✗ {gate.title}[/]"
            )
            self.progress.update(task_id, completed=total, description=description)
        else:
            print("PASS" if result.ok else "FAIL")

        if result.output and (result.show_output or self.verbose or not result.ok):
            self._print(result.output)
        if not result.ok:
            self._print(f"FAIL: {gate.title} — {gate.command}")
        return result, elapsed

    def run(self, full_gate: bool) -> int:
        started = time.monotonic()
        with self._live():
            for index, gate in enumerate(self.gates, start=1):
                result, duration = self._run_one(index, gate)
                self.results.append((gate, result, duration))
                if not result.ok:
                    break
        elapsed = time.monotonic() - started
        return self._summary(elapsed, full_gate)

    def _summary(self, elapsed: float, full_gate: bool) -> int:
        failed = [gate for gate, result, _ in self.results if not result.ok]
        passed = len(self.results) - len(failed)

        if self.console is not None:
            table = Table(title="Millscale pre-commit gate", header_style="bold")
            table.add_column("Gate", no_wrap=True)
            table.add_column("Result", no_wrap=True)
            table.add_column("Detail", overflow="fold")
            table.add_column("Time", justify="right", no_wrap=True)
            for gate, result, duration in self.results:
                table.add_row(
                    gate.title,
                    "[green]PASS[/]" if result.ok else "[red]FAIL[/]",
                    result.summary,
                    f"{duration:.1f}s",
                )
            self.console.print()
            self.console.print(table)
        else:
            print("\npre-commit gate summary:")
            for gate, result, duration in self.results:
                print(
                    f"  {'PASS' if result.ok else 'FAIL'}  {gate.title}: "
                    f"{result.summary} ({duration:.1f}s)"
                )

        if failed:
            self._print(
                f"FAIL: {len(failed)} gate(s) failed ({', '.join(gate.key for gate in failed)}); "
                "the gate stopped at the first failure."
            )
            return 1

        if not full_gate:
            self._print(
                f"PARTIAL: {passed}/{len(self.gates)} selected gate(s) passed in "
                f"{elapsed:.1f}s; this is not a full pre-commit gate."
            )
            return 0

        self._print(
            f"PASS: Millscale pre-commit gate ({passed}/{len(self.gates)} gates) "
            f"in {elapsed:.1f}s."
        )
        self._print("This is a local/CI structural gate, not a release qualification.")
        return 0


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--list",
        action="store_true",
        help="list the gate inventory and exit",
    )
    parser.add_argument(
        "--only",
        action="append",
        metavar="GATE",
        help="run only the named gate (repeatable; partial gate for debugging)",
    )
    parser.add_argument(
        "--no-rich",
        action="store_true",
        help="plain text even when stdout is a terminal",
    )
    parser.add_argument(
        "--ci",
        action="store_true",
        help="CI mode: plain text, no interactive progress",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="print full output for passing gates too",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)

    for tool in ("git", "bash"):
        if shutil.which(tool) is None:
            print(f"FAIL: required tool {tool!r} is not installed.", file=sys.stderr)
            return 1
    if shutil.which("cargo") is None or shutil.which("rustc") is None:
        print(
            "FAIL: Rust/Cargo is not installed; install the toolchain first.",
            file=sys.stderr,
        )
        return 1

    try:
        gates = build_gates()
    except RuntimeError as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1

    if args.list:
        for gate in gates:
            print(f"{gate.key:20} {gate.title:24} {gate.command}")
        return 0

    selected = gates
    if args.only:
        known = {gate.key for gate in gates}
        unknown = [key for key in args.only if key not in known]
        if unknown:
            print(
                f"FAIL: unknown gate(s): {', '.join(unknown)}; use --list.",
                file=sys.stderr,
            )
            return 2
        wanted = set(args.only)
        selected = [gate for gate in gates if gate.key in wanted]

    use_rich = (
        _HAVE_RICH
        and not args.no_rich
        and not args.ci
        and sys.stdout.isatty()
    )
    if (
        not use_rich
        and not args.no_rich
        and not args.ci
        and sys.stdout.isatty()
        and not _HAVE_RICH
    ):
        print(
            "NOTE: install rich for interactive progress: "
            "python3 -m pip install -r requirements-dev.txt",
            file=sys.stderr,
        )

    runner = GateRunner(selected, use_rich, args.verbose)
    try:
        return runner.run(full_gate=args.only is None)
    except KeyboardInterrupt:
        print("\npre-commit gate cancelled.", file=sys.stderr)
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
