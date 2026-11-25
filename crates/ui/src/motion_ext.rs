//! Glue between `tang-motion` and gpui elements.

use std::time::Duration;

use gpui::{px, SpringConfig, Styled};
use tang_motion::{Look, SpringCfg};

/// Drop-in for `gpui::sampled_easing(cfg, eps)` backed by tang-motion: the
/// settle time comes from a per-thread cache (gpui searched it on every call)
/// and the curve is the exact spring response. `eps` is fixed at 0.001, the
/// only value Tang uses.
pub fn sampled_easing(cfg: SpringConfig, _eps: f32) -> (Duration, impl Fn(f32) -> f32 + Clone + 'static) {
    let s = tang_motion::sampled::cached(SpringCfg::new(cfg.stiffness, cfg.damping, cfg.mass));
    (s.duration(), move |x| s.ease(x))
}

/// Apply a transition [`Look`] to an absolutely or relatively positioned
/// element: alpha + translate (paint-time only; clip and leaf scale are the
/// caller's, since gpui can't scale a subtree).
pub fn apply_look<E: Styled>(el: E, l: &Look) -> E {
    el.opacity(l.alpha.clamp(0.0, 1.0)).left(px(l.dx)).top(px(l.dy))
}
