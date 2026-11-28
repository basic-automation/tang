//! Staggered starts, timelines and keyframes.

use crate::animatable::Animatable;
use crate::tween::Easing;

/// `step_ms` between neighbours, capped so long lists don't drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stagger {
    pub step_ms: u16,
    pub cap: u8,
}

impl Default for Stagger {
    /// 24 ms per item, capped at 8 (every item after the 8th starts with it).
    fn default() -> Self {
        Stagger { step_ms: 24, cap: 8 }
    }
}

impl Stagger {
    /// Entrances: 24 ms per item, cap 8 (only on Gone → Entering; reversals don't wait).
    pub const ENTER: Stagger = Stagger { step_ms: 24, cap: 8 };
    /// List removal, the only staggered exit: 12 ms, cap 4.
    pub const EXIT: Stagger = Stagger { step_ms: 12, cap: 4 };

    pub const fn new(step_ms: u16, cap: u8) -> Self {
        Stagger { step_ms, cap }
    }
    /// Delay of item `i`, seconds.
    pub fn delay(&self, i: usize) -> f32 {
        (i.min(self.cap as usize) as f32) * self.step_ms as f32 / 1000.0
    }
    pub fn delay_ms(&self, i: usize) -> u64 {
        i.min(self.cap as usize) as u64 * self.step_ms as u64
    }
}

/// Fixed list of cues fired at times (seconds). Advance with scaled dt; each
/// cue fires exactly once, in order, even when one frame spans several.
#[derive(Clone, Copy, Debug)]
pub struct Timeline<C: Copy, const N: usize> {
    cues: [(f32, C); N],
    t: f32,
    next: usize,
}

impl<C: Copy, const N: usize> Timeline<C, N> {
    /// `cues` must be sorted by time.
    pub fn new(cues: [(f32, C); N]) -> Self {
        Timeline { cues, t: 0.0, next: 0 }
    }
    pub fn restart(&mut self) {
        self.t = 0.0;
        self.next = 0;
    }
    pub fn elapsed(&self) -> f32 {
        self.t
    }
    pub fn is_running(&self) -> bool {
        self.next < N
    }
    /// Advance and call `fire` for each cue reached.
    pub fn advance(&mut self, dt: f32, mut fire: impl FnMut(C)) -> bool {
        self.t += dt;
        while self.next < N && self.cues[self.next].0 <= self.t {
            fire(self.cues[self.next].1);
            self.next += 1;
        }
        self.is_running()
    }
}

/// Piecewise keyframes over `dur` seconds: `(at ∈ 0..1, value, easing into it)`.
#[derive(Clone, Copy, Debug)]
pub struct Keyframes<T: Animatable, const N: usize> {
    pub frames: [(f32, T, Easing); N],
    pub dur: f32,
}

impl<T: Animatable, const N: usize> Keyframes<T, N> {
    pub fn sample(&self, t: f32) -> T {
        let x = (t / self.dur.max(1e-6)).clamp(0.0, 1.0);
        let mut prev = self.frames[0];
        if x <= prev.0 {
            return prev.1;
        }
        for f in self.frames.iter().skip(1) {
            if x <= f.0 {
                let span = (f.0 - prev.0).max(1e-6);
                return T::lerp(prev.1, f.1, f.2.apply((x - prev.0) / span));
            }
            prev = *f;
        }
        prev.1
    }
}
