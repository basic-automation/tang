//! Duration-style spring one-shots ("progress since an instant").
//!
//! Replaces `gpui::sampled_easing(cfg, eps)` for callers that store a start
//! instant: the settle time is computed **once** (gpui searched it on every
//! call), and the curve is the exact spring response, so the shape is the same.

use crate::spring::SpringCfg;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampledSpring {
    pub cfg: SpringCfg,
    /// Seconds until the 0 → 1 step stays within `eps`.
    pub settle: f32,
}

/// Number of settle-time computations so far (test probe).
#[cfg(test)]
pub(crate) static SETTLE_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn sampled_easing(cfg: SpringCfg, eps: f32) -> SampledSpring {
    #[cfg(test)]
    SETTLE_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    SampledSpring { cfg, settle: cfg.settle_time(eps) }
}

impl SampledSpring {
    /// Eased value at normalised progress `x ∈ [0, 1]` (gpui's `ease(x)`).
    pub fn ease(&self, x: f32) -> f32 {
        if x <= 0.0 {
            0.0
        } else if x >= 1.0 {
            1.0
        } else {
            self.cfg.response(x * self.settle).0
        }
    }

    /// Value `elapsed` seconds after start at time scale `time_k` (never 0;
    /// see [`MotionEnv::time_scale`](crate::MotionEnv::time_scale)), and
    /// whether it is still moving. A negative `elapsed` (scheduled) is 0.
    pub fn since(&self, elapsed: f32, time_k: f32) -> (f32, bool) {
        let x = elapsed / time_k.max(crate::env::MIN_TIME_SCALE) / self.settle;
        if x >= 1.0 { (1.0, false) } else { (self.ease(x.max(0.0)), true) }
    }

    pub fn duration(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f32(self.settle.min(60.0))
    }
}

/// Lazily-built, process-wide [`SampledSpring`] for a const config, so a
/// `const` token costs one settle computation for the whole program:
/// `static S: Sampled = Sampled::new(tokens::LIFT); S.get().since(t, k)`.
pub struct Sampled {
    cfg: SpringCfg,
    cell: std::sync::OnceLock<SampledSpring>,
}

impl Sampled {
    pub const fn new(cfg: SpringCfg) -> Self {
        Sampled { cfg, cell: std::sync::OnceLock::new() }
    }
    pub fn get(&self) -> &SampledSpring {
        self.cell.get_or_init(|| sampled_easing(self.cfg, 0.001))
    }
}

thread_local! {
    static CACHE: core::cell::RefCell<([Option<SampledSpring>; 24], usize)> = const { core::cell::RefCell::new(([None; 24], 0)) };
}

/// [`SampledSpring`] for `cfg` at eps 0.001 from a small per-thread cache
/// (fixed array, no heap): call it every frame for any config.
pub fn cached(cfg: SpringCfg) -> SampledSpring {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(s) = c.0.iter().flatten().find(|s| s.cfg == cfg) {
            return *s;
        }
        let s = sampled_easing(cfg, 0.001);
        let i = c.1 % c.0.len();
        c.0[i] = Some(s);
        c.1 += 1;
        s
    })
}

/// `spring_since` for stored-instant one-shots: value `elapsed` s after start
/// on `cfg` at time scale `time_k`, and whether still moving.
pub fn since(cfg: SpringCfg, elapsed: f32, time_k: f32) -> (f32, bool) {
    cached(cfg).since(elapsed, time_k)
}
