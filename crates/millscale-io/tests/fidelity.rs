//! F-A10 acceptance tests: a copy must reproduce the file, not just its bytes.
//!
//! Every fixture lives in a disposable directory under the process temp
//! directory and is removed at the end of the test. No real user data is read
//! or written.

use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use millscale_io::consts::{AT_FDCWD, AT_SYMLINK_NOFOLLOW, STATX_BASIC_STATS};
use millscale_io::fidelity::{
    self, CopyPolicy, MetadataReport, apply_with_xattrs, copy_contents, get_xattr, link_existing,
    link_key, set_xattr, stat_path, xattr_allowed,
};
use millscale_io::{Errno, fs as kfs};

static SEQ: AtomicU32 = AtomicU32::new(0);

fn fixture(name: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("ms-fid-{}-{n}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn cleanup(p: &Path) {
    let _ = fs::remove_dir_all(p);
}

fn write_file(p: &Path, bytes: &[u8]) {
    let mut f = File::create(p).unwrap();
    f.write_all(bytes).unwrap();
    f.sync_all().unwrap();
}

/// Copy `src` to `dst` exactly as the file-operation engine does: bytes with
/// the sparse/reflink ladder, then the metadata policy.
fn faithful_copy(src: &Path, dst: &Path, policy: &CopyPolicy) -> MetadataReport {
    let meta = stat_path(src).unwrap();
    let input = File::open(src).unwrap();
    let output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dst)
        .unwrap();
    copy_contents(&input, &output, meta.stx_size).unwrap();
    output.sync_all().unwrap();
    drop(output);
    drop(input);
    apply_with_xattrs(src, dst, &meta, policy).unwrap()
}

/// version 2 ACL blob: `u32 version`, then `(u16 tag, u16 perm, u32 id)`.
fn acl_blob(entries: &[(u16, u16, u32)]) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + entries.len() * 8);
    v.extend_from_slice(&2u32.to_le_bytes());
    for (tag, perm, id) in entries {
        v.extend_from_slice(&tag.to_le_bytes());
        v.extend_from_slice(&perm.to_le_bytes());
        v.extend_from_slice(&id.to_le_bytes());
    }
    v
}

const ACL_USER_OBJ: u16 = 0x01;
const ACL_USER: u16 = 0x02;
const ACL_GROUP_OBJ: u16 = 0x04;
const ACL_MASK: u16 = 0x10;
const ACL_OTHER: u16 = 0x20;

#[test]
fn user_xattrs_survive_a_copy() {
    let root = fixture("xattr");
    let src = root.join("src");
    let dst = root.join("dst");
    write_file(&src, b"payload");
    set_xattr(&src, b"user.millscale.test", b"value-42").unwrap();

    let report = faithful_copy(&src, &dst, &CopyPolicy::unprivileged());
    assert!(report.xattrs_copied >= 1, "{report:?}");
    assert_eq!(
        get_xattr(&dst, b"user.millscale.test").unwrap(),
        b"value-42"
    );
    assert_eq!(fs::read(&dst).unwrap(), b"payload");
    cleanup(&root);
}

fn single_uid_user_namespace() -> bool {
    let Ok(map) = fs::read_to_string("/proc/self/uid_map") else {
        return false;
    };
    let mut lines = map.lines().filter(|l| !l.trim().is_empty());
    let Some(first) = lines.next() else {
        return false;
    };
    if lines.next().is_some() {
        return false;
    }
    first
        .split_whitespace()
        .nth(2)
        .and_then(|n| n.parse::<u64>().ok())
        == Some(1)
}

#[test]
fn posix_acl_survives_a_copy_when_supported() {
    let root = fixture("acl");
    let src = root.join("src");
    let dst = root.join("dst");
    write_file(&src, b"acl");
    let euid = fs::metadata(&src).unwrap().uid();
    let blob = acl_blob(&[
        (ACL_USER_OBJ, 6, u32::MAX),
        (ACL_USER, 4, euid),
        (ACL_GROUP_OBJ, 4, u32::MAX),
        (ACL_MASK, 4, u32::MAX),
        (ACL_OTHER, 0, u32::MAX),
    ]);
    if let Err(e) = set_xattr(&src, b"system.posix_acl_access", &blob) {
        let allowed_skip = matches!(
            e.raw_os_error(),
            Some(Errno::EOPNOTSUPP | Errno::ENOSYS | Errno::EPERM)
        ) || (e.raw_os_error() == Some(Errno::EINVAL)
            && single_uid_user_namespace());
        assert!(allowed_skip, "unexpected ACL setup failure: {e}");
        eprintln!(
            "skipping ACL test: filesystem or user namespace disallows POSIX ACL setup ({e})"
        );
        cleanup(&root);
        return;
    }
    let report = faithful_copy(&src, &dst, &CopyPolicy::unprivileged());
    assert_eq!(report.acls_copied, 1, "{report:?}");
    assert_eq!(
        get_xattr(&dst, b"system.posix_acl_access").unwrap(),
        blob,
        "ACL bytes must be reproduced exactly"
    );
    cleanup(&root);
}

#[test]
fn default_directory_acl_survives_a_copy() {
    let root = fixture("defacl");
    let src = root.join("src");
    let dst = root.join("dst");
    fs::create_dir(&src).unwrap();
    let blob = acl_blob(&[
        (ACL_USER_OBJ, 7, u32::MAX),
        (ACL_GROUP_OBJ, 5, u32::MAX),
        (ACL_OTHER, 5, u32::MAX),
    ]);
    if set_xattr(&src, b"system.posix_acl_default", &blob).is_err() {
        eprintln!("skipping default-ACL test: unsupported filesystem");
        cleanup(&root);
        return;
    }
    fs::create_dir(&dst).unwrap();
    let meta = stat_path(&src).unwrap();
    let report = apply_with_xattrs(&src, &dst, &meta, &CopyPolicy::unprivileged()).unwrap();
    assert_eq!(
        get_xattr(&dst, b"system.posix_acl_default").unwrap(),
        blob,
        "{report:?}"
    );
    cleanup(&root);
}

#[test]
fn security_sensitive_attributes_are_never_copied() {
    let p = CopyPolicy::unprivileged();
    // The rules are explicit and independent of anything the kernel lets this
    // process write, so they are testable without root.
    assert!(xattr_allowed(b"user.preview", &p));
    assert!(xattr_allowed(b"system.posix_acl_access", &p));
    assert!(xattr_allowed(b"system.posix_acl_default", &p));
    assert!(!xattr_allowed(b"security.selinux", &p));
    assert!(!xattr_allowed(b"security.capability", &p));
    assert!(!xattr_allowed(b"trusted.overlay.origin", &p));
    assert!(!xattr_allowed(b"system.unknown", &p));
    assert!(!xattr_allowed(
        b"user.preview",
        &CopyPolicy { xattrs: false, ..p }
    ));
}

#[test]
fn mode_and_nanosecond_timestamps_survive_a_copy() {
    let root = fixture("times");
    let src = root.join("src");
    let dst = root.join("dst");
    write_file(&src, b"times");
    fs::set_permissions(&src, fs::Permissions::from_mode(0o751)).unwrap();
    let atime = kfs::Timespec {
        tv_sec: 1_700_000_000,
        tv_nsec: 123_456_789,
    };
    let mtime = kfs::Timespec {
        tv_sec: 1_700_000_001,
        tv_nsec: 987_654_321,
    };
    let c = std::ffi::CString::new(src.as_os_str().as_encoded_bytes()).unwrap();
    unsafe {
        kfs::utimensat(
            AT_FDCWD,
            c.as_ptr() as *const u8,
            &[atime, mtime],
            AT_SYMLINK_NOFOLLOW,
        )
        .unwrap();
    }
    let before = stat_path(&src).unwrap();

    let report = faithful_copy(&src, &dst, &CopyPolicy::unprivileged());
    assert!(report.mode_preserved);
    assert!(report.timestamps_preserved);
    let after = stat_path(&dst).unwrap();
    assert_eq!(after.stx_mode & 0o7777, 0o751);
    assert_eq!(after.stx_atime.tv_sec, before.stx_atime.tv_sec);
    assert_eq!(after.stx_atime.tv_nsec, before.stx_atime.tv_nsec);
    assert_eq!(after.stx_mtime.tv_sec, before.stx_mtime.tv_sec);
    assert_eq!(after.stx_mtime.tv_nsec, before.stx_mtime.tv_nsec);
    // Our own uid cannot be "manufactured"; it is already ours, so the copy
    // preserves it without privilege.
    assert_eq!(after.stx_uid, before.stx_uid);
    assert_eq!(after.stx_gid, before.stx_gid);
    cleanup(&root);
}

#[test]
fn setuid_is_stripped_unless_privileged() {
    let root = fixture("setuid");
    let src = root.join("src");
    let plain = root.join("plain");
    let privileged = root.join("privileged");
    write_file(&src, b"#!/bin/sh\ntrue\n");
    // The owner may set setuid on its own file regardless of privilege.
    fs::set_permissions(&src, fs::Permissions::from_mode(0o4755)).unwrap();
    assert_eq!(
        fs::symlink_metadata(&src).unwrap().permissions().mode() & 0o4000,
        0o4000
    );

    faithful_copy(&src, &plain, &CopyPolicy::unprivileged());
    assert_eq!(
        fs::symlink_metadata(&plain).unwrap().permissions().mode() & 0o6000,
        0,
        "unprivileged copies must not manufacture setuid/setgid files"
    );

    let mut p = CopyPolicy::unprivileged();
    p.privileged = true;
    faithful_copy(&src, &privileged, &p);
    assert_eq!(
        fs::symlink_metadata(&privileged)
            .unwrap()
            .permissions()
            .mode()
            & 0o6000,
        0o4000,
        "a privileged copy preserves the mode exactly"
    );
    cleanup(&root);
}

#[test]
fn hardlink_identity_can_be_reproduced_within_one_plan() {
    let root = fixture("hardlink");
    let a = root.join("a");
    let b = root.join("b");
    let a2 = root.join("a2");
    let b2 = root.join("b2");
    write_file(&a, b"one inode");
    fs::hard_link(&a, &b).unwrap();

    let ma = stat_path(&a).unwrap();
    let mb = stat_path(&b).unwrap();
    assert_eq!(ma.stx_nlink, 2);
    let key = link_key(&ma).expect("two links must have a link key");
    assert_eq!(key, link_key(&mb).unwrap());

    faithful_copy(&a, &a2, &CopyPolicy::unprivileged());
    link_existing(&a2, &b2).unwrap();
    let sa = fs::symlink_metadata(&a2).unwrap();
    let sb = fs::symlink_metadata(&b2).unwrap();
    assert_eq!(sa.ino(), sb.ino(), "hard links must share an inode");
    assert_eq!(sa.nlink(), 2);
    assert_eq!(fs::read(&b2).unwrap(), b"one inode");
    cleanup(&root);
}

#[test]
fn single_link_files_have_no_link_key() {
    let root = fixture("singlelink");
    let f = root.join("f");
    write_file(&f, b"x");
    assert!(link_key(&stat_path(&f).unwrap()).is_none());
    cleanup(&root);
}

#[test]
fn sparse_files_stay_sparse_after_copy() {
    let root = fixture("sparse");
    let src = root.join("sparse.img");
    let dst = root.join("copy.img");
    let size = 8 * 1024 * 1024u64;
    {
        let mut f = File::create(&src).unwrap();
        f.write_all(&[0xAA; 4096]).unwrap();
        f.seek(SeekFrom::Start(size - 4096)).unwrap();
        f.write_all(&[0xBB; 4096]).unwrap();
        f.sync_all().unwrap();
    }
    let meta = stat_path(&src).unwrap();
    assert_eq!(meta.stx_size, size);
    assert!(
        meta.stx_blocks * 512 < size / 2,
        "fixture must itself be sparse (blocks={})",
        meta.stx_blocks
    );

    let report = faithful_copy(&src, &dst, &CopyPolicy::unprivileged());
    let copy = stat_path(&dst).unwrap();
    assert_eq!(copy.stx_size, size);
    assert!(
        copy.stx_blocks * 512 < size / 2,
        "copy must not densify holes (method report: {report:?}, blocks={})",
        copy.stx_blocks
    );
    // Holes read as zeroes and the data extents are intact.
    let data = fs::read(&dst).unwrap();
    assert_eq!(data.len() as u64, size);
    assert_eq!(&data[..4096], &[0xAA; 4096]);
    assert_eq!(&data[4096..8192], &[0u8; 4096]);
    assert_eq!(&data[data.len() - 4096..], &[0xBB; 4096]);
    cleanup(&root);
}

#[test]
fn symlink_text_and_link_timestamps_survive() {
    let root = fixture("symlink");
    let target = root.join("target");
    write_file(&target, b"target bytes");
    let link = root.join("link");
    symlink("target", &link).unwrap();
    let when = kfs::Timespec {
        tv_sec: 1_600_000_000,
        tv_nsec: 42,
    };
    let c = std::ffi::CString::new(link.as_os_str().as_encoded_bytes()).unwrap();
    unsafe {
        kfs::utimensat(
            AT_FDCWD,
            c.as_ptr() as *const u8,
            &[when, when],
            AT_SYMLINK_NOFOLLOW,
        )
        .unwrap();
    }
    let before = stat_path(&link).unwrap();
    assert!(before.is_symlink());

    let copy = root.join("link-copy");
    let text = fs::read_link(&link).unwrap();
    symlink(&text, &copy).unwrap();
    let report = fidelity::apply_metadata(&copy, &before, &CopyPolicy::unprivileged()).unwrap();
    assert!(report.timestamps_preserved);
    let after = stat_path(&copy).unwrap();
    assert!(after.is_symlink());
    assert_eq!(
        fs::read_link(&copy).unwrap(),
        std::path::PathBuf::from("target")
    );
    assert_eq!(after.stx_mtime.tv_sec, before.stx_mtime.tv_sec);
    assert_eq!(after.stx_mtime.tv_nsec, before.stx_mtime.tv_nsec);
    // The target was never opened or modified by the link copy.
    assert_eq!(fs::read(&target).unwrap(), b"target bytes");
    cleanup(&root);
}

#[test]
fn repeated_metadata_application_is_idempotent() {
    let root = fixture("idempotent");
    let src = root.join("src");
    let dst = root.join("dst");
    write_file(&src, b"x");
    set_xattr(&src, b"user.k", b"v").unwrap();
    let meta = stat_path(&src).unwrap();
    write_file(&dst, b"x");
    apply_with_xattrs(&src, &dst, &meta, &CopyPolicy::unprivileged()).unwrap();
    let first = fs::symlink_metadata(&dst).unwrap();
    apply_with_xattrs(&src, &dst, &meta, &CopyPolicy::unprivileged()).unwrap();
    let second = fs::symlink_metadata(&dst).unwrap();
    assert_eq!(first.mode(), second.mode());
    assert_eq!(first.mtime(), second.mtime());
    assert_eq!(first.mtime_nsec(), second.mtime_nsec());
    assert_eq!(get_xattr(&dst, b"user.k").unwrap(), b"v");
    cleanup(&root);
}

#[test]
fn statx_flags_match_lstat_not_stat() {
    let root = fixture("lstat");
    let target = root.join("target");
    write_file(&target, b"t");
    let link = root.join("link");
    symlink(&target, &link).unwrap();
    let meta = stat_path(&link).unwrap();
    assert!(meta.is_symlink(), "must not follow the final link");
    cleanup(&root);
}

#[test]
fn statx_mask_is_the_documented_basic_set() {
    // Guards against a typo in STATX_BASIC_STATS reaching the kernel.
    let root = fixture("mask");
    let f = root.join("f");
    write_file(&f, b"m");
    let c = std::ffi::CString::new(f.as_os_str().as_encoded_bytes()).unwrap();
    let meta = unsafe {
        kfs::statx(
            AT_FDCWD,
            c.as_ptr() as *const u8,
            AT_SYMLINK_NOFOLLOW,
            STATX_BASIC_STATS,
        )
        .unwrap()
    };
    assert_eq!(meta.stx_size, 1);
    cleanup(&root);
}
