//! Keystroke timing for the search-drawer stall (morning run, 2026-12-04).
//! Compiled in only when the build sets `TANG_KEYTRACE=1`
//! (`scripts/keytrace.sh`); otherwise every call is a no-op the optimiser
//! drops. Lines go to logcat as `KT <CLOCK_MONOTONIC ns> <point> <detail>`,
//! the clock SurfaceFlinger's `--latency` present times use.

/// Whether this build carries the timers.
pub const ON: bool = option_env!("TANG_KEYTRACE").is_some();

/// CLOCK_MONOTONIC in ns.
pub fn now_ns() -> i64 {
    #[repr(C)]
    struct Ts {
        s: i64,
        n: i64,
    }
    extern "C" {
        fn clock_gettime(clock: i32, ts: *mut Ts) -> i32;
    }
    let mut t = Ts { s: 0, n: 0 };
    // CLOCK_MONOTONIC = 1 on Linux and Android.
    unsafe { clock_gettime(1, &mut t) };
    t.s * 1_000_000_000 + t.n
}

/// Log one timing point (no-op unless [`ON`]).
#[inline]
pub fn mark(point: &str, detail: impl std::fmt::Display) {
    if ON {
        log::info!("KT {} {} {}", now_ns(), point, detail);
    }
}
