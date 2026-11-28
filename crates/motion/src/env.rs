//! Centralised motion scaling. Reduce motion shortens, never cuts.

/// Floor of the time multiplier: the fastest any motion ever plays (4×).
pub const MIN_TIME_SCALE: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionEnv {
    /// System "remove animations" / app reduce-motion setting.
    pub reduce: bool,
    /// Settings.Global.ANIMATOR_DURATION_SCALE (1 = normal, 0 = "off").
    pub animator_scale: f32,
}

impl Default for MotionEnv {
    fn default() -> Self {
        MotionEnv { reduce: false, animator_scale: 1.0 }
    }
}

impl MotionEnv {
    pub fn new(reduce: bool, animator_scale: f32) -> Self {
        MotionEnv { reduce, animator_scale }
    }

    /// Time multiplier (durations × it, spring k ÷ it²). Never 0: scale 0
    /// ("animations off") maps to the floor, so motion is short but present.
    pub fn time_scale(&self) -> f32 {
        let s = if !(self.animator_scale > 0.0) { MIN_TIME_SCALE } else { self.animator_scale.clamp(MIN_TIME_SCALE, 10.0) };
        if self.reduce {
            (s * 0.5).max(MIN_TIME_SCALE)
        } else {
            s
        }
    }

    /// Translation distances × this: under reduce motion content still moves, less far.
    pub fn distance_scale(&self) -> f32 {
        if self.reduce { 0.5 } else { 1.0 }
    }

    /// Whether the user asked for less motion (scale 0 or reduce on).
    pub fn reduced(&self) -> bool {
        self.reduce || !(self.animator_scale > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_zero() {
        for reduce in [false, true] {
            for s in [0.0, -1.0, f32::NAN, 0.1, 0.5, 1.0, 20.0] {
                let k = MotionEnv::new(reduce, s).time_scale();
                assert!(k >= MIN_TIME_SCALE && k <= 10.0, "{reduce} {s} -> {k}");
            }
        }
        assert_eq!(MotionEnv::default().time_scale(), 1.0);
        assert_eq!(MotionEnv::new(true, 1.0).time_scale(), 0.5);
        assert_eq!(MotionEnv::new(true, 0.0).time_scale(), 0.25);
    }
}
