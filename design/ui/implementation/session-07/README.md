# Session 07 captures

Synthetic `/tmp` fixtures only; the sidebar is hidden by an isolated config so no
personal mount names or home paths appear.

| File | Shows |
|---|---|
| `copy-confirm.png` | Copy plan with item count, total size, destination and explicit Cancel/Copy |
| `conflict-dialog.png` | Existing-destination conflict with Replace / Skip / Keep both / Cancel |

The Trash overlay is not captured here because the reference host has mounted
filesystems with personal Trash entries; the code is covered by isolated worker
tests and manual synthetic runs.
