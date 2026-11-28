//! Shared-element rect morph: a proxy flies from one place to another while
//! the source and destination are hidden (alpha 0).

use crate::animatable::Rect;
use crate::animator::{Animator, SpringRef};
use crate::spring::{SpringCfg, Unit};

#[derive(Clone, Copy, Debug)]
pub struct SharedElement {
    pub rect: SpringRef<Rect>,
    pub radius: SpringRef<f32>,
    active: bool,
}

impl SharedElement {
    pub fn new(a: &mut Animator, at: Rect, radius: f32, cfg: SpringCfg) -> Self {
        SharedElement { rect: a.spring(at, cfg, Unit::Dp), radius: a.spring(radius, cfg, Unit::Dp), active: false }
    }
    /// Start a flight. Mid-flight calls keep the current rect and velocity.
    pub fn fly(&mut self, a: &mut Animator, from: Option<Rect>, to: Rect, to_radius: f32, cfg: SpringCfg) {
        if let (Some(f), false) = (from, self.active) {
            a.jump(self.rect, f);
        }
        a.to(self.rect, to, cfg);
        a.to(self.radius, to_radius, cfg);
        self.active = true;
    }
    /// The destination moved (e.g. a folder slot reflowed).
    pub fn retarget(&mut self, a: &mut Animator, to: Rect) {
        a.set_target(self.rect, to);
    }
    /// True while the proxy should be drawn (and the endpoints hidden).
    pub fn in_flight(&mut self, a: &Animator) -> bool {
        if self.active && !a.is_moving(self.rect) && !a.is_moving(self.radius) {
            self.active = false;
        }
        self.active
    }
    pub fn rect(&self, a: &Animator) -> Rect {
        a.get(self.rect)
    }
    pub fn corner(&self, a: &Animator) -> f32 {
        a.get(self.radius)
    }
}
