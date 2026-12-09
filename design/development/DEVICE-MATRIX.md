# Removable-device manual matrix (MS-28)

Automatic coverage is limited to parsers, command construction, deadlines and UI
state. A person with the hardware must complete the physical rows; do not mark a
row supported merely because the code path exists.

| Device / mode | Detect | Browse | Copy in/out | Unmount | Eject | Status |
|---|---|---|---|---|---|---|
| USB stick, FAT32/exFAT | `lsblk` removable/hotplug | — | — | — | — | **Not exercised** in this environment (no removable device present) |
| USB stick, ext4 | `lsblk` | — | — | — | — | **Not exercised** |
| USB SSD/HDD, non-removable flag | `lsblk` `hotplug=1` | — | — | — | — | **Not exercised** |
| Android phone, MTP | `gio mount -li` `activation_root=mtp://...` | — | — | — | — | **Not exercised** (parser fixture only) |
| Digital camera, PTP | GVFS volume | — | — | — | — | **Not exercised** |
| Optical drive / DVD | `lsblk` + `udisksctl` | — | — | — | — | **Not exercised** |
| Busy device (open file) | error path | — | — | — | — | **Unit only**: fake tool returns "Device is busy" |
| Missing helpers | `udisksctl`/`gio` absent | — | — | — | — | **Unit only**: spawn error is actionable |

## Automated evidence

- `devices::tests::lsblk_keeps_removable_partitions_and_skips_fixed_disks`:
  synthetic JSON with a fixed disk and a removable partition with a mount point.
- `devices::tests::gio_volumes_extract_phone_activation_roots`: synthetic
  `gio mount -li` with an MTP activation root and an internal USB volume.
- `devices::tests::commands_choose_udisks_for_block_and_gio_for_uri`: exact
  `udisksctl mount/unmount/power-off` and `gio mount/-u/-e` argv.
- `devices::tests::mount_output_and_fake_tool_errors_are_parsed`: `Mounted ...
  at ...`, stderr propagation, bounded fake command.
- `app::tests::{device_commands_track_the_selected_sidebar_device,
  a_device_operation_is_rejected_while_another_is_running}`: availability and
  one-at-a-time UI state.

## Safety rules

- Millscale never force-unmounts, powers off a busy device, or mounts by guessing
  a filesystem. `udisksctl` and GVFS own PolicyKit/GVFS authentication.
- No device is polled continuously; discovery is rebuilt on demand.
- The operation child is deadline-bounded (25 s) and output-capped; all work is
  on the auxiliary worker.
- No test reads or writes a real `/dev` device, real Trash, or operator media.
