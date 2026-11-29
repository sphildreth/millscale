# Security

Millscale performs local file operations and parses untrusted media and archives.
Do not run it as root. Bounded decoder workers, cache ownership checks, archive
extraction limits and Trash-restore confinement are implemented and tested; the
project has not yet completed an independent security review, so the current
self-review in `design/security/SELF-REVIEW-2026-11-29.md` is not a signoff. Report
security issues privately to the repository maintainer; enable GitHub private
vulnerability reporting when the repository is created. Do not include personal
media, filenames, secrets or private paths. Supply a minimal redistributable
fixture, affected version, reproduction steps and impact. No supported stable
release exists yet.
