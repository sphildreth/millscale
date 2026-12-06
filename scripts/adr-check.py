#!/usr/bin/env python3
"""Validate Millscale's authoritative ADR repository.

The policy is ``design/adr/README.md`` and the mandatory record format is
``design/adr/0000-template.md``. This validator is deliberately dependency-free:
it uses only the Python standard library.

    python3 scripts/adr-check.py

Checks:

* canonical flat layout (``design/adr/`` only, no subdirectories or symlinks);
* four-digit identifiers, filenames and headings;
* the reserved template and the complete, ordered, duplicate-free index;
* required front matter, statuses, dates and fourteen body sections for every
  new (template-era) record;
* relationship identifiers and reciprocal amendment/supersession links;
* relative Markdown links inside templated records;
* policy references in ``AGENTS.md`` and the pull-request template;
* gate integration in ``scripts/do-precheck.py`` and ``scripts/check.sh``.

ADRs 0001-0017 predate the policy and are validated as legacy records: their
heading, filename and index entry are checked, but their free-form body is not
rewritten or schema-checked. The legacy set is fixed and cannot be extended to
new records. The validator establishes structure and consistency; it cannot
establish that a decision is semantically correct or that a claimed approval is
authentic. Maintainer and independent review remain required for those matters.
"""
from __future__ import annotations

import datetime as dt
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ADR_DIR = ROOT / "design" / "adr"
POLICY = ADR_DIR / "README.md"
TEMPLATE = ADR_DIR / "0000-template.md"
AGENTS = ROOT / "AGENTS.md"
PR_TEMPLATE = ROOT / ".github" / "pull_request_template.md"
CHECK_SCRIPT = ROOT / "scripts" / "check.sh"
PRECHECK_SCRIPT = ROOT / "scripts" / "do-precheck.py"

LEGACY_IDS = frozenset(range(1, 18))
STATUSES = ("Proposed", "Accepted", "Rejected", "Superseded")
RECORD_KINDS = ("decision", "as-built")
SCOPES = ("platform", "cross-component", "component")

ADR_ID_RE = re.compile(r"^ADR-(\d{4})$")
ADR_FILE_RE = re.compile(r"^(\d{4})-([a-z0-9]+(?:-[a-z0-9]+)*)\.md$")
HEADING_RE = re.compile(r"^# ADR (\d{4}) — (.+?)\s*$", re.MULTILINE)
FRONT_MATTER_RE = re.compile(r"\A---\n(.*?)\n---\n", re.DOTALL)
INDEX_RE = re.compile(
    r"^\|\s*\[ADR-(\d{4})\]\(([^)]+)\)\s*"
    r"\|\s*(.*?)\s*\|\s*(.*?)\s*\|\s*(.*?)\s*\|\s*$"
)
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
LINK_RE = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")

REQUIRED_FIELDS = (
    "id", "title", "status", "record_kind", "scope", "components",
    "categories", "summary", "date_recorded", "date_proposed", "date_accepted",
    "date_rejected", "date_superseded", "decision_authority",
    "decision_reference", "status_authority", "status_reference", "supersedes",
    "superseded_by", "amends", "amended_by", "refines", "related_adrs",
    "legacy_ids", "qualification",
)
LIST_FIELDS = (
    "components", "categories", "supersedes", "superseded_by", "amends",
    "amended_by", "refines", "related_adrs", "legacy_ids",
)
RELATIONSHIP_FIELDS = ("supersedes", "superseded_by", "amends", "amended_by", "refines")

SECTIONS = (
    (1, "Context and problem statement"),
    (2, "Requirements and decision drivers"),
    (3, "Alternatives considered"),
    (4, "Decision"),
    (5, "Rationale"),
    (6, "Binding architectural constraints and invariants"),
    (7, "Consequences and trade-offs"),
    (8, "Security, privacy and data integrity"),
    (9, "Performance, memory and operational implications"),
    (10, "Implementation, migration and recovery"),
    (11, "Verification and architectural fitness"),
    (12, "Related decisions and references"),
    (13, "Decision authority and lifecycle history"),
    (14, "As-built reconstruction and outstanding decisions"),
)
SECTION7_SUBSECTIONS = (
    "Positive consequences",
    "Negative consequences and risks",
    "Compatibility and product behavior",
)
PLACEHOLDERS = (
    "ADR-NNNN",
    "YYYY-MM-DD",
    "[Concise title",
    "[Describe the problem",
    "[Requirement]",
    "[affected-component]",
    "[category]",
    "[One-sentence description",
    "[Pending maintainer decision",
)


class Checker:
    def __init__(self) -> None:
        self.errors: list[str] = []

    def fail(self, message: str) -> None:
        self.errors.append(message)

    def ok(self) -> bool:
        return not self.errors


def scalar(raw: str):
    raw = raw.strip()
    if len(raw) >= 2 and raw[0] == raw[-1] and raw[0] in "\"'":
        return raw[1:-1]
    if raw == "null":
        return None
    return raw


def parse_front_matter(body: str, where: str) -> dict:
    data: dict = {}
    key = None
    for line_number, raw in enumerate(body.splitlines(), start=1):
        line = raw.rstrip()
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        list_item = re.match(r"^\s+-\s+(.*)$", line)
        if list_item:
            if key is None:
                raise ValueError(f"{where}:{line_number}: list item without a key")
            current = data.get(key)
            if not isinstance(current, list):
                current = []
            current.append(scalar(list_item.group(1)))
            data[key] = current
            continue
        field = re.match(r"^([A-Za-z_][A-Za-z0-9_]*):\s*(.*)$", line)
        if not field:
            raise ValueError(f"{where}:{line_number}: cannot parse front matter")
        key, value = field.group(1), field.group(2).strip()
        if value == "" or value == "[]":
            data[key] = []
        elif value.startswith("[") and value.endswith("]"):
            inner = value[1:-1].strip()
            data[key] = [scalar(item.strip()) for item in inner.split(",")] if inner else []
        else:
            data[key] = scalar(value)
    return data


def legacy_status(text: str) -> str | None:
    header = "\n".join(text.splitlines()[:30])
    match = re.search(r"^\s*-?\s*Status:\s*(.+?)\s*$", header, re.MULTILINE)
    if not match:
        return None
    value = match.group(1).strip().lower()
    if value.startswith("proposed"):
        return "Proposed"
    if value.startswith("accepted") or value.startswith("partially accepted"):
        return "Accepted"
    if value.startswith("rejected"):
        return "Rejected"
    if value.startswith("superseded"):
        return "Superseded"
    return None


def check_date(checker: Checker, adr: str, field: str, value) -> None:
    if value is None:
        return
    if not isinstance(value, str) or not DATE_RE.match(value):
        checker.fail(f"{adr}: {field} must be null or a quoted YYYY-MM-DD date")
        return
    try:
        dt.date.fromisoformat(value)
    except ValueError:
        checker.fail(f"{adr}: {field} is not a real calendar date: {value}")


def collect_records(checker: Checker) -> dict[int, dict]:
    if not ADR_DIR.is_dir():
        checker.fail("design/adr/ is missing")
        return {}
    records: dict[int, dict] = {}
    for path in sorted(ADR_DIR.iterdir(), key=lambda item: item.name):
        if path.name in ("README.md", "0000-template.md"):
            continue
        if path.is_symlink():
            checker.fail(f"design/adr/{path.name}: symlinks are prohibited")
            continue
        if path.is_dir():
            checker.fail(f"design/adr/{path.name}/: subdirectories are prohibited")
            continue
        if path.suffix != ".md":
            checker.fail(f"design/adr/{path.name}: only Markdown records are allowed")
            continue
        match = ADR_FILE_RE.match(path.name)
        if not match:
            checker.fail(
                f"design/adr/{path.name}: expected NNNN-short-kebab-case-title.md"
            )
            continue
        number = int(match.group(1))
        if number == 0:
            checker.fail(f"design/adr/{path.name}: 0000 is permanently reserved")
            continue
        if number in records:
            checker.fail(f"duplicate ADR identifier {number:04d}")
            continue

        text = path.read_text(encoding="utf-8")
        heading = HEADING_RE.search(text)
        if not heading:
            checker.fail(f"{path.name}: missing '# ADR NNNN — Title' heading")
            continue
        heading_number = int(heading.group(1))
        title = heading.group(2).strip()
        if heading_number != number:
            checker.fail(
                f"{path.name}: heading number {heading_number:04d} does not match filename"
            )
        if not title:
            checker.fail(f"{path.name}: heading title is empty")

        front_matter_match = FRONT_MATTER_RE.match(text)
        record = {
            "path": path,
            "number": number,
            "title": title,
            "text": text,
            "new": front_matter_match is not None,
            "fm": {},
            "status": None,
        }

        if front_matter_match:
            try:
                fm = parse_front_matter(front_matter_match.group(1), path.name)
            except ValueError as error:
                checker.fail(str(error))
                continue
            record["fm"] = fm
            record["status"] = fm.get("status")
        else:
            if number not in LEGACY_IDS:
                checker.fail(
                    f"{path.name}: new records must use design/adr/0000-template.md "
                    "(legacy records are fixed to 0001-0017)"
                )
                continue
            status = legacy_status(text)
            if status is None:
                checker.fail(f"{path.name}: cannot determine legacy status")
                continue
            record["status"] = status
        records[number] = record
    return records


def check_template(checker: Checker) -> None:
    if not TEMPLATE.is_file():
        checker.fail("design/adr/0000-template.md is missing")
        return
    text = TEMPLATE.read_text(encoding="utf-8")
    if not FRONT_MATTER_RE.match(text):
        checker.fail("0000-template.md: missing YAML front matter")
    if "id: ADR-NNNN" not in text:
        checker.fail("0000-template.md: id must remain ADR-NNNN")
    for field in REQUIRED_FIELDS:
        if not re.search(rf"^{re.escape(field)}:", text, re.MULTILINE):
            checker.fail(f"0000-template.md: missing front matter field {field}")
    for number, title in SECTIONS:
        if not re.search(rf"^## {number}\. {re.escape(title)}\s*$", text, re.MULTILINE):
            checker.fail(f"0000-template.md: missing section {number}. {title}")
    for title in SECTION7_SUBSECTIONS:
        if not re.search(rf"^### {re.escape(title)}\s*$", text, re.MULTILINE):
            checker.fail(f"0000-template.md: missing subsection {title}")


def check_new_record(checker: Checker, record: dict, records: dict[int, dict]) -> None:
    path = record["path"]
    text = record["text"]
    fm = record["fm"]
    adr = f"ADR-{record['number']:04d}"

    for field in REQUIRED_FIELDS:
        if field not in fm:
            checker.fail(f"{path.name}: missing front matter field {field}")
    for field in LIST_FIELDS:
        value = fm.get(field)
        if value is not None and not isinstance(value, list):
            checker.fail(f"{path.name}: {field} must be a list")

    if fm.get("id") != adr:
        checker.fail(f"{path.name}: id must be {adr}, got {fm.get('id')!r}")
    if fm.get("title") != record["title"]:
        checker.fail(f"{path.name}: front matter title must match the heading")
    if fm.get("status") not in STATUSES:
        checker.fail(f"{path.name}: invalid status {fm.get('status')!r}")
    if fm.get("record_kind") not in RECORD_KINDS:
        checker.fail(f"{path.name}: invalid record_kind {fm.get('record_kind')!r}")
    if fm.get("scope") not in SCOPES:
        checker.fail(f"{path.name}: invalid scope {fm.get('scope')!r}")
    components = fm.get("components")
    if not isinstance(components, list) or not components:
        checker.fail(f"{path.name}: components must be a non-empty list")
    elif fm.get("scope") == "component" and len(components) != 1:
        checker.fail(f"{path.name}: component scope requires exactly one component")
    categories = fm.get("categories")
    if not isinstance(categories, list) or not categories:
        checker.fail(f"{path.name}: categories must be a non-empty list")
    for field in ("summary", "qualification"):
        value = fm.get(field)
        if not isinstance(value, str) or not value.strip():
            checker.fail(f"{path.name}: {field} must be a non-empty string")

    for field in (
        "date_recorded", "date_proposed", "date_accepted", "date_rejected",
        "date_superseded",
    ):
        check_date(checker, path.name, field, fm.get(field))

    status = fm.get("status")
    required_when = {
        "Proposed": ("date_proposed",),
        "Accepted": (
            "date_proposed", "date_accepted", "decision_authority",
            "decision_reference", "status_authority", "status_reference",
        ),
        "Rejected": (
            "date_proposed", "date_rejected", "decision_authority",
            "decision_reference", "status_authority", "status_reference",
        ),
        "Superseded": (
            "date_proposed", "date_accepted", "date_superseded",
            "decision_authority", "decision_reference", "status_authority",
            "status_reference", "superseded_by",
        ),
    }
    for field in required_when.get(status, ()):
        value = fm.get(field)
        if value is None or value == [] or value == "":
            checker.fail(f"{path.name}: {status} requires {field}")

    for number, title in SECTIONS:
        if not re.search(rf"^## {number}\. {re.escape(title)}\s*$", text, re.MULTILINE):
            checker.fail(f"{path.name}: missing section {number}. {title}")
    for title in SECTION7_SUBSECTIONS:
        if not re.search(rf"^### {re.escape(title)}\s*$", text, re.MULTILINE):
            checker.fail(f"{path.name}: missing subsection {title}")

    for placeholder in PLACEHOLDERS:
        if placeholder in text:
            checker.fail(f"{path.name}: unresolved template placeholder {placeholder!r}")

    for field in RELATIONSHIP_FIELDS:
        values = fm.get(field, [])
        if not isinstance(values, list):
            continue
        for related in values:
            match = ADR_ID_RE.match(str(related))
            if not match:
                checker.fail(f"{path.name}: invalid {field} relationship {related!r}")
                continue
            related_number = int(match.group(1))
            if related_number == record["number"]:
                checker.fail(f"{path.name}: {field} cannot reference itself")
            elif related_number not in records:
                checker.fail(f"{path.name}: {field} references missing ADR-{related_number:04d}")

    for related in fm.get("supersedes", []) or []:
        match = ADR_ID_RE.match(str(related))
        if not match:
            continue
        target = records.get(int(match.group(1)))
        if target and target["new"]:
            expected = f"ADR-{record['number']:04d}"
            if expected not in (target["fm"].get("superseded_by") or []):
                checker.fail(
                    f"{path.name}: supersedes {related} but {related} does not list "
                    f"{expected} in superseded_by"
                )
    for related in fm.get("superseded_by", []) or []:
        match = ADR_ID_RE.match(str(related))
        if not match:
            continue
        target = records.get(int(match.group(1)))
        if target and target["new"]:
            expected = f"ADR-{record['number']:04d}"
            if expected not in (target["fm"].get("supersedes") or []):
                checker.fail(
                    f"{path.name}: superseded_by {related} but {related} does not list "
                    f"{expected} in supersedes"
                )
    for related in fm.get("amends", []) or []:
        match = ADR_ID_RE.match(str(related))
        if not match:
            continue
        target = records.get(int(match.group(1)))
        if target and target["new"]:
            expected = f"ADR-{record['number']:04d}"
            if expected not in (target["fm"].get("amended_by") or []):
                checker.fail(
                    f"{path.name}: amends {related} but {related} does not list "
                    f"{expected} in amended_by"
                )
    for related in fm.get("amended_by", []) or []:
        match = ADR_ID_RE.match(str(related))
        if not match:
            continue
        target = records.get(int(match.group(1)))
        if target and target["new"]:
            expected = f"ADR-{record['number']:04d}"
            if expected not in (target["fm"].get("amends") or []):
                checker.fail(
                    f"{path.name}: amended_by {related} but {related} does not list "
                    f"{expected} in amends"
                )

    for link in LINK_RE.findall(text):
        if link.startswith(("http://", "https://", "mailto:", "#")):
            continue
        target = link.split("#", 1)[0].strip()
        if not target or target.startswith("/"):
            continue
        resolved = (path.parent / target).resolve()
        if not resolved.exists():
            checker.fail(f"{path.name}: broken relative link {link!r}")


def check_index(checker: Checker, records: dict[int, dict]) -> None:
    if not POLICY.is_file():
        checker.fail("design/adr/README.md is missing")
        return
    text = POLICY.read_text(encoding="utf-8")
    if text.count("<!-- ADR-INDEX:BEGIN -->") != 1:
        checker.fail("README.md: expected exactly one ADR-INDEX:BEGIN marker")
    if text.count("<!-- ADR-INDEX:END -->") != 1:
        checker.fail("README.md: expected exactly one ADR-INDEX:END marker")
    match = re.search(
        r"<!-- ADR-INDEX:BEGIN -->\n(.*?)\n<!-- ADR-INDEX:END -->",
        text,
        re.DOTALL,
    )
    if not match:
        checker.fail("README.md: index markers are missing or malformed")
        return

    rows: list[dict] = []
    for line in match.group(1).splitlines():
        stripped = line.strip()
        if not stripped or not stripped.startswith("|"):
            continue
        if "ADR | Title" in stripped:
            continue
        if re.match(r"^\|[\s:|-]+\|$", stripped):
            continue
        row = INDEX_RE.match(stripped)
        if not row:
            checker.fail(f"README.md: malformed index row {stripped!r}")
            continue
        rows.append(
            {
                "number": int(row.group(1)),
                "link": row.group(2).strip(),
                "title": row.group(3).strip(),
                "status": row.group(4).strip(),
                "qualification": row.group(5).strip(),
            }
        )

    seen: set[int] = set()
    for row in rows:
        number = row["number"]
        if number in seen:
            checker.fail(f"README.md: duplicate index row for ADR-{number:04d}")
        seen.add(number)
        record = records.get(number)
        if record is None:
            checker.fail(
                f"README.md: index row ADR-{number:04d} has no matching record file"
            )
            continue
        if row["link"] != record["path"].name:
            checker.fail(
                f"README.md: ADR-{number:04d} link must be {record['path'].name}"
            )
        if row["title"] != record["title"]:
            checker.fail(f"README.md: ADR-{number:04d} title does not match the heading")
        if row["status"] != record["status"]:
            checker.fail(
                f"README.md: ADR-{number:04d} status {row['status']!r} "
                f"does not match {record['status']!r}"
            )
        if not row["qualification"]:
            checker.fail(f"README.md: ADR-{number:04d} needs a scope/qualification note")

    missing = sorted(set(records) - seen)
    for number in missing:
        checker.fail(f"README.md: missing index row for ADR-{number:04d}")
    ordered = [row["number"] for row in rows]
    if ordered != sorted(ordered):
        checker.fail("README.md: index rows are not in numeric order")
    if len(rows) != len(records):
        checker.fail(
            f"README.md: index has {len(rows)} rows but {len(records)} records exist"
        )


def check_repository_integration(checker: Checker) -> None:
    if not AGENTS.is_file():
        checker.fail("AGENTS.md is missing")
    else:
        agents = AGENTS.read_text(encoding="utf-8")
        for reference in (
            "design/adr/README.md",
            "design/adr/0000-template.md",
            "Architecture decision records",
            "scripts/adr-check.py",
        ):
            if reference not in agents:
                checker.fail(f"AGENTS.md: missing ADR reference {reference!r}")

    if not PR_TEMPLATE.is_file():
        checker.fail(".github/pull_request_template.md is missing")
    else:
        template = PR_TEMPLATE.read_text(encoding="utf-8")
        if "Architectural impact assessment" not in template:
            checker.fail(
                "pull_request_template.md: missing architectural impact assessment"
            )

    if not PRECHECK_SCRIPT.is_file():
        checker.fail("scripts/do-precheck.py is missing")
    else:
        precheck_text = PRECHECK_SCRIPT.read_text(encoding="utf-8")
        if "adr-check.py" not in precheck_text:
            checker.fail("scripts/do-precheck.py: does not run scripts/adr-check.py")

    if not CHECK_SCRIPT.is_file():
        checker.fail("scripts/check.sh is missing")
    else:
        check_text = CHECK_SCRIPT.read_text(encoding="utf-8")
        if "do-precheck.py" not in check_text:
            checker.fail("scripts/check.sh: does not delegate to scripts/do-precheck.py")


def main() -> int:
    checker = Checker()
    check_template(checker)
    records = collect_records(checker)
    for record in records.values():
        if record["new"]:
            check_new_record(checker, record, records)
    check_index(checker, records)
    check_repository_integration(checker)

    legacy = sum(1 for record in records.values() if not record["new"])
    templated = len(records) - legacy
    if checker.ok():
        print(
            f"adr-check: OK — {len(records)} records "
            f"({legacy} legacy, {templated} templated); index complete"
        )
        return 0
    for error in checker.errors:
        print(f"adr-check: FAIL: {error}", file=sys.stderr)
    print(f"adr-check: {len(checker.errors)} finding(s)", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
