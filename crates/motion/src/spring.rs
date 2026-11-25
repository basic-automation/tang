//! Damped springs, solved in closed form.
//!
//! A [`Spring`] keeps `(x, v, target)` per lane and advances it with the exact
//! 2×2 state-transition matrix ([`Propagator`]) over `dt`. That is exact for any
//! `dt` (frame-rate independent), and retargeting or swapping the config keeps
//! `(x, v)`, so every motion is interruptible and velocity-continuous.

use crate::animatable::{Animatable, LANES};
use crate::velocity::VelocityTracker;

const CRITICAL_TOL: f64 = 1e-4;

/// Spring config: stiffness `k`, damping `c`, mass `m`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringCfg {
    pub k: f32,
    pub c: f32,
    pub m: f32,
}

impl SpringCfg {
    pub const fn new(k: f32, c: f32, m: f32) -> Self {
        SpringCfg { k, c, m }
    }

    /// From the legacy `(k, c, m)` tuples.
    pub const fn from_tuple((k, c, m): (f32, f32, f32)) -> Self {
        SpringCfg { k, c, m }
    }

    pub const fn tuple(self) -> (f32, f32, f32) {
        (self.k, self.c, self.m)
    }

    /// Same damping ratio, `time_k`× slower (`time_k` < 1 = faster):
    /// `k / τ²`, `c / τ`. This is how [`MotionEnv::time_scale`](crate::MotionEnv::time_scale) applies.
    pub fn scaled(self, time_k: f32) -> Self {
        let t = time_k.max(1e-3);
        SpringCfg { k: self.k / (t * t), c: self.c / t, m: self.m }
    }

    /// motion-entrances §2.2: `k/s²`, `c/s`, same ζ, settle time × `s`
    /// (`s` < 1 = faster: `CLOSE.faster(0.6)` ≈ 120 ms). Same maths as [`scaled`](Self::scaled).
    pub fn faster(self, s: f32) -> Self {
        self.scaled(s)
    }

    /// Damping ratio ζ = c / (2√(km)).
    pub fn zeta(self) -> f32 {
        self.c / (2.0 * (self.k * self.m).sqrt())
    }

    /// Natural frequency ω₀ = √(k/m), rad/s.
    pub fn omega(self) -> f32 {
        (self.k / self.m).sqrt()
    }

    /// The exact propagator for `dt` seconds (computed in f64).
    pub fn propagator(self, dt: f32) -> Propagator {
        let (k, c, m, t) = (self.k as f64, self.c as f64, self.m as f64, dt.max(0.0) as f64);
        let w0 = (k / m).sqrt();
        let z = c / (2.0 * (k * m).sqrt());
        let a = if !(w0 > 0.0) || !z.is_finite() {
            [[1.0, t], [0.0, 1.0]]
        } else if z < 1.0 - CRITICAL_TOL {
            let decay = z * w0;
            let wd = w0 * (1.0 - z * z).sqrt();
            let e = (-decay * t).exp();
            let (s, co) = (wd * t).sin_cos();
            [[e * (co + decay / wd * s), e * s / wd], [-e * w0 * w0 / wd * s, e * (co - decay / wd * s)]]
        } else if z > 1.0 + CRITICAL_TOL {
            let r = (z * z - 1.0).sqrt();
            let (r1, r2) = (-w0 * (z - r), -w0 * (z + r));
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            let d = r1 - r2;
            [[(r1 * e2 - r2 * e1) / d, (e1 - e2) / d], [r1 * r2 * (e2 - e1) / d, (r1 * e1 - r2 * e2) / d]]
        } else {
            let e = (-w0 * t).exp();
            [[e * (1.0 + w0 * t), e * t], [-e * w0 * w0 * t, e * (1.0 - w0 * t)]]
        };
        Propagator { a: [[a[0][0] as f32, a[0][1] as f32], [a[1][0] as f32, a[1][1] as f32]] }
    }

    /// Unit step response at `t` s: position and velocity of a spring released
    /// at rest from 0 toward 1. This is what duration-style one-shots sample.
    pub fn response(self, t: f32) -> (f32, f32) {
        let p = self.propagator(t);
        (1.0 - p.a[0][0], -p.a[1][0])
    }

    /// Conservative time after which a 0 → 1 step stays within `eps` of 1 with
    /// speed ≤ `eps·ω₀` (gpui `SpringConfig::settle_time` semantics). Closed
    /// form when underdamped; bisection otherwise. Call once and cache it.
    pub fn settle_time(self, eps: f32) -> f32 {
        let (w0, z) = (self.omega() as f64, self.zeta() as f64);
        let eps = eps as f64;
        if !(w0 > 0.0) || !(z > 0.0) || !(eps > 0.0) {
            return f32::INFINITY;
        }
        let vth = eps * w0;
        if z < 1.0 - CRITICAL_TOL {
            let decay = z * w0;
            let wd = w0 * (1.0 - z * z).sqrt();
            // displacement −1, velocity 0
            let sine = -decay / wd;
            let penv = 1.0f64.hypot(sine);
            let vc = wd * sine + decay;
            let vs = wd - decay * sine;
            let venv = vc.hypot(vs);
            let need = (penv / eps).max(venv / vth);
            return if need <= 1.0 { 0.0 } else { (need.ln() / decay) as f32 };
        }
        // Envelopes as gpui does (monotone after `start`), then bisection.
        let (start, env): (f64, Box<dyn Fn(f64) -> (f64, f64)>) = if z > 1.0 + CRITICAL_TOL {
            let root = (z * z - 1.0).sqrt();
            let sum = z + root;
            let (slow, fast) = (-w0 / sum, -w0 * sum);
            let den = slow - fast;
            let (d, v) = (-1.0f64, 0.0f64);
            let (cs, cf) = (((v - fast * d) / den).abs(), ((slow * d - v) / den).abs());
            (0.0, Box::new(move |t| {
                let (s, f) = (cs * (slow * t).exp(), cf * (fast * t).exp());
                (s + f, slow.abs() * s + fast.abs() * f)
            }))
        } else {
            let (d, v) = (-1.0f64, 0.0f64);
            let lin = v + w0 * d;
            let (pc, pl) = (d.abs(), lin.abs());
            let (vc, vl) = ((lin - w0 * d).abs(), w0 * lin.abs());
            let ds = |c: f64, l: f64| if l <= 0.0 { 0.0 } else { (1.0 / w0 - c / l).max(0.0) };
            (ds(pc, pl).max(ds(vc, vl)), Box::new(move |t| {
                let e = (-w0 * t).exp();
                ((pc + pl * t) * e, (vc + vl * t) * e)
            }))
        };
        let ok = |t: f64| {
            let (p, v) = env(t);
            p <= eps && v <= vth
        };
        if ok(start) {
            return start as f32;
        }
        let (mut lo, mut hi) = (start, start + 1.0 / w0);
        while !ok(hi) && hi < 600.0 {
            lo = hi;
            hi = start + (hi - start) * 2.0;
        }
        for _ in 0..64 {
            let mid = 0.5 * (lo + hi);
            if ok(mid) { hi = mid } else { lo = mid }
        }
        hi as f32
    }
}

/// 2×2 state-transition matrix for `(x − target, v)` over one `dt`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Propagator {
    pub a: [[f32; 2]; 2],
}

impl Propagator {
    #[inline]
    pub fn apply(&self, d: f32, v: f32) -> (f32, f32) {
        (self.a[0][0] * d + self.a[0][1] * v, self.a[1][0] * d + self.a[1][1] * v)
    }
}

/// What a value measures; decides the rest thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Unit {
    /// Device-independent pixels: rest within 0.1 dp (≈ 0.26 px on the 10a), 4 dp/s.
    Dp,
    /// 0..1 progress (pages, presence, folder `p`): 1e-3 and 1e-2/s, the legacy `settled()`.
    #[default]
    Progress,
    /// Opacity: 1/512 and 0.02/s.
    Alpha,
    /// Colour lanes (OKLab L/a/b): 1/1024 and 0.01/s.
    Colour,
    /// Radians: 1e-3 and 1e-2/s.
    Angle,
}

impl Unit {
    pub const fn rest(self) -> (f32, f32) {
        match self {
            Unit::Dp => (0.1, 4.0),
            Unit::Progress => (1e-3, 1e-2),
            Unit::Alpha => (1.0 / 512.0, 0.02),
            Unit::Colour => (1.0 / 1024.0, 0.01),
            Unit::Angle => (1e-3, 1e-2),
        }
    }
}

/// A spring-driven value with state. Free when no finger owns it; held while
/// one does (the value is exactly the finger's, no spring in between).
#[derive(Clone, Copy, Debug)]
pub struct Spring<T: Animatable> {
    x: [f32; LANES],
    v: [f32; LANES],
    target: [f32; LANES],
    cfg: SpringCfg,
    unit: Unit,
    held: Option<VelocityTracker>,
    moving: bool,
    _t: core::marker::PhantomData<T>,
}

impl<T: Animatable> Spring<T> {
    /// At rest at `at`.
    pub fn new(at: T, cfg: SpringCfg, unit: Unit) -> Self {
        let x = at.to_lanes();
        Spring { x, v: [0.0; LANES], target: x, cfg, unit, held: None, moving: false, _t: core::marker::PhantomData }
    }

    pub fn get(&self) -> T {
        T::from_lanes(self.x)
    }
    pub fn velocity(&self) -> T {
        T::from_lanes(self.v)
    }
    pub fn target(&self) -> T {
        T::from_lanes(self.target)
    }
    pub fn cfg(&self) -> SpringCfg {
        self.cfg
    }
    pub fn unit(&self) -> Unit {
        self.unit
    }
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }
    /// Still moving (or held): the clock owes it frames.
    pub fn is_moving(&self) -> bool {
        self.moving || self.held.is_some()
    }

    /// Retarget: keeps `x` and `v`.
    pub fn set_target(&mut self, t: T) {
        self.target = t.to_lanes();
        self.wake();
    }
    /// Swap config mid-flight: keeps `x` and `v`.
    pub fn with(&mut self, cfg: SpringCfg) {
        self.cfg = cfg;
    }
    /// Retarget and swap config together.
    pub fn to(&mut self, t: T, cfg: SpringCfg) {
        self.cfg = cfg;
        self.set_target(t);
    }
    /// Teleport and stop. Only for invisible layout corrections.
    pub fn jump(&mut self, t: T) {
        self.x = t.to_lanes();
        self.target = self.x;
        self.v = [0.0; LANES];
        self.moving = false;
    }
    /// Set position and velocity directly (e.g. a rebase between page slots).
    pub fn set_state(&mut self, x: T, v: T) {
        self.x = x.to_lanes();
        self.v = v.to_lanes();
        self.wake();
    }
    /// Kick: add `dv` to the velocity.
    pub fn impulse(&mut self, dv: T) {
        let dv = dv.to_lanes();
        for i in 0..T::DIM {
            self.v[i] += dv[i];
        }
        self.wake();
    }
    /// Finger owns the value: `x := at` exactly, velocity sampled at `t_ns`
    /// (motion-event time). The first hold stops the spring where it is.
    pub fn hold(&mut self, at: T, t_ns: i64) {
        self.x = at.to_lanes();
        self.target = self.x;
        self.v = [0.0; LANES];
        self.held.get_or_insert_with(VelocityTracker::default).push(t_ns, self.x);
    }
    /// Finger lifted at `t_ns`: `v := tracker estimate`, spring to `target`.
    pub fn release(&mut self, target: T, t_ns: i64) {
        if let Some(tr) = self.held.take() {
            self.v = tr.estimate(t_ns);
        }
        self.set_target(target);
    }
    /// Release with a velocity measured elsewhere (units/s).
    pub fn release_with(&mut self, target: T, v: T) {
        self.held = None;
        self.v = v.to_lanes();
        self.set_target(target);
    }

    fn wake(&mut self) {
        self.moving = true;
    }

    /// Advance with a ready propagator for this spring's (scaled) config.
    /// Returns whether it is still moving. Never allocates.
    #[inline]
    pub fn tick(&mut self, p: &Propagator) -> bool {
        self.tick_k(p, 1.0)
    }

    /// [`tick`](Self::tick) at time scale `time_k`: the rest speed is divided
    /// by it, so a 2× faster spring rests in half the time (not later).
    #[inline]
    pub fn tick_k(&mut self, p: &Propagator, time_k: f32) -> bool {
        if self.held.is_some() {
            return true;
        }
        if !self.moving {
            return false;
        }
        let (ex, ev) = self.unit.rest();
        let ev = ev / time_k.max(1e-3);
        let mut rest = true;
        for i in 0..T::DIM {
            let (d, v) = p.apply(self.x[i] - self.target[i], self.v[i]);
            self.x[i] = self.target[i] + d;
            self.v[i] = v;
            rest &= d.abs() < ex && v.abs() < ev;
        }
        if rest {
            self.x = self.target;
            self.v = [0.0; LANES];
            self.moving = false;
        }
        self.moving
    }

    /// Advance by `dt` seconds at time scale `time_k` (computes its own propagator).
    pub fn step(&mut self, dt: f32, time_k: f32) -> bool {
        let p = self.cfg.scaled(time_k).propagator(dt);
        self.tick_k(&p, time_k)
    }
}
