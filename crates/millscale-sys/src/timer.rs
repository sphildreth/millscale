//! Cycle-accurate timing.
//!
//! `clock_gettime` costs ~20–30 ns through the vDSO, which is larger than the
//! operations we care about at the bottom of the table. So the harness reads the
//! TSC instead (~10 ns, 1 cycle) and converts ticks to nanoseconds using a
//! calibration against `CLOCK_MONOTONIC_RAW`.
//!
//! Your CPU has `constant_tsc` and `nonstop_tsc`, so the counter is invariant
//! across frequency changes — which matters, because this box currently runs the
//! `powersave` governor.

use core::arch::asm;

/// Serialising TSC read. `rdtscp` waits for all prior instructions to retire,
/// which is what you want around a measured region.
#[inline(always)]
pub fn rdtscp() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        asm!(
            "rdtscp",
            out("eax") lo,
            out("edx") hi,
            out("ecx") _,   // AUX / TSC_AUX, clobbered
            options(nostack, preserves_flags),
        );
    }
    ((hi as u64) << 32) | lo as u64
}

/// Cheaper read, but can be reordered. Only for approximating inside a loop.
#[inline(always)]
pub fn rdtsc() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        asm!(
            "rdtsc",
            out("eax") lo,
            out("edx") hi,
            options(nostack, preserves_flags),
        );
    }
    ((hi as u64) << 32) | lo as u64
}

/// A calibrated cycle→nanosecond converter.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// TSC ticks per second.
    pub tsc_hz: f64,
    /// TSC ticks per nanosecond.
    ns_per_tick: f64,
}

impl Clock {
    /// Calibrate by spinning for `window_ns` at a time and comparing the tick
    /// delta against `CLOCK_MONOTONIC_RAW`.
    ///
    /// Busy-waiting rather than sleeping matters: `nanosleep` overshoot of a few
    /// hundred microseconds would bias the frequency estimate by ~1%.
    pub fn calibrate() -> Self {
        const WINDOW_NS: u64 = 20_000_000; // 20 ms
        const ROUNDS: usize = 5;

        let mut best = 0.0f64;
        for _ in 0..ROUNDS {
            let t0 = rdtscp();
            let w0 = crate::fs::now_ns();
            loop {
                if crate::fs::now_ns().wrapping_sub(w0) >= WINDOW_NS {
                    break;
                }
                core::hint::spin_loop();
            }
            let w1 = crate::fs::now_ns();
            let t1 = rdtscp();

            let ticks = t1.wrapping_sub(t0) as f64;
            let elapsed_ns = w1.wrapping_sub(w0) as f64;
            let hz = ticks * 1e9 / elapsed_ns;
            if hz > best {
                best = hz;
            }
        }

        Self {
            tsc_hz: best,
            ns_per_tick: 1e9 / best,
        }
    }

    #[inline(always)]
    pub fn ns_per_tick(&self) -> f64 {
        self.ns_per_tick
    }

    /// Convert a tick delta to nanoseconds.
    #[inline(always)]
    pub fn ticks_to_ns(&self, ticks: u64) -> f64 {
        ticks as f64 * self.ns_per_tick
    }

    /// Spin the given number of ticks, for timer-overhead measurement.
    pub fn spin_ticks(&self, ticks: u64) {
        let start = rdtscp();
        while rdtscp().wrapping_sub(start) < ticks {
            core::hint::spin_loop();
        }
    }
}

/// Median of a slice, in place. Cheap enough to use on every reported row.
pub fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

pub fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let idx = ((v.len() as f64 - 1.0) * p).round() as usize;
    v[idx.min(v.len() - 1)]
}
