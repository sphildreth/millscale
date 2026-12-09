# MS-36 performance evidence (2026-12-09)

Raw logs behind `design/development/PERF-2026-12-09.md`.

- `bench-20k.txt`, `bench-100k.txt`: `millscale-bench` output on synthetic empty
  files under `/tmp/ms-perf` (tmpfs).
- `tel-100k.json`: app telemetry for a headless-Weston run on the 100k fixture
  (`--exit-after 8`), including first/listing paint and RSS.
- `app-100k.time`: `/usr/bin/time -v` maximum RSS for the same run.
- `strace-3.txt`, `strace-13.txt`: `strace -f -c -e trace=poll,ppoll,epoll_wait`
  totals for a 3 s and a 13 s run; both show 2 poll calls.

Fixtures and caches were disposable under `/tmp`; no personal files, real cache
or real Trash were used. Network, physical 4K and cold-page-cache runs were not
performed and are recorded as outstanding in the report.
