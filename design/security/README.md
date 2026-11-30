# Security and incident records

This directory holds engineering security material: incident records, remediation
decisions and audits of source-modifying operations. It is not user documentation.

| Record | Scope |
|---|---|
| [INCIDENT-2026-11-29-mounted-trash-empty.md](INCIDENT-2026-11-29-mounted-trash-empty.md) | Destructive Empty Trash sweep of a mounted Trash root during Session 07 testing |
| [OPERATIONS-AUDIT-2026-11-29.md](OPERATIONS-AUDIT-2026-11-29.md) | Audit of every source-modifying operation in the file-operation engine |
| [SELF-REVIEW-2026-11-29.md](SELF-REVIEW-2026-11-29.md) | Adversarial maintainer self-review: Trash restore confinement, archive bounds, reviewed areas and remaining independent-review work |
| [REVIEW-PACKAGE.md](REVIEW-PACKAGE.md) | Scope, evidence map and checklist for an external independent reviewer; explicitly not a signoff |

Rules for this directory:

- Confirmed findings (reproducible from committed code or on-disk evidence) are
  separated from assumptions and hypotheses, and each item names which it is.
- Evidence is preserved read-only. No record here authorises recovery,
  reconciliation, repair or deletion of any personal Trash contents.
- Remediation items are tracked to closure with commit identifiers and tests.
