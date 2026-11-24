//! Sheet motion: a damped spring (stiffness ≈ 400, damping ratio ≈ 0.8)
//! seeded with the release velocity, and the open/close decision.

/// Spring toward `target` in normalized units (0 = closed, 1 = open).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
}

pub const STIFFNESS: f32 = 400.0;
pub const DAMPING_RATIO: f32 = 0.8;

impl Spring {
    pub fn new(pos: f32, vel: f32, target: f32) -> Self {
        Spring { pos, vel, target }
    }

    /// Advance by `dt` seconds (semi-implicit Euler in 4 ms substeps).
    /// `duration_scale` is Android's animator duration scale: 0 jumps to the
    /// end, larger values slow the spring down.
    pub fn step(&mut self, dt: f32, duration_scale: f32) {
        if duration_scale <= 0.0 {
            self.pos = self.target;
            self.vel = 0.0;
            return;
        }
        let dt = dt.min(0.1) / duration_scale;
        let c = 2.0 * DAMPING_RATIO * STIFFNESS.sqrt();
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(0.004);
            let a = -STIFFNESS * (self.pos - self.target) - c * self.vel;
            self.vel += a * h;
            self.pos += self.vel * h;
            left -= h;
        }
        if self.settled() {
            self.pos = self.target;
            self.vel = 0.0;
        }
    }

    pub fn settled(&self) -> bool {
        (self.pos - self.target).abs() < 0.001 && self.vel.abs() < 0.01
    }
}

/// Release decision: a fling past `fling` (px/s, from ViewConfiguration's
/// scaled minimum fling velocity) wins by direction; otherwise open past 40 %.
/// `progress` 0..1, `velocity` px/s with positive = toward open.
pub fn should_open(progress: f32, velocity: f32, fling: f32) -> bool {
    if velocity.abs() >= fling {
        return velocity > 0.0;
    }
    progress > 0.4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settles_on_target_without_large_overshoot() {
        let mut s = Spring::new(0.0, 0.0, 1.0);
        let mut max: f32 = 0.0;
        for _ in 0..200 {
            s.step(1.0 / 60.0, 1.0);
            max = max.max(s.pos);
        }
        assert_eq!(s.pos, 1.0);
        assert!(max < 1.05, "overshoot {max}");
    }

    #[test]
    fn duration_scale_zero_jumps() {
        let mut s = Spring::new(0.2, 3.0, 0.0);
        s.step(0.016, 0.0);
        assert_eq!((s.pos, s.vel), (0.0, 0.0));
    }

    #[test]
    fn release_velocity_carries() {
        let mut a = Spring::new(0.5, 0.0, 1.0);
        let mut b = Spring::new(0.5, 4.0, 1.0);
        a.step(0.02, 1.0);
        b.step(0.02, 1.0);
        assert!(b.pos > a.pos);
    }

    #[test]
    fn open_decision() {
        assert!(should_open(0.1, 2000.0, 400.0));
        assert!(!should_open(0.9, -2000.0, 400.0));
        assert!(should_open(0.5, 0.0, 400.0));
        assert!(!should_open(0.3, 100.0, 400.0));
    }
}
