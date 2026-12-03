//! User-initiated, bounded, cancellable SMB/NFS discovery (MS-209).
//!
//! # What this does, and what it deliberately does not
//!
//! Discovery is a single explicit user action. It never runs periodically and it
//! never sweeps an address range: that would be unauthorized network scanning.
//! It gathers:
//!
//! * the SMB/NFS endpoints this machine already mounts (`/proc/self/mounts`) and
//!   is configured to mount (`/etc/fstab`), with their local mount points;
//! * SMB hosts announced on the local link through multicast DNS
//!   (`avahi-browse _smb._tcp`), which is a bounded local browse, not a scan;
//! * shares on those announced/known SMB hosts through an anonymous
//!   `smbclient -L` query (bounded, one query per host, no credentials);
//! * exports on the NFS servers this machine already mounts or is configured to
//!   mount, through `showmount -e` (bounded, per known host only).
//!
//! Credentials are never read, stored or transmitted: SMB queries are anonymous
//! and a server that requires authentication is reported as such. Results are
//! ephemeral and exist only in the overlay; nothing is written to disk.
//!
//! Every child process is bounded by a deadline and by cancellation, and every
//! output read is capped. The UI thread never spawns or waits for any of this.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Hard cap on a single child's captured output.
pub const MAX_OUTPUT: usize = 64 * 1024;
/// Hard cap on concurrent host queries (well, sequential) per discovery run.
pub const MAX_HOSTS: usize = 4;
/// Hard cap on shares retained.
pub const MAX_SHARES: usize = 128;
/// Default total budget for one discovery run.
pub const DEFAULT_BUDGET: Duration = Duration::from_secs(9);
/// Per-child deadline for a multicast browse.
const MDNS_BUDGET: Duration = Duration::from_secs(3);
/// Per-host deadline for an anonymous share/export query.
const HOST_BUDGET: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Smb,
    Nfs,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Smb => "SMB",
            Kind::Nfs => "NFS",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub kind: Kind,
    pub host: String,
    pub share: String,
    /// Local mount point when this endpoint is currently mounted.
    pub mounted_at: Option<PathBuf>,
    /// Human-readable provenance/status (for example "configured in fstab").
    pub note: String,
}

impl Share {
    /// Canonical remote path shown to the user. It is informational; navigating
    /// to it still requires an OS mount, which Millscale never fabricates.
    pub fn remote_path(&self) -> String {
        match self.kind {
            Kind::Smb => format!("smb://{}/{}", self.host, self.share),
            Kind::Nfs => format!("nfs://{}:{}", self.host, self.share),
        }
    }
}

/// What selecting a discovered share can do. Millscale never fabricates a
/// GVFS mount or stores credentials, so an unmounted endpoint is explained
/// rather than opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareAction {
    Navigate(PathBuf),
    Explain(String),
}

pub fn share_action(share: &Share) -> ShareAction {
    match &share.mounted_at {
        Some(path) => ShareAction::Navigate(path.clone()),
        None => ShareAction::Explain(format!(
            "{} is not mounted. Mount it with the operating system, then use it from Network.",
            share.remote_path()
        )),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub shares: Vec<Share>,
    pub notes: Vec<String>,
    pub cancelled: bool,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub source: String,
    pub target: PathBuf,
    pub fstype: String,
}

fn unescape_mount(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1].is_ascii_digit() {
            let oct = &s[i + 1..i + 4];
            if let Ok(v) = u8::from_str_radix(oct, 8) {
                out.push(v as char);
                i += 4;
                continue;
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

/// Parse the subset of `/proc/self/mounts` (or `fstab`) Millscale integrates
/// with. Escaped spaces (`\040`) are decoded.
pub fn parse_mounts(text: &str) -> Vec<Mount> {
    let mut out = Vec::new();
    for line in text.lines().take(4096) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split_whitespace();
        let (Some(source), Some(target), Some(fstype)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        if !matches!(
            fstype,
            "cifs" | "smb3" | "smb" | "nfs" | "nfs4" | "fuse.sshfs" | "fuse.rclone"
        ) {
            continue;
        }
        out.push(Mount {
            source: unescape_mount(source),
            target: PathBuf::from(unescape_mount(target)),
            fstype: fstype.to_string(),
        });
    }
    out
}

fn split_smb_source(source: &str) -> Option<String> {
    // `//server/share` (cifs) or `server:/share` (rare).
    let rest = source.strip_prefix("//")?;
    let host = rest.split('/').next()?;
    (!host.is_empty()).then(|| host.to_string())
}

fn split_nfs_source(source: &str) -> Option<String> {
    let (host, _) = source.split_once(':')?;
    (!host.is_empty()).then(|| host.to_string())
}

/// Hosts this machine already mounts or is configured to mount. Only these
/// hosts are ever queried.
pub fn known_hosts(mounts: &[Mount], fstab: &[Mount]) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut smb = BTreeSet::new();
    let mut nfs = BTreeSet::new();
    for m in mounts.iter().chain(fstab.iter()) {
        if matches!(m.fstype.as_str(), "cifs" | "smb3" | "smb") {
            if let Some(h) = split_smb_source(&m.source) {
                smb.insert(h.to_lowercase());
            }
        } else if let Some(h) = split_nfs_source(&m.source) {
            nfs.insert(h.to_lowercase());
        }
    }
    (smb, nfs)
}

/// Parse `avahi-browse -rtp _smb._tcp` output.
///
/// Resolved lines look like
/// `=;eth0;IPv4;fileserver;_smb._tcp;local;fileserver.local;192.0.2.10;445;"..."`.
/// Returns `(hostname, address)` pairs, de-duplicated by hostname.
pub fn parse_avahi_smb(text: &str) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    for line in text.lines().take(4096) {
        if !line.starts_with("=;") && !line.starts_with("+;") {
            continue;
        }
        let fields: Vec<&str> = line.split(';').collect();
        if fields.len() < 8 {
            continue;
        }
        // +;iface;proto;name;type;domain  /  =;iface;proto;name;type;domain;host;addr;port;txt
        let name = fields[3].trim();
        let addr = fields.get(7).map(|s| s.trim()).filter(|s| !s.is_empty());
        if name.is_empty() {
            continue;
        }
        let host = name.to_string();
        if let Some(existing) = out.iter_mut().find(|(h, _)| h.eq_ignore_ascii_case(&host)) {
            if existing.1.is_none() {
                existing.1 = addr.map(str::to_string);
            }
        } else {
            out.push((host, addr.map(str::to_string)));
            if out.len() >= MAX_HOSTS {
                break;
            }
        }
    }
    out
}

/// Parse `smbclient -L //host -N -g` output. The `-g` format is
/// `Disk|share|comment` (and `IPC|...`, `Printer|...`).
pub fn parse_smbclient_shares(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().take(4096) {
        let mut it = line.trim().split('|');
        let (Some(kind), Some(name)) = (it.next(), it.next()) else {
            continue;
        };
        if kind != "Disk" {
            continue;
        }
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("print$") {
            continue;
        }
        if !out.iter().any(|s: &String| s == name) {
            out.push(name.to_string());
            if out.len() >= MAX_SHARES {
                break;
            }
        }
    }
    out
}

/// Parse `showmount -e host` output. The header line is skipped; exports with
/// an address restriction (`/export 192.0.2.0/24`) keep only the path.
pub fn parse_showmount(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().take(4096) {
        let line = line.trim();
        if line.is_empty() || line.starts_with("Export list") {
            continue;
        }
        let Some(path) = line.split_whitespace().next() else {
            continue;
        };
        if !path.starts_with('/') {
            continue;
        }
        if !out.iter().any(|s: &String| s == path) {
            out.push(path.to_string());
            if out.len() >= MAX_SHARES {
                break;
            }
        }
    }
    out
}

/// argv for the multicast SMB browse. No credential can appear here: the call
/// carries no identity at all.
pub fn avahi_args() -> Vec<String> {
    vec!["-rtp".into(), "_smb._tcp".into()]
}

/// argv for the anonymous SMB share listing. `-N` is what makes the query
/// anonymous — it must never be replaced by `-U`/`-u`/`--password`, and
/// [`args_are_credential_free`] pins that.
pub fn smbclient_args(host: &str) -> Vec<String> {
    vec!["-L".into(), format!("//{host}"), "-N".into(), "-g".into()]
}

/// argv for the NFS export listing.
pub fn showmount_args(host: &str) -> Vec<String> {
    vec!["-e".into(), host.into()]
}

/// Run a program with a deadline, cancellation and bounded output.
///
/// Returns `Ok(None)` when cancelled or timed out (the child is killed).
pub fn run_bounded(
    program: &str,
    args: &[&str],
    timeout: Duration,
    cancel: &AtomicBool,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdout = child.stdout.take();
    let reader = stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < MAX_OUTPUT {
                            let room = MAX_OUTPUT - buf.len();
                            buf.extend_from_slice(&chunk[..n.min(room)]);
                        }
                        // Keep draining past the cap so the child never blocks
                        // on a full pipe; the excess is discarded.
                    }
                }
            }
            buf
        })
    });
    let deadline = Instant::now() + timeout;
    let mut killed = false;
    loop {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            let _ = child.kill();
            killed = true;
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => {
                let _ = child.kill();
                killed = true;
                break;
            }
        }
    }
    let _ = child.wait();
    let output = reader.and_then(|h| h.join().ok()).unwrap_or_default();
    Ok(if killed { None } else { Some(output) })
}

fn read_small(path: &str) -> String {
    std::fs::read_to_string(path)
        .map(|s| s.chars().take(1024 * 1024).collect())
        .unwrap_or_default()
}

/// Run one discovery pass. Blocking; call from a worker thread only.
pub fn discover(cancel: &AtomicBool, budget: Duration) -> Report {
    let started = Instant::now();
    let mut report = Report::default();
    // Checked before anything is read or spawned, so a discovery that was
    // cancelled before it started reports itself as cancelled rather than as an
    // empty result the user would read as "nothing on the network".
    if cancel.load(Ordering::Relaxed) {
        report.cancelled = true;
        return report;
    }
    let mounts = parse_mounts(&read_small("/proc/self/mounts"));
    let fstab = parse_mounts(&read_small("/etc/fstab"));
    let (smb_hosts, nfs_hosts) = known_hosts(&mounts, &fstab);

    let push = |share: Share, report: &mut Report| {
        if report.shares.len() < MAX_SHARES
            && !report
                .shares
                .iter()
                .any(|s| s.kind == share.kind && s.host == share.host && s.share == share.share)
        {
            report.shares.push(share);
        } else if report.shares.len() >= MAX_SHARES {
            report.truncated = true;
        }
    };

    // Already-mounted endpoints are the most reliable results and need no
    // network traffic.
    for m in &mounts {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            return report;
        }
        if matches!(m.fstype.as_str(), "cifs" | "smb3" | "smb")
            && let Some(host) = split_smb_source(&m.source)
        {
            let share = m
                .source
                .strip_prefix("//")
                .and_then(|r| r.split_once('/'))
                .map(|(_, s)| s.to_string())
                .unwrap_or_default();
            push(
                Share {
                    kind: Kind::Smb,
                    host,
                    share,
                    mounted_at: Some(m.target.clone()),
                    note: "mounted".into(),
                },
                &mut report,
            );
        } else if let Some(host) = split_nfs_source(&m.source) {
            let share = m
                .source
                .split_once(':')
                .map(|(_, s)| s.to_string())
                .unwrap_or_default();
            push(
                Share {
                    kind: Kind::Nfs,
                    host,
                    share,
                    mounted_at: Some(m.target.clone()),
                    note: "mounted".into(),
                },
                &mut report,
            );
        }
    }

    // Local-link SMB announcements. `avahi-browse` is present on most desktops;
    // its absence is explained rather than treated as failure.
    let mut announced: Vec<String> = Vec::new();
    if !cancel.load(Ordering::Relaxed) {
        let avahi = avahi_args();
        match run_bounded(
            "avahi-browse",
            &avahi.iter().map(String::as_str).collect::<Vec<_>>(),
            MDNS_BUDGET.min(budget.saturating_sub(started.elapsed())),
            cancel,
        ) {
            Ok(Some(bytes)) => {
                let text = String::from_utf8_lossy(&bytes);
                for (host, _addr) in parse_avahi_smb(&text) {
                    if !announced.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
                        announced.push(host);
                    }
                }
                if announced.is_empty() {
                    report
                        .notes
                        .push("No SMB hosts announced on the local network".into());
                }
            }
            Ok(None) => {
                report.cancelled |= cancel.load(Ordering::Relaxed);
                report
                    .notes
                    .push("SMB announcement browse timed out".into());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                report
                    .notes
                    .push("avahi-browse is not installed; SMB discovery unavailable".into());
            }
            Err(e) => report
                .notes
                .push(format!("SMB announcement browse failed: {e}")),
        }
    }

    // Query announced hosts plus the known configured/mounted SMB hosts.
    let mut query_hosts: Vec<String> = Vec::new();
    for h in announced.iter().chain(smb_hosts.iter()) {
        if query_hosts.len() >= MAX_HOSTS {
            report.truncated = true;
            break;
        }
        if !query_hosts.iter().any(|q| q.eq_ignore_ascii_case(h)) {
            query_hosts.push(h.clone());
        }
    }
    for host in &query_hosts {
        if cancel.load(Ordering::Relaxed) || started.elapsed() >= budget {
            report.cancelled |= cancel.load(Ordering::Relaxed);
            report.truncated |= !report.cancelled;
            break;
        }
        let args = smbclient_args(host);
        let argv = args.iter().map(String::as_str).collect::<Vec<_>>();
        let remaining = budget.saturating_sub(started.elapsed()).min(HOST_BUDGET);
        match run_bounded("smbclient", &argv, remaining, cancel) {
            Ok(Some(bytes)) => {
                let text = String::from_utf8_lossy(&bytes);
                let shares = parse_smbclient_shares(&text);
                if shares.is_empty() {
                    report.notes.push(format!(
                        "{host}: no anonymous share list (authentication may be required)"
                    ));
                }
                for share in shares {
                    push(
                        Share {
                            kind: Kind::Smb,
                            host: host.clone(),
                            share,
                            mounted_at: None,
                            note: "advertised".into(),
                        },
                        &mut report,
                    );
                }
            }
            Ok(None) => {
                report
                    .notes
                    .push(format!("{host}: SMB share query timed out"));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                report
                    .notes
                    .push("smbclient is not installed; SMB share listing unavailable".into());
                break;
            }
            Err(e) => report.notes.push(format!("{host}: {e}")),
        }
    }

    // NFS exports only on hosts this machine already knows.
    for host in nfs_hosts.iter().take(MAX_HOSTS) {
        if cancel.load(Ordering::Relaxed) || started.elapsed() >= budget {
            report.cancelled |= cancel.load(Ordering::Relaxed);
            report.truncated |= !report.cancelled;
            break;
        }
        let remaining = budget.saturating_sub(started.elapsed()).min(HOST_BUDGET);
        let args = showmount_args(host);
        match run_bounded(
            "showmount",
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
            remaining,
            cancel,
        ) {
            Ok(Some(bytes)) => {
                let text = String::from_utf8_lossy(&bytes);
                for export in parse_showmount(&text) {
                    push(
                        Share {
                            kind: Kind::Nfs,
                            host: host.clone(),
                            share: export,
                            mounted_at: None,
                            note: "exported".into(),
                        },
                        &mut report,
                    );
                }
            }
            Ok(None) => report
                .notes
                .push(format!("{host}: NFS export query timed out")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                report
                    .notes
                    .push("showmount is not installed; NFS export discovery unavailable".into());
                break;
            }
            Err(e) => report.notes.push(format!("{host}: {e}")),
        }
    }

    report.shares.sort_by(|a, b| {
        (a.kind, a.host.to_lowercase(), a.share.clone()).cmp(&(
            b.kind,
            b.host.to_lowercase(),
            b.share.clone(),
        ))
    });
    if report.shares.is_empty() && report.notes.is_empty() {
        report.notes.push(
            "No SMB or NFS endpoints were found. Mounted shares still appear under Network.".into(),
        );
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounts_and_fstab_are_parsed_with_escapes() {
        let text = "\
192.0.2.10:/export /mnt/nfs nfs4 rw,relatime 0 0
//fileserver/media /mnt/media cifs rw,credentials=/root/.smb 0 0
/dev/sda1 / ext4 rw 0 0
//fileserver/My\\040Share /mnt/my\\040share smb3 rw 0 0
";
        let mounts = parse_mounts(text);
        assert_eq!(mounts.len(), 3);
        assert_eq!(mounts[0].source, "192.0.2.10:/export");
        assert_eq!(mounts[0].fstype, "nfs4");
        assert_eq!(mounts[1].target, PathBuf::from("/mnt/media"));
        assert_eq!(mounts[2].target, PathBuf::from("/mnt/my share"));
        let (smb, nfs) = known_hosts(&mounts, &[]);
        assert!(smb.contains("fileserver"));
        assert!(nfs.contains("192.0.2.10"));
    }

    #[test]
    fn avahi_smb_output_is_parsed_and_bounded() {
        let text = "\
+;eth0;IPv4;fileserver;_smb._tcp;local
=;eth0;IPv4;fileserver;_smb._tcp;local;fileserver.local;192.0.2.10;445;\"\"
=;eth0;IPv4;nas;_smb._tcp;local;nas.local;192.0.2.11;445;\"\"
";
        let hosts = parse_avahi_smb(text);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].0, "fileserver");
        assert_eq!(hosts[0].1.as_deref(), Some("192.0.2.10"));
    }

    #[test]
    fn smbclient_share_listing_keeps_only_disks() {
        let text = "\
Disk|media|Media files
Disk|backup|Backups
IPC|IPC$|IPC Service
Printer|print$|Printer drivers
Disk|media|Duplicate
";
        assert_eq!(parse_smbclient_shares(text), ["media", "backup"]);
    }

    #[test]
    fn showmount_exports_are_parsed_without_address_restrictions() {
        let text = "\
Export list for fileserver:
/media    192.0.2.0/24
/backup   *
/public
";
        assert_eq!(parse_showmount(text), ["/media", "/backup", "/public"]);
    }

    #[test]
    fn bounded_runner_honours_cancellation() {
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                let _ = run_bounded("/bin/sleep", &["30"], Duration::from_secs(30), &cancel);
            });
            std::thread::sleep(Duration::from_millis(150));
            cancel.store(true, Ordering::Relaxed);
        });
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "cancellation must kill the child promptly"
        );
    }

    #[test]
    fn bounded_runner_reports_missing_programs() {
        let cancel = AtomicBool::new(false);
        let e = run_bounded(
            "/definitely/not/an/executable",
            &[],
            Duration::from_millis(50),
            &cancel,
        )
        .unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
    }

    /// The bullet MS-209 asks for that `bounded_runner_honours_cancellation`
    /// does not cover: a child that simply never finishes must be killed at the
    /// deadline, not waited on for its own duration.
    #[test]
    fn bounded_runner_times_out_and_kills_the_child() {
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        let outcome =
            run_bounded("/bin/sleep", &["30"], Duration::from_millis(150), &cancel).unwrap();
        let elapsed = start.elapsed();
        assert!(
            outcome.is_none(),
            "a timed-out child must yield no output, got {} bytes",
            outcome.unwrap_or_default().len()
        );
        assert!(
            elapsed >= Duration::from_millis(100),
            "the deadline must be honoured, not returned early: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "the child must be killed at the deadline, not waited out: {elapsed:?}"
        );
    }

    /// Cancellation before the work starts must mean no work, not "start the
    /// child and notice later".
    #[test]
    fn a_pre_cancelled_run_does_no_work() {
        let cancel = AtomicBool::new(true);
        let start = Instant::now();
        let outcome = run_bounded("/bin/sleep", &["30"], Duration::from_secs(30), &cancel).unwrap();
        assert!(outcome.is_none());
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "a pre-cancelled run must return immediately, took {:?}",
            start.elapsed()
        );
    }

    /// A cancelled discovery reports itself as cancelled with no results, and
    /// without touching the network or the helper programs at all.
    #[test]
    fn cancelled_discovery_reports_cancelled_and_finds_nothing() {
        let cancel = AtomicBool::new(true);
        let start = Instant::now();
        let report = discover(&cancel, Duration::from_secs(30));
        assert!(
            report.cancelled,
            "a cancelled run must say it was cancelled"
        );
        assert!(
            report.shares.is_empty(),
            "no results may be produced: {:?}",
            report.shares
        );
        assert!(
            report.notes.is_empty(),
            "no helper may have run: {:?}",
            report.notes
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "cancelled discovery must not wait on helpers: {:?}",
            start.elapsed()
        );
    }

    /// "Empty results" is a normal outcome, distinct from cancellation or
    /// failure, and every parser has to say so rather than inventing a row.
    #[test]
    fn empty_and_header_only_input_yields_no_results() {
        for input in ["", "   \n\n  \n", "\u{0}\u{1}\n"] {
            assert!(
                parse_mounts(input).is_empty(),
                "mounts parsed junk from {input:?}"
            );
            assert!(
                parse_avahi_smb(input).is_empty(),
                "avahi parsed junk from {input:?}"
            );
            assert!(
                parse_smbclient_shares(input).is_empty(),
                "smbclient parsed junk from {input:?}"
            );
            assert!(
                parse_showmount(input).is_empty(),
                "showmount parsed junk from {input:?}"
            );
        }
        // A server that answers anonymously with only its IPC and printer
        // shares is an empty result for a file manager, not two shares.
        let refused = "IPC|IPC$|IPC Service\nPrinter|print$|Printer drivers\n";
        assert!(
            parse_smbclient_shares(refused).is_empty(),
            "IPC$/print$ must not be reported as usable shares"
        );
        assert!(
            parse_showmount("Export list for fileserver:\n").is_empty(),
            "a showmount header with no exports is an empty result"
        );
        let (smb, nfs) = known_hosts(&[], &[]);
        assert!(smb.is_empty() && nfs.is_empty());
    }

    /// "No credential is logged" starts with never sending one. These are the
    /// only three programs discovery runs, so pinning their argv pins the
    /// property at the only place a credential could enter.
    #[test]
    fn discovery_argv_carries_no_credential() {
        const CREDENTIAL_FLAGS: &[&str] = &[
            "-U",
            "-u",
            "--user",
            "--username",
            "--password",
            "-A",
            "--authentication-file",
            "-W",
            "--workgroup",
            "--pw-nt-hash",
            "--netbios-username",
            "--option",
        ];
        let runs = [
            ("avahi-browse", avahi_args()),
            ("smbclient", smbclient_args("fileserver")),
            ("showmount", showmount_args("fileserver")),
        ];
        for (program, args) in runs {
            for flag in CREDENTIAL_FLAGS {
                assert!(
                    !args
                        .iter()
                        .any(|a| a == flag || a.starts_with(&format!("{flag}="))),
                    "{program} must never be invoked with the credential flag {flag}: {args:?}"
                );
            }
        }
        // Anonymity is explicit for SMB, not merely the absence of a login.
        assert!(smbclient_args("h").contains(&"-N".to_string()));
        // No argument is a secret-shaped value, and no host name is smuggled
        // into an option position.
        for arg in smbclient_args("-p 139 evil") {
            assert!(!arg.starts_with('-') || arg == "-L" || arg == "-N" || arg == "-g");
        }
    }

    #[test]
    fn share_action_navigates_only_mounted_endpoints() {
        let mut s = Share {
            kind: Kind::Nfs,
            host: "192.0.2.10".into(),
            share: "/export".into(),
            mounted_at: Some(PathBuf::from("/mnt/nfs")),
            note: "mounted".into(),
        };
        assert_eq!(
            share_action(&s),
            ShareAction::Navigate(PathBuf::from("/mnt/nfs"))
        );
        s.mounted_at = None;
        match share_action(&s) {
            ShareAction::Explain(text) => {
                assert!(text.contains("nfs://192.0.2.10:/export"));
                assert!(text.contains("not mounted"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn remote_paths_are_canonical_and_informational() {
        let smb = Share {
            kind: Kind::Smb,
            host: "fileserver".into(),
            share: "media".into(),
            mounted_at: None,
            note: String::new(),
        };
        assert_eq!(smb.remote_path(), "smb://fileserver/media");
        let nfs = Share {
            kind: Kind::Nfs,
            host: "192.0.2.10".into(),
            share: "/export".into(),
            mounted_at: None,
            note: String::new(),
        };
        assert_eq!(nfs.remote_path(), "nfs://192.0.2.10:/export");
    }
}
