//! Build-time guards for release identity and generated About metadata.
//!
//! This script never invokes Cargo. It only reads `Cargo.lock` and the already
//! generated Rust module, rejects stale dependency metadata, and exports the
//! build revision/target that the About dialog's Copy Info report uses.

use std::path::Path;
use std::process::Command;

const GENERATED: &str = "crates/millscale-gui/src/about/deps_generated.rs";

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn const_str<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("pub const {name}: &str = \"");
    let start = source.find(&needle)? + needle.len();
    let end = source[start..].find('"')? + start;
    Some(&source[start..end])
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed={GENERATED}");
    println!("cargo:rerun-if-env-changed=MILLSCALE_BUILD_REVISION");
    if Path::new(".git/HEAD").exists() {
        println!("cargo:rerun-if-changed=.git/HEAD");
    }

    let lock = std::fs::read("Cargo.lock").expect("read Cargo.lock");
    let digest = format!("{:016x}", fnv1a64(&lock));
    let generated = std::fs::read_to_string(GENERATED).unwrap_or_else(|e| {
        panic!(
            "About dependency metadata is missing ({e}); run \
             scripts/generate-about-deps.sh"
        )
    });
    let embedded =
        const_str(&generated, "LOCK_DIGEST").expect("generated About metadata has no LOCK_DIGEST");
    assert_eq!(
        embedded, digest,
        "About dependency metadata is stale: Cargo.lock changed. \
         Run scripts/generate-about-deps.sh and commit the result."
    );

    let package_version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let embedded_version = const_str(&generated, "ROOT_VERSION")
        .expect("generated About metadata has no ROOT_VERSION");
    assert_eq!(
        embedded_version, package_version,
        "About dependency metadata was generated for Millscale {embedded_version}, \
         but this package is {package_version}; run scripts/generate-about-deps.sh"
    );

    let target = std::env::var("TARGET").expect("TARGET");
    assert!(
        generated.contains("pub const TARGETS:") && generated.contains(&format!("\"{target}\"")),
        "About dependency metadata does not cover build target {target}; \
         run scripts/generate-about-deps.sh with that target"
    );
    println!("cargo:rustc-env=MILLSCALE_BUILD_TARGET={target}");

    let revision = std::env::var("MILLSCALE_BUILD_REVISION")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            let commit = Command::new("git")
                .args(["rev-parse", "--short=12", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())?;
            // A local build from a modified tree must not claim the clean commit.
            let dirty = Command::new("git")
                .args(["status", "--porcelain", "--untracked-files=no"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .is_some_and(|o| !o.stdout.is_empty());
            Some(if dirty {
                format!("{commit}-dirty")
            } else {
                commit
            })
        })
        .unwrap_or_else(|| "unknown".to_string());
    let revision: String = revision
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(40)
        .collect();
    let revision = if revision.is_empty() {
        "unknown".to_string()
    } else {
        revision
    };
    println!("cargo:rustc-env=MILLSCALE_BUILD_REVISION={revision}");
}
