//! Removable media, mounts and MTP/PTP devices (MS-28).
//!
//! Discovery is explicit and bounded. Block devices come from `lsblk -J`;
//! phones/cameras come from the GVFS volume list (`gio mount -li`). Mount,
//! unmount and eject ask `udisksctl` (block devices) or GVFS (URI devices), so
//! PolicyKit/GVFS own privilege and authentication. Nothing here runs on the UI
//! thread and no device is polled continuously.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::x11::uri_to_path;

/// Hard cap on helper output.
pub const MAX_OUTPUT: usize = 64 * 1024;
/// Deadline for one mount/unmount/eject.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(25);
/// Deadline for the discovery commands.
const LIST_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Mount,
    Unmount,
    Eject,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub label: String,
    /// `/dev/sdb1`, or a GVFS URI such as `mtp://...`.
    pub device: String,
    pub mount_point: Option<PathBuf>,
    pub fstype: String,
    pub size: String,
    pub removable: bool,
    pub ejectable: bool,
}

impl Device {
    fn from_block(
        path: &str,
        label: Option<&str>,
        fstype: &str,
        size: &str,
        mount: Option<&str>,
    ) -> Self {
        let label = label
            .filter(|l| !l.is_empty())
            .map(|l| l.to_string())
            .unwrap_or_else(|| {
                path.rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(path)
                    .to_string()
            });
        Self {
            label,
            device: path.to_string(),
            mount_point: mount.map(PathBuf::from),
            fstype: fstype.to_string(),
            size: size.to_string(),
            removable: true,
            ejectable: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub device: String,
    pub mount_point: Option<PathBuf>,
    pub detail: String,
}

/// List removable block devices and GVFS phone/camera volumes. Blocking; call
/// only on a worker.
pub fn list() -> Vec<Device> {
    let mut out = parse_lsblk(&capture(
        "lsblk",
        &[
            "-J",
            "-o",
            "NAME,PATH,LABEL,FSTYPE,SIZE,MOUNTPOINT,RM,HOTPLUG,TYPE",
        ],
    ));
    for device in parse_gio_volumes(&capture("gio", &["mount", "-li"])) {
        if !out.iter().any(|d| d.device == device.device) {
            out.push(device);
        }
    }
    out.sort_by_key(|a| a.label.to_lowercase());
    out.truncate(16);
    out
}

/// Parse `lsblk --json` output. Only removable/hotplug devices are returned;
/// fixed internal disks stay out of the Devices list. Nested partitions are
/// visited once.
pub fn parse_lsblk(text: &str) -> Vec<Device> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    fn walk(node: &serde_json::Value, out: &mut Vec<Device>) {
        let Some(devices) = node.get("blockdevices").and_then(|v| v.as_array()) else {
            return;
        };
        for d in devices {
            let path = d.get("path").and_then(|v| v.as_str()).unwrap_or_default();
            let fstype = d.get("fstype").and_then(|v| v.as_str()).unwrap_or_default();
            let kind = d.get("type").and_then(|v| v.as_str()).unwrap_or_default();
            let rm = d.get("rm").and_then(|v| v.as_bool()).unwrap_or(false);
            let hotplug = d.get("hotplug").and_then(|v| v.as_bool()).unwrap_or(false);
            let mount = d.get("mountpoint").and_then(|v| v.as_str());
            let has_fs = !fstype.is_empty() && kind != "disk";
            if !path.is_empty() && (rm || hotplug) && (has_fs || mount.is_some()) {
                out.push(Device::from_block(
                    path,
                    d.get("label").and_then(|v| v.as_str()),
                    fstype,
                    d.get("size").and_then(|v| v.as_str()).unwrap_or_default(),
                    mount,
                ));
            }
            if let Some(children) = d.get("children").and_then(|v| v.as_array()) {
                let nested = serde_json::json!({ "blockdevices": children });
                walk(&nested, out);
            }
        }
    }
    walk(&root, &mut out);
    out
}

/// Parse phone/camera volumes from `gio mount -li`. Only GVFS URI-backed
/// volumes are returned; block volumes are covered by `lsblk`.
pub fn parse_gio_volumes(text: &str) -> Vec<Device> {
    let mut out = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        if !line.starts_with("Volume(") {
            i += 1;
            continue;
        }
        let label = line
            .split_once("):")
            .map(|(_, l)| l.trim().to_string())
            .unwrap_or_default();
        let start = i + 1;
        i += 1;
        while i < lines.len() && !lines[i].starts_with("Volume(") && !lines[i].starts_with("Drive(")
        {
            i += 1;
        }
        let block = lines[start..i].join("\n");
        let field = |name: &str| {
            block.lines().find_map(|l| {
                let l = l.trim();
                l.strip_prefix(name)
                    .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string())
            })
        };
        let Some(root) = field("activation_root=").or_else(|| field("activation-root=")) else {
            continue;
        };
        if !(root.starts_with("mtp://") || root.starts_with("gphoto2://")) {
            continue;
        }
        let mount = field("mount=")
            .and_then(|m| uri_to_path(&m))
            .filter(|p| p.is_dir());
        let ejectable = field("can_eject=").as_deref() != Some("0");
        out.push(Device {
            label: if label.is_empty() {
                root.clone()
            } else {
                label
            },
            device: root,
            mount_point: mount,
            fstype: "MTP/PTP".into(),
            size: String::new(),
            removable: true,
            ejectable,
        });
    }
    out
}

/// Command used for an operation, split out for tests and diagnostics.
pub fn command_for(
    op: Op,
    device: &str,
    mount_point: Option<&std::path::Path>,
) -> (String, Vec<String>) {
    let remote = device.contains("://");
    match (op, remote) {
        (Op::Mount, true) => ("gio".into(), vec!["mount".into(), device.into()]),
        (Op::Mount, false) => (
            "udisksctl".into(),
            vec!["mount".into(), "-b".into(), device.into()],
        ),
        (Op::Unmount, true) => {
            let target = mount_point
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| device.to_string());
            ("gio".into(), vec!["mount".into(), "-u".into(), target])
        }
        (Op::Unmount, false) => (
            "udisksctl".into(),
            vec!["unmount".into(), "-b".into(), device.into()],
        ),
        (Op::Eject, true) => (
            "gio".into(),
            vec!["mount".into(), "-e".into(), device.into()],
        ),
        (Op::Eject, false) => (
            "udisksctl".into(),
            vec!["power-off".into(), "-b".into(), device.into()],
        ),
    }
}

/// Run one mount/unmount/eject. Blocking; call only on a worker.
pub fn run(op: Op, device: &str, mount_point: Option<&std::path::Path>) -> Result<Outcome, String> {
    let (program, args) = command_for(op, device, mount_point);
    run_with(&program, &args, op, device, DEFAULT_TIMEOUT)
}

fn run_with(
    program: &str,
    args: &[String],
    op: Op,
    device: &str,
    timeout: Duration,
) -> Result<Outcome, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!(
                    "Removable-media tools are not installed (the “{program}” command is missing)"
                )
            } else {
                format!("Could not start {program}: {e}")
            }
        })?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                timed_out = true;
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                let _ = child.kill();
                break None;
            }
        }
    };
    let _ = child.wait();
    let out = stdout.and_then(|h| h.join().ok()).unwrap_or_default();
    let err = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
    let out = String::from_utf8_lossy(&out).trim().to_string();
    if timed_out {
        return Err(format!(
            "{} {device} timed out; the device may be busy",
            match op {
                Op::Mount => "Mounting",
                Op::Unmount => "Unmounting",
                Op::Eject => "Ejecting",
            }
        ));
    }
    match status {
        Some(s) if s.success() => {
            let mount_point = if op == Op::Mount {
                parse_mounted_at(&out)
            } else {
                None
            };
            Ok(Outcome {
                device: device.to_string(),
                mount_point,
                detail: out,
            })
        }
        _ => {
            let message = String::from_utf8_lossy(&err).trim().to_string();
            Err(if message.is_empty() {
                format!("The device operation failed for {device}")
            } else {
                message
            })
        }
    }
}

/// `udisksctl mount` prints `Mounted /dev/sdb1 at /run/media/u/LABEL.`.
pub fn parse_mounted_at(output: &str) -> Option<PathBuf> {
    let (_, rest) = output.split_once(" at ")?;
    let path = rest.trim().trim_end_matches('.').trim_matches('"');
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn capture(program: &str, args: &[&str]) -> String {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return String::new();
    };
    let mut out = Vec::new();
    if let Some(mut pipe) = child.stdout.take() {
        let mut chunk = [0u8; 8192];
        let deadline = Instant::now() + LIST_TIMEOUT;
        while Instant::now() < deadline {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if out.len() < MAX_OUTPUT {
                        let room = MAX_OUTPUT - out.len();
                        out.extend_from_slice(&chunk[..n.min(room)]);
                    }
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    String::from_utf8_lossy(&out).into_owned()
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> Option<std::thread::JoinHandle<Vec<u8>>> {
    pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < MAX_OUTPUT {
                            let room = MAX_OUTPUT - buf.len();
                            buf.extend_from_slice(&chunk[..n.min(room)]);
                        }
                    }
                }
            }
            buf
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn lsblk_keeps_removable_partitions_and_skips_fixed_disks() {
        let json = r#"{"blockdevices":[
          {"name":"sda","path":"/dev/sda","label":null,"fstype":null,"size":"500G","mountpoint":null,"rm":false,"hotplug":false,"type":"disk"},
          {"name":"sdb","path":"/dev/sdb","label":null,"fstype":null,"size":"32G","mountpoint":null,"rm":true,"hotplug":true,"type":"disk","children":[
            {"name":"sdb1","path":"/dev/sdb1","label":"USB STICK","fstype":"vfat","size":"32G","mountpoint":"/run/media/u/USB","rm":true,"hotplug":true,"type":"part"}
          ]}
        ]}"#;
        let devices = parse_lsblk(json);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].device, "/dev/sdb1");
        assert_eq!(devices[0].label, "USB STICK");
        assert_eq!(
            devices[0].mount_point.as_deref(),
            Some(std::path::Path::new("/run/media/u/USB"))
        );
        assert!(devices[0].ejectable);
    }

    #[test]
    fn gio_volumes_extract_phone_activation_roots() {
        let text = r#"Volume(0): Phone
  Type: GProxyVolume (GProxyVolumeMonitorGPhoto2)
  ids:
   unix-device: 'usb:001,002'
  activation_root=mtp://[usb:001,002]/
  can_eject=1
Volume(1): USB STICK
  Type: GProxyVolume (GProxyVolumeMonitorUDisks2)
  ids:
   unix-device: '/dev/sdb1'
  mount=file:///run/media/u/USB
  can_eject=1
Drive(0): Phone
  Type: GProxyDrive
"#;
        let devices = parse_gio_volumes(text);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].device, "mtp://[usb:001,002]/");
        assert!(devices[0].ejectable);
    }

    #[test]
    fn commands_choose_udisks_for_block_and_gio_for_uri() {
        let (p, a) = command_for(Op::Mount, "/dev/sdb1", None);
        assert_eq!(p, "udisksctl");
        assert_eq!(a, vec!["mount", "-b", "/dev/sdb1"]);
        let (p, a) = command_for(Op::Mount, "mtp://[usb:001,002]/", None);
        assert_eq!(p, "gio");
        assert_eq!(a, vec!["mount", "mtp://[usb:001,002]/"]);
        let (p, a) = command_for(
            Op::Unmount,
            "mtp://[usb:001,002]/",
            Some(std::path::Path::new("/run/user/1/gvfs/mtp:host=x")),
        );
        assert_eq!(p, "gio");
        assert_eq!(a[2], "/run/user/1/gvfs/mtp:host=x");
        let (p, a) = command_for(Op::Eject, "/dev/sdb1", None);
        assert_eq!(p, "udisksctl");
        assert_eq!(a, vec!["power-off", "-b", "/dev/sdb1"]);
    }

    #[test]
    fn mount_output_and_fake_tool_errors_are_parsed() {
        assert_eq!(
            parse_mounted_at("Mounted /dev/sdb1 at /run/media/u/USB STICK."),
            Some(PathBuf::from("/run/media/u/USB STICK"))
        );
        assert_eq!(parse_mounted_at("nothing"), None);

        let dir = std::env::temp_dir().join(format!(
            "ms-device-run-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("ok");
        std::fs::write(
            &ok,
            "#!/bin/sh\necho 'Mounted /dev/sdb1 at /run/media/u/USB.'\n",
        )
        .unwrap();
        let bad = dir.join("bad");
        std::fs::write(&bad, "#!/bin/sh\necho 'Device is busy' >&2\nexit 1\n").unwrap();
        for p in [&ok, &bad] {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Running a just-written script directly can hit ETXTBSY on overlay
        // filesystems; an explicit interpreter avoids the race.
        let out = run_with(
            "/bin/sh",
            &[ok.to_string_lossy().into_owned()],
            Op::Mount,
            "/dev/sdb1",
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(
            out.mount_point.as_deref(),
            Some(std::path::Path::new("/run/media/u/USB"))
        );
        let err = run_with(
            "/bin/sh",
            &[bad.to_string_lossy().into_owned()],
            Op::Mount,
            "/dev/sdb1",
            Duration::from_secs(2),
        )
        .unwrap_err();
        assert!(err.contains("Device is busy"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
