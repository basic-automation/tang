//! Frame timing counters (debug builds / `motion-stats` feature) and perfetto
//! markers. In release builds without the feature everything compiles to no-ops.

/// Frames kept for percentiles.
pub const RING: usize = 240;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BurstReport {
    pub frames: u32,
    pub dropped: u32,
    pub refresh_hz: f32,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub worst_ms: f32,
}

impl BurstReport {
    pub fn janky_pct(&self) -> f32 {
        if self.frames == 0 { 0.0 } else { 100.0 * self.dropped as f32 / (self.frames + self.dropped) as f32 }
    }
}

impl core::fmt::Display for BurstReport {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "tag=motion frames={} refresh={:.0} dropped={} janky={:.1}% p50={:.2} p95={:.2} p99={:.2} worst={:.2}",
            self.frames, self.refresh_hz, self.dropped, self.janky_pct(), self.p50_ms, self.p95_ms, self.p99_ms, self.worst_ms
        )
    }
}

/// Ring of frame intervals during an animation burst (fixed array, no heap).
#[derive(Clone, Debug)]
pub struct FrameStats {
    ring: [u32; RING],
    n: usize,
    sum_ns: i64,
    dropped: u32,
    last: Option<BurstReport>,
}

impl Default for FrameStats {
    fn default() -> Self {
        FrameStats { ring: [0; RING], n: 0, sum_ns: 0, dropped: 0, last: None }
    }
}

const ENABLED: bool = cfg!(any(debug_assertions, feature = "motion-stats"));

impl FrameStats {
    /// One frame `gap_ns` after the previous at refresh `interval_ns`.
    pub fn frame(&mut self, gap_ns: i64, interval_ns: i64) {
        if !ENABLED || gap_ns <= 0 {
            return;
        }
        let iv = interval_ns.max(1);
        // A gap of ~2 intervals means one vsync was missed.
        let missed = ((gap_ns as f64 / iv as f64).round() as i64 - 1).max(0) as u32;
        self.dropped += missed;
        self.ring[self.n % RING] = gap_ns.min(u32::MAX as i64) as u32;
        self.n += 1;
        self.sum_ns += gap_ns;
    }

    /// Dropped frames so far in this burst.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Close the burst: compute percentiles, log one line, reset.
    pub fn burst_end(&mut self, interval_ns: i64) -> Option<BurstReport> {
        if !ENABLED || self.n == 0 {
            return None;
        }
        let k = self.n.min(RING);
        let mut v = self.ring; // copy on the stack, sort in place
        let s = &mut v[..k];
        s.sort_unstable();
        let pct = |p: f32| s[(((k - 1) as f32) * p).round() as usize] as f32 * 1e-6;
        let r = BurstReport {
            frames: self.n as u32,
            dropped: self.dropped,
            refresh_hz: 1e9 / interval_ns.max(1) as f32,
            p50_ms: pct(0.5),
            p95_ms: pct(0.95),
            p99_ms: pct(0.99),
            worst_ms: s[k - 1] as f32 * 1e-6,
        };
        log::info!("{r}");
        self.last = Some(r);
        self.n = 0;
        self.sum_ns = 0;
        self.dropped = 0;
        Some(r)
    }

    /// The last finished burst.
    pub fn last(&self) -> Option<BurstReport> {
        self.last
    }
}

/// Perfetto/atrace markers. `Section` ends on drop.
pub mod trace {
    #[cfg(all(target_os = "android", any(debug_assertions, feature = "motion-stats")))]
    mod sys {
        use std::ffi::{c_char, c_int};
        #[link(name = "android")]
        extern "C" {
            pub fn ATrace_beginSection(name: *const c_char);
            pub fn ATrace_endSection();
            pub fn ATrace_setCounter(name: *const c_char, v: i64);
            pub fn ATrace_isEnabled() -> c_int;
        }
    }

    /// RAII trace section; `name` must be a NUL-terminated literal (`c"tang:anim_tick"`).
    pub struct Section(());

    #[inline]
    pub fn section(name: &'static core::ffi::CStr) -> Section {
        #[cfg(all(target_os = "android", any(debug_assertions, feature = "motion-stats")))]
        unsafe {
            sys::ATrace_beginSection(name.as_ptr())
        };
        let _ = name;
        Section(())
    }

    impl Drop for Section {
        #[inline]
        fn drop(&mut self) {
            #[cfg(all(target_os = "android", any(debug_assertions, feature = "motion-stats")))]
            unsafe {
                sys::ATrace_endSection()
            };
        }
    }

    #[inline]
    pub fn counter(name: &'static core::ffi::CStr, v: i64) {
        #[cfg(all(target_os = "android", any(debug_assertions, feature = "motion-stats")))]
        unsafe {
            if sys::ATrace_isEnabled() != 0 {
                sys::ATrace_setCounter(name.as_ptr(), v)
            }
        };
        let _ = (name, v);
    }
}
