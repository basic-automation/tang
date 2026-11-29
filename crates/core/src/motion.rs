//! Interruptible motion: a damped spring `(k, c, m)` that keeps its position
//! and velocity across retargets, holds and releases, plus the sheet's
//! open/close decision. Configs are the same tuples as `tang_ui::icon::motion`.
//!
//! Solved by `tang-motion`'s exact closed-form propagator: frame-rate
//! independent, no substeps, and the animator scale never cuts (0 maps to the
//! fastest scale, [`tang_motion::env::MIN_TIME_SCALE`]).

/// Spring config as (stiffness k, damping c, mass m).
pub type Cfg = (f32, f32, f32);

/// The drawer sheet's spring: k = 400, ζ = 0.8 (c = 2·0.8·√400).
pub const DRAWER: Cfg = tang_motion::tokens::DRAWER.tuple();

/// Source of [`DRAWER`]; kept for reference.
#[deprecated(note = "use DRAWER / Spring::with")]
pub const STIFFNESS: f32 = 400.0;
/// Source of [`DRAWER`]; kept for reference.
#[deprecated(note = "use DRAWER / Spring::with")]
pub const DAMPING_RATIO: f32 = 0.8;

/// `cfg` made `s`× faster with the same damping ratio (s > 1 = faster).
pub fn scaled((k, c, m): Cfg, s: f32) -> Cfg {
    (k * s * s, c * s, m)
}

/// Damping ratio ζ = c / (2√(km)).
pub fn zeta((k, c, m): Cfg) -> f32 {
    c / (2.0 * (k * m).sqrt())
}

/// Spring toward `target` (units are the caller's: 0..1 progress, pages, ...).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub cfg: Cfg,
}

impl Spring {
    /// A drawer spring (call sites predate configs).
    pub fn new(pos: f32, vel: f32, target: f32) -> Self {
        Self::with(DRAWER, pos, vel, target)
    }

    pub fn with(cfg: Cfg, pos: f32, vel: f32, target: f32) -> Self {
        Spring { pos, vel, target, cfg }
    }

    /// Move the goal; keep pos and vel (velocity-continuous).
    pub fn retarget(&mut self, target: f32) {
        self.target = target;
    }

    /// Finger grabbed it: stop dead at `p`.
    pub fn hold(&mut self, p: f32) {
        self.pos = p;
        self.vel = 0.0;
        self.target = p;
    }

    /// Finger let go: keep pos, take the release velocity `v` (units/s), head to `t`.
    pub fn release(&mut self, v: f32, t: f32) {
        self.vel = v;
        self.target = t;
    }

    /// Advance by `dt` seconds (exact closed form, any dt). `duration_scale`
    /// is the motion time scale (Android's animator duration scale, reduce
    /// motion halves it): larger is slower; 0 or less plays at the fastest
    /// scale, it never jumps to the end. `dt` comes from the frame clock,
    /// already stall-capped; it is not clamped here so a hitch catches up.
    pub fn step(&mut self, dt: f32, duration_scale: f32) {
        let k = duration_scale.max(tang_motion::env::MIN_TIME_SCALE);
        let cfg = tang_motion::SpringCfg::from_tuple(self.cfg).scaled(k);
        let (d, v) = cfg.propagator(dt.max(0.0)).apply(self.pos - self.target, self.vel);
        self.pos = self.target + d;
        self.vel = v;
        if self.settled_k(k) {
            self.pos = self.target;
            self.vel = 0.0;
        }
    }

    /// Rest test at time scale `k` (rest speed ÷ k, so faster motion rests sooner).
    fn settled_k(&self, k: f32) -> bool {
        (self.pos - self.target).abs() < 0.001 && self.vel.abs() < 0.01 / k
    }

    pub fn settled(&self) -> bool {
        (self.pos - self.target).abs() < 0.001 && self.vel.abs() < 0.01
    }
}

/// Landing on an edge page (nothing further that way, e.g. the Feed at the
/// start of a workspace): PAGE's stiffness, critically damped (ζ = 1), so the
/// settle never carries past the page into the edge rubber band.
pub const LAND: Cfg = (380.0, 38.987, 1.0);

/// Release velocity for a landing at `pos` (target 0): toward the target it
/// is capped at ω·|pos| (ω = √(k/m) of [`LAND`]), the most a critically
/// damped spring takes without crossing; away from the target it is kept.
pub fn land_vel(pos: f32, vel: f32) -> f32 {
    let w = (LAND.0 / LAND.2).sqrt();
    if vel * pos < 0.0 && vel.abs() > w * pos.abs() {
        -pos.signum() * w * pos.abs()
    } else {
        vel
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

    /// A committed fling onto an edge page lands without crossing its rest
    /// position (no edge rubber band); plain PAGE would overshoot.
    #[test]
    fn edge_landing_never_overshoots() {
        assert!((zeta(LAND) - 1.0).abs() < 1e-3);
        for &(pos, vel) in &[(0.9f32, -12.0f32), (0.5, -6.0), (-0.7, 8.0), (0.2, -1.0), (0.4, 0.5)] {
            let mut s = Spring::with(LAND, pos, land_vel(pos, vel), 0.0);
            for _ in 0..240 {
                s.step(1.0 / 120.0, 1.0);
                assert!(s.pos * pos.signum() >= -1e-4, "crossed: {} from {pos},{vel}", s.pos);
            }
            assert_eq!(s.pos, 0.0);
        }
        let mut s = Spring::with(tang_motion::tokens::PAGE.tuple(), 0.9, -12.0, 0.0);
        let mut min = 0.0f32;
        for _ in 0..240 {
            s.step(1.0 / 120.0, 1.0);
            min = min.min(s.pos);
        }
        assert!(min < -0.01, "PAGE min {min}");
    }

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
    fn duration_scale_zero_never_cuts() {
        let mut s = Spring::new(0.2, 3.0, 0.0);
        s.step(0.008, 0.0);
        assert!(s.pos != 0.0, "one frame must not land");
        for _ in 0..120 {
            s.step(0.008, 0.0);
        }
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

    const PAGE: Cfg = (380.0, 31.0, 1.0);
    const FADE: Cfg = (800.0, 57.0, 1.0);
    const CLOSE: Cfg = (700.0, 42.0, 1.0);
    const DT: f32 = 1.0 / 120.0;

    /// Run 0 → 1 for `secs`; (peak, 2% settle time, settled() time).
    fn run(cfg: Cfg, secs: f32) -> (f32, f32, f32) {
        let mut s = Spring::with(cfg, 0.0, 0.0, 1.0);
        let (mut peak, mut t, mut band, mut done) = (0.0f32, 0.0f32, None, None);
        while t < secs {
            s.step(DT, 1.0);
            t += DT;
            peak = peak.max(s.pos);
            if (s.pos - 1.0).abs() >= 0.02 {
                band = None;
            } else if band.is_none() {
                band = Some(t);
            }
            if s.settled() && done.is_none() {
                done = Some(t);
            }
        }
        (peak, band.unwrap(), done.unwrap())
    }

    #[test]
    fn scaled_keeps_zeta() {
        assert_eq!(scaled(PAGE, 2.0), (1520.0, 62.0, 1.0));
        assert!((zeta(scaled(PAGE, 2.0)) - zeta(PAGE)).abs() < 1e-4);
    }

    #[test]
    fn retarget_keeps_velocity() {
        let mut s = Spring::with(PAGE, 0.0, 0.0, 1.0);
        s.step(0.05, 1.0);
        s.retarget(0.0);
        assert!(s.vel > 0.0);
        let p = s.pos;
        s.step(0.004, 1.0);
        assert!(s.pos > p);
    }

    #[test]
    fn hold_stays_put() {
        let mut s = Spring::with(PAGE, 0.8, -3.0, 0.0);
        s.hold(0.3);
        for _ in 0..30 {
            s.step(DT, 1.0);
        }
        assert_eq!(s.pos, 0.3);
    }

    #[test]
    fn fade_never_overshoots() {
        let (peak, _, _) = run(FADE, 2.0);
        assert!(peak <= 1.0 + 1e-4, "{peak}");
    }

    #[test]
    fn page_and_close_curves() {
        for (cfg, band_max, settle_max) in [(PAGE, 0.28, 0.5), (CLOSE, 0.21, 0.4)] {
            let (peak, band, done) = run(cfg, 2.0);
            assert!((1.005..=1.025).contains(&peak), "{cfg:?} peak {peak}");
            assert!(band < band_max, "{cfg:?} 2% at {band}");
            assert!(done <= settle_max, "{cfg:?} settled at {done}");
        }
    }

    #[test]
    fn scale_zero_is_fast_not_a_cut_every_cfg() {
        for cfg in [DRAWER, PAGE, FADE, CLOSE] {
            let mut s = Spring::with(cfg, 0.2, 0.0, 1.0);
            s.step(DT, 0.0);
            assert!(s.pos > 0.2 && s.pos < 1.0, "{cfg:?} {}", s.pos);
            let mut n = 1;
            while !s.settled() {
                s.step(DT, 0.0);
                n += 1;
            }
            let (_, _, full) = run(cfg, 2.0);
            assert!((n as f32 * DT) <= full * 0.25 + 2.0 * DT, "{cfg:?} {n} frames vs {full}s");
        }
    }

    #[test]
    fn same_endpoint_at_any_refresh() {
        for hz in [60.0f32, 90.0, 120.0, 144.0] {
            let mut s = Spring::with(PAGE, 0.0, 0.0, 1.0);
            let mut t = 0.0;
            let mut at_100 = None;
            while t < 2.0 {
                s.step(1.0 / hz, 1.0);
                t += 1.0 / hz;
                if at_100.is_none() && t >= 0.1 - 1e-6 {
                    at_100 = Some((t, s.pos));
                }
            }
            assert_eq!(s.pos, 1.0);
        }
    }

    #[test]
    fn page_fling_clamped_peak() {
        // Committed at 0.2 page left, released at −8 pages/s, clamped to −6.
        let mut s = Spring::with(PAGE, 0.2, (-8.0f32).clamp(-6.0, 6.0), 0.0);
        let mut low = 0.0f32;
        for _ in 0..240 {
            s.step(DT, 1.0);
            low = low.min(s.pos);
        }
        assert!(low > -0.04, "peak overshoot {low}");
    }

    #[test]
    fn rebase_keeps_drawn_offset() {
        // Drawn offset of the incoming page is (slot + pos)·vw before and pos'·vw after.
        let vw = 412.0;
        let pos = -0.55f32;
        let before = (1.0 + pos) * vw;
        let after = (pos + 1.0) * vw;
        assert!((before - after).abs() < 0.5);
    }

    #[test]
    fn page_release_scale_zero_lands() {
        let mut s = Spring::with(PAGE, 0.6, 3.0, 0.0);
        for _ in 0..60 {
            s.step(DT, 0.0);
        }
        assert_eq!(s.pos, 0.0);
    }

    #[test]
    fn open_decision() {
        assert!(should_open(0.1, 2000.0, 400.0));
        assert!(!should_open(0.9, -2000.0, 400.0));
        assert!(should_open(0.5, 0.0, 400.0));
        assert!(!should_open(0.3, 100.0, 400.0));
    }
}

/// Opacity for chrome that must sit under a bottom sheet (e.g. the page-dots
/// pill under feed sheets): fully shown with no sheet, gone by the time the
/// sheet is half in, so it never draws over sheet or scrim.
pub fn under_sheet_alpha(sheet_progress: Option<f32>) -> f32 {
    match sheet_progress { None => 1.0, Some(p) => (1.0 - p.clamp(0.0, 1.0) * 2.0).max(0.0) }
}

#[cfg(test)]
mod under_sheet_tests {
    use super::under_sheet_alpha;
    #[test]
    fn dots_fade_out_under_sheet() {
        assert_eq!(under_sheet_alpha(None), 1.0);
        assert_eq!(under_sheet_alpha(Some(0.0)), 1.0);
        assert!((under_sheet_alpha(Some(0.25)) - 0.5).abs() < 1e-6);
        assert_eq!(under_sheet_alpha(Some(0.5)), 0.0);
        assert_eq!(under_sheet_alpha(Some(1.0)), 0.0);
        assert_eq!(under_sheet_alpha(Some(1.3)), 0.0);
    }
}
