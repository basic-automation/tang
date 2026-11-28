//! Finger-driven values with velocity handoff.

use crate::animator::{Animator, SpringRef};

/// Rubber band past `min..max`: the overshoot approaches `limit` (asymptote).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rubber {
    pub min: f32,
    pub max: f32,
    /// Asymptote of the overshoot.
    pub limit: f32,
    /// Resistance (0.55 = iOS-like).
    pub k: f32,
}

impl Rubber {
    pub fn new(min: f32, max: f32, limit: f32) -> Self {
        Rubber { min, max, limit, k: 0.55 }
    }
    /// Rubber-band `x` (monotonic, retraces when dragged back).
    pub fn apply(&self, x: f32) -> f32 {
        let band = |o: f32| o.signum() * self.limit * (1.0 - 1.0 / (o.abs() * self.k / self.limit + 1.0));
        if x < self.min {
            self.min + band(x - self.min)
        } else if x > self.max {
            self.max + band(x - self.max)
        } else {
            x
        }
    }
}

/// A 1-D value the finger owns while down and a spring owns after.
/// While held the value is exactly `origin + delta` (rubber-banded): no lag.
#[derive(Clone, Copy, Debug)]
pub struct PanValue {
    pub r: SpringRef<f32>,
    origin: f32,
    pub rubber: Option<Rubber>,
    down: bool,
}

impl PanValue {
    pub fn new(r: SpringRef<f32>) -> Self {
        PanValue { r, origin: 0.0, rubber: None, down: false }
    }
    pub fn is_down(&self) -> bool {
        self.down
    }
    /// Finger down: stop the spring where it is (no jump).
    pub fn down(&mut self, a: &mut Animator, t_ns: i64) {
        self.origin = a.get(self.r);
        self.down = true;
        a.hold(self.r, self.origin, t_ns);
    }
    /// Finger moved `delta` from where it went down.
    pub fn moved(&mut self, a: &mut Animator, delta: f32, t_ns: i64) {
        let raw = self.origin + delta;
        let x = self.rubber.map_or(raw, |r| r.apply(raw));
        a.hold(self.r, x, t_ns);
    }
    /// Finger up at `t_ns`: `snap(x, v)` picks the target; velocity carries over.
    pub fn up(&mut self, a: &mut Animator, t_ns: i64, snap: impl FnOnce(f32, f32) -> f32) {
        self.down = false;
        let x = a.get(self.r);
        // Estimate first so snap() sees the release velocity.
        a.release(self.r, x, t_ns);
        let v = a.velocity(self.r);
        a.set_target(self.r, snap(x, v));
    }
}
