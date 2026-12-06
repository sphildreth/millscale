## Change and motivation

## Architectural impact assessment (mandatory)

- Affected crates and architectural boundaries:
- Applicable ADR IDs and requirements reviewed (link the records):
- New or changed architectural decision: `none` / `new` / `superseding` / `uncertain`
- Is a new ADR required? Reason:
- Conflicts, unresolved decisions and approval status:
- Planned architectural or behavioral verification:

> Read the policy in `design/adr/README.md` and the template in
> `design/adr/0000-template.md`. A code or configuration change that touches a
> governed area requires this assessment; a new ADR is not required merely to
> pass the gate. An agent must not accept its own Proposed ADR. If an ADR was
> added or changed, update the single index in this change.

## Evidence

- [ ] `python3 scripts/do-precheck.py` (or `bash scripts/check.sh`) passed (or unavailable checks are recorded with the reason)
- [ ] ADR validator passed; any new or changed ADR is in the single index
- [ ] Acceptance evidence recorded in `design/development/ACCEPTANCE-MATRIX.md` for affected requirements
- [ ] Relevant synthetic tests passed; hot-path changes include reproducible benchmark evidence
- [ ] Safety, failure and resource-limit behavior was considered for destructive, unsafe or worker changes
- [ ] User-facing changes documented in `docs/`; engineering decisions recorded in `design/`
- [ ] No personal media, raw private paths, generated caches, secrets or real-system access

## Compatibility, security and rollback

## Unresolved problems and follow-up work
