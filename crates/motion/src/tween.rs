//! Duration tweens for values whose velocity is not visible (alpha, colour).
//! Interrupting one starts the next from the current value: nothing pops.

use crate::animatable::{Animatable, LANES};
use crate::spring::SpringCfg;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    Linear,
    /// Material standard (0.2, 0, 0, 1).
    Standard,
    /// Emphasized decelerate (0.05, 0.7, 0.1, 1).
    Emphasized,
    /// Decelerate (0, 0, 0, 1).
    Decel,
    /// Accelerate (0.3, 0, 1, 1).
    Accel,
    Bezier(f32, f32, f32, f32),
    /// A spring's 0 → 1 response stretched over the tween's duration.
    Spring(SpringCfg, f32),
}

impl Easing {
    /// A spring easing (settle time precomputed once, here).
    pub fn spring(cfg: SpringCfg) -> Self {
        Easing::Spring(cfg, cfg.settle_time(0.001))
    }

    pub fn apply(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match *self {
            Easing::Linear => x,
            Easing::Standard => bezier(0.2, 0.0, 0.0, 1.0, x),
            Easing::Emphasized => bezier(0.05, 0.7, 0.1, 1.0, x),
            Easing::Decel => bezier(0.0, 0.0, 0.0, 1.0, x),
            Easing::Accel => bezier(0.3, 0.0, 1.0, 1.0, x),
            Easing::Bezier(a, b, c, d) => bezier(a, b, c, d, x),
            Easing::Spring(cfg, settle) => {
                if x >= 1.0 { 1.0 } else { cfg.response(x * settle).0 }
            }
        }
    }
}

/// CSS cubic-bezier (x1, y1, x2, y2) at progress `x` (Newton + bisection, no heap).
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let c = |a1: f32, a2: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a1 + 3.0 * u * t * t * a2 + t * t * t
    };
    let dc = |a1: f32, a2: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * a1 + 6.0 * u * t * (a2 - a1) + 3.0 * t * t * (1.0 - a2)
    };
    let mut t = x;
    for _ in 0..8 {
        let e = c(x1, x2, t) - x;
        if e.abs() < 1e-6 {
            return c(y1, y2, t);
        }
        let d = dc(x1, x2, t);
        if d.abs() < 1e-6 {
            break;
        }
        t = (t - e / d).clamp(0.0, 1.0);
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..30 {
        t = 0.5 * (lo + hi);
        if c(x1, x2, t) < x { lo = t } else { hi = t }
    }
    c(y1, y2, t)
}

#[derive(Clone, Copy, Debug)]
pub struct Tween<T: Animatable> {
    from: [f32; LANES],
    to: [f32; LANES],
    cur: [f32; LANES],
    /// Elapsed seconds (already time-scaled by the caller's dt).
    t: f32,
    dur: f32,
    ease: Easing,
    _t: core::marker::PhantomData<T>,
}

impl<T: Animatable> Tween<T> {
    pub fn new(at: T) -> Self {
        let l = at.to_lanes();
        Tween { from: l, to: l, cur: l, t: 0.0, dur: 0.0, ease: Easing::Linear, _t: core::marker::PhantomData }
    }
    pub fn get(&self) -> T {
        T::from_lanes(self.cur)
    }
    pub fn target(&self) -> T {
        T::from_lanes(self.to)
    }
    pub fn is_moving(&self) -> bool {
        self.t < self.dur
    }
    /// Start toward `to` from the current value. A zero duration is raised to
    /// 1 ms: there is always at least one in-between frame request.
    pub fn to(&mut self, to: T, dur_ms: u32, ease: Easing) {
        self.from = self.cur;
        self.to = to.to_lanes();
        self.t = 0.0;
        self.dur = (dur_ms.max(1) as f32) / 1000.0;
        self.ease = ease;
    }
    pub fn jump(&mut self, to: T) {
        self.to = to.to_lanes();
        self.cur = self.to;
        self.from = self.to;
        self.t = 0.0;
        self.dur = 0.0;
    }
    /// Advance by `dt` seconds of *scaled* time (`dt / time_scale`). Returns still-moving.
    pub fn tick(&mut self, dt: f32) -> bool {
        if !self.is_moving() {
            return false;
        }
        self.t = (self.t + dt).min(self.dur);
        let e = self.ease.apply(self.t / self.dur);
        for i in 0..T::DIM {
            self.cur[i] = self.from[i] + (self.to[i] - self.from[i]) * e;
        }
        if !self.is_moving() {
            self.cur = self.to;
        }
        self.is_moving()
    }
}
