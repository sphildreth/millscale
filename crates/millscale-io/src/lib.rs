//! MillScale I/O engine.
//!
//! The rules this crate exists to enforce:
//!
//! 1. Enumeration never allocates per entry. One arena, one `Vec`, reused buffer.
//! 2. Enumeration never calls `statx`. `getdents64` already told us the name and
//!    the type; that is enough for a first paint.
//! 3. Metadata is fetched lazily, in viewport order, off the UI thread.
//! 4. Copies try to share extents before they try to move bytes.
//! 5. Same-device moves are `renameat2`, i.e. O(1). Always.

pub mod copy;
pub mod dirent;
pub mod fidelity;
pub mod statx;
pub mod walk;

pub use dirent::{Ent, NameTable};

// Re-exported so the engine's modules and its users share one vocabulary for
// the kernel ABI, and so `millscale-io` can be consumed without also naming
// `millscale-sys` in the caller's Cargo.toml.
pub use millscale_sys::consts::*;
pub use millscale_sys::stat::{Statx as StatxInfo, StatxTimestamp};
pub use millscale_sys::{Errno, Statx, SysResult, consts, fs, raw, stat};
