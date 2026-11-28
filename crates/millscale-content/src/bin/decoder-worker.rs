//! Dedicated decoder worker binary.
//!
//! The content engine prefers this sibling executable when it is available and
//! falls back to re-executing the main binary with `--decoder-worker`, so both
//! `cargo run --release` and an installed package work. The process is entirely
//! Millscale-owned; it is never an external thumbnailer or system helper.

fn main() {
    millscale_content::worker::run_worker_stdio();
}
