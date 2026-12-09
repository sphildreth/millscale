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

## Packaging checks

The Debian and Fedora package paths are verified offline from one vendored
source tarball:

```bash
scripts/make-vendored-source.sh
# In a clean Debian container with cargo/rustc, debhelper and lintian:
scripts/check-packaging-deb.sh
# In a clean Fedora container with rpm-build, cargo/rust and appstream:
scripts/check-packaging-rpm.sh
```

Do not publish or sign artifacts from a development session; publication is a
maintainer release action.

## Continuous integration

CI runs the same `scripts/check.sh` gate on Ubuntu 24.04 and on Fedora (the
reference distribution), plus `cargo deny check` (licences, bans and
advisories), a bounded `cargo-fuzz` smoke for the archive/ASF/cache/content/MP4
targets, and a non-gating `cargo llvm-cov` report. The fuzz smoke uses a small
run count; long campaigns remain a manual, bounded activity. The local gate does
not run `cargo deny` because it needs the advisory database cache; run it
explicitly before a dependency change.
