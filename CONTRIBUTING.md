# Contributing

Start with AGENTS.md and the milestone backlog. Open or select an issue with
acceptance criteria; use a focused branch and PR. Run `python3 scripts/do-precheck.py`
before committing (or `./scripts/check.sh` for the plain CI-equivalent gate) and
relevant synthetic tests. Include reproducible benchmark evidence for hot-path
changes and independent review for unsafe or destructive boundaries. No personal
media, raw private paths, thumbnail caches or generated artifacts in Git. The
historical scripts are guarded and intended only for isolated disposable test runs.
Before contributing codecs or reference assets, document their specification/source,
license, provenance and reproduction instructions. Do not add runtime native media
libraries or mandatory plugin infrastructure.

Significant changes that establish or change a consequential architectural
decision need an architecture decision record. Read the policy in
[`design/adr/README.md`](design/adr/README.md) and use the template in
[`design/adr/0000-template.md`](design/adr/0000-template.md). State the
architectural impact assessment in the pull request, update the single ADR index in
the same change, and do not accept a Proposed record on the maintainer's behalf.
`python3 scripts/do-precheck.py` includes the ADR validator; a failure blocks
completion.
