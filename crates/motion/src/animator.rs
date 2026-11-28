//! Per-view animation slots, ticked once per frame and read many times.
//!
//! Slots are allocated when a value is created (`spring`, `tween`) and reused
//! after `free`; `tick` itself never allocates. Propagators are cached per
//! (config, dt) in a fixed array, so at a steady refresh one `exp`/`sin`/`cos`
//! per distinct config per frame covers every spring in the view.

use core::marker::PhantomData;

use crate::animatable::Animatable;
use crate::clock::FrameClock;
use crate::env::MotionEnv;
use crate::spring::{Propagator, Spring, SpringCfg, Unit};
use crate::stats::trace;
use crate::tween::{Easing, Tween};

type Lanes = [f32; 4];
const CACHE: usize = 16; // > tokens::ALL (11): a full token mix never thrashes

/// Handle to a spring slot. Copy; read with [`Animator::get`].
pub struct SpringRef<T> {
    slot: u32,
    _t: PhantomData<fn() -> T>,
}
/// Handle to a tween slot.
pub struct TweenRef<T> {
    slot: u32,
    _t: PhantomData<fn() -> T>,
}
impl<T> Clone for SpringRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for SpringRef<T> {}
impl<T> Clone for TweenRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for TweenRef<T> {}
impl<T> core::fmt::Debug for SpringRef<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "SpringRef({})", self.slot)
    }
}
impl<T> core::fmt::Debug for TweenRef<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "TweenRef({})", self.slot)
    }
}

#[derive(Debug)]
pub struct Animator {
    springs: Vec<Option<Spring<Lanes>>>,
    tweens: Vec<Option<Tween<Lanes>>>,
    cache: [(SpringCfg, u32, Propagator); CACHE],
    cache_n: usize,
    last_frame: Option<u64>,
    moving: u32,
    /// Scaled seconds ticked so far (closed-form staggers read it).
    time: f32,
    /// Keep reporting "moving" until `time` passes this (closed-form children
    /// that lag their parent spring, e.g. a stagger tail).
    awake_until: f32,
}

impl Default for Animator {
    fn default() -> Self {
        Self::with_capacity(16, 8)
    }
}

fn lanes<T: Animatable>(v: T) -> Lanes {
    v.to_lanes()
}

impl Animator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-size slots so creating values never reallocates in steady state.
    pub fn with_capacity(springs: usize, tweens: usize) -> Self {
        let zero = (SpringCfg::new(0.0, 0.0, 1.0), u32::MAX, Propagator { a: [[1.0, 0.0], [0.0, 1.0]] });
        Animator {
            springs: Vec::with_capacity(springs),
            tweens: Vec::with_capacity(tweens),
            cache: [zero; CACHE],
            cache_n: 0,
            last_frame: None,
            moving: 0,
            time: 0.0,
            awake_until: 0.0,
        }
    }

    // ---- creation ---------------------------------------------------------

    pub fn spring<T: Animatable>(&mut self, at: T, cfg: SpringCfg, unit: Unit) -> SpringRef<T> {
        let s = Spring::<Lanes>::new(lanes(at), cfg, unit);
        let slot = match self.springs.iter().position(Option::is_none) {
            Some(i) => {
                self.springs[i] = Some(s);
                i
            }
            None => {
                self.springs.push(Some(s));
                self.springs.len() - 1
            }
        };
        SpringRef { slot: slot as u32, _t: PhantomData }
    }

    pub fn tween<T: Animatable>(&mut self, at: T) -> TweenRef<T> {
        let t = Tween::<Lanes>::new(lanes(at));
        let slot = match self.tweens.iter().position(Option::is_none) {
            Some(i) => {
                self.tweens[i] = Some(t);
                i
            }
            None => {
                self.tweens.push(Some(t));
                self.tweens.len() - 1
            }
        };
        TweenRef { slot: slot as u32, _t: PhantomData }
    }

    pub fn free<T>(&mut self, r: SpringRef<T>) {
        if let Some(s) = self.springs.get_mut(r.slot as usize) {
            *s = None;
        }
    }
    pub fn free_tween<T>(&mut self, r: TweenRef<T>) {
        if let Some(s) = self.tweens.get_mut(r.slot as usize) {
            *s = None;
        }
    }

    // ---- access -----------------------------------------------------------

    fn s(&self, slot: u32) -> &Spring<Lanes> {
        self.springs[slot as usize].as_ref().expect("freed SpringRef")
    }
    fn s_mut(&mut self, slot: u32) -> &mut Spring<Lanes> {
        self.springs[slot as usize].as_mut().expect("freed SpringRef")
    }

    pub fn get<T: Animatable>(&self, r: SpringRef<T>) -> T {
        T::from_lanes(self.s(r.slot).get())
    }
    pub fn velocity<T: Animatable>(&self, r: SpringRef<T>) -> T {
        T::from_lanes(self.s(r.slot).velocity())
    }
    pub fn target<T: Animatable>(&self, r: SpringRef<T>) -> T {
        T::from_lanes(self.s(r.slot).target())
    }
    pub fn is_moving<T>(&self, r: SpringRef<T>) -> bool {
        self.s(r.slot).is_moving()
    }
    pub fn set_target<T: Animatable>(&mut self, r: SpringRef<T>, t: T) {
        self.s_mut(r.slot).set_target(lanes(t));
    }
    pub fn to<T: Animatable>(&mut self, r: SpringRef<T>, t: T, cfg: SpringCfg) {
        self.s_mut(r.slot).to(lanes(t), cfg);
    }
    pub fn with<T>(&mut self, r: SpringRef<T>, cfg: SpringCfg) {
        self.s_mut(r.slot).with(cfg);
    }
    pub fn jump<T: Animatable>(&mut self, r: SpringRef<T>, t: T) {
        self.s_mut(r.slot).jump(lanes(t));
    }
    pub fn set_state<T: Animatable>(&mut self, r: SpringRef<T>, x: T, v: T) {
        self.s_mut(r.slot).set_state(lanes(x), lanes(v));
    }
    pub fn impulse<T: Animatable>(&mut self, r: SpringRef<T>, dv: T) {
        self.s_mut(r.slot).impulse(lanes(dv));
    }
    pub fn hold<T: Animatable>(&mut self, r: SpringRef<T>, at: T, t_ns: i64) {
        self.s_mut(r.slot).hold(lanes(at), t_ns);
    }
    pub fn release<T: Animatable>(&mut self, r: SpringRef<T>, target: T, t_ns: i64) {
        self.s_mut(r.slot).release(lanes(target), t_ns);
    }
    pub fn release_with<T: Animatable>(&mut self, r: SpringRef<T>, target: T, v: T) {
        self.s_mut(r.slot).release_with(lanes(target), lanes(v));
    }

    pub fn tween_get<T: Animatable>(&self, r: TweenRef<T>) -> T {
        T::from_lanes(self.tweens[r.slot as usize].as_ref().expect("freed TweenRef").get())
    }
    pub fn tween_to<T: Animatable>(&mut self, r: TweenRef<T>, to: T, dur_ms: u32, ease: Easing) {
        self.tweens[r.slot as usize].as_mut().expect("freed TweenRef").to(lanes(to), dur_ms, ease);
    }
    pub fn tween_jump<T: Animatable>(&mut self, r: TweenRef<T>, to: T) {
        self.tweens[r.slot as usize].as_mut().expect("freed TweenRef").jump(lanes(to));
    }
    pub fn tween_moving<T>(&self, r: TweenRef<T>) -> bool {
        self.tweens[r.slot as usize].as_ref().is_some_and(|t| t.is_moving())
    }

    // ---- frame --------------------------------------------------------------

    fn propagator(&mut self, cfg: SpringCfg, dt: f32) -> Propagator {
        let bits = dt.to_bits();
        for e in &self.cache[..self.cache_n.min(CACHE)] {
            if e.1 == bits && e.0 == cfg {
                return e.2;
            }
        }
        let p = cfg.propagator(dt);
        self.cache[self.cache_n % CACHE] = (cfg, bits, p);
        self.cache_n += 1;
        p
    }

    /// Step every slot once for this frame. Idempotent per `frame_index`.
    /// Returns how many values are still moving (report it to the clock).
    pub fn tick(&mut self, clock: &FrameClock, env: &MotionEnv) -> u32 {
        self.tick_dt(clock.frame_index(), clock.dt(), env)
    }

    /// [`tick`](Self::tick) with an explicit frame index and dt (tests, legacy loops).
    pub fn tick_dt(&mut self, frame: u64, dt: f32, env: &MotionEnv) -> u32 {
        if self.last_frame == Some(frame) {
            return self.moving;
        }
        let _s = trace::section(c"tang:anim_tick");
        self.last_frame = Some(frame);
        let k = env.time_scale();
        let mut moving = 0;
        for i in 0..self.springs.len() {
            let Some(s) = self.springs[i].as_ref() else { continue };
            if !s.is_moving() {
                continue;
            }
            let cfg = s.cfg().scaled(k);
            let p = self.propagator(cfg, dt);
            if self.springs[i].as_mut().unwrap().tick_k(&p, k) {
                moving += 1;
            }
        }
        let tdt = dt / k;
        for t in self.tweens.iter_mut().flatten() {
            if t.tick(tdt) {
                moving += 1;
            }
        }
        self.time += tdt;
        if self.time < self.awake_until {
            moving += 1;
        }
        self.moving = moving;
        trace::counter(c"tang:active_anims", moving as i64);
        moving
    }

    /// Values still moving after the last tick (plus any woken since).
    pub fn moving(&self) -> u32 {
        self.springs.iter().flatten().filter(|s| s.is_moving()).count() as u32
            + self.tweens.iter().flatten().filter(|t| t.is_moving()).count() as u32
            + (self.time < self.awake_until) as u32
    }

    /// Scaled seconds ticked so far (time-scale aware: 2x animator scale = half as fast).
    pub fn time(&self) -> f32 {
        self.time
    }

    /// Keep frames coming for `secs` more scaled seconds (stagger tails).
    pub fn keep_awake(&mut self, secs: f32) {
        self.awake_until = self.awake_until.max(self.time + secs);
    }
}
