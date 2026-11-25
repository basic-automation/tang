//! Transition presets: functions of one progress `p` (0 = gone, 1 = present,
//! overshoot allowed) that produce paint-time properties only ([`Look`]).
//! gpui can't scale a subtree, so "grow" is a clip rect + child translate and
//! `scale` is for leaf elements (icons, images, a single quad) only.

use crate::animatable::{Animatable, Rect};
use crate::spring::SpringCfg;
use crate::tokens;

/// Direction content travels *in from*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    fn vec(self) -> (f32, f32) {
        match self {
            Dir::Up => (0.0, 1.0),
            Dir::Down => (0.0, -1.0),
            Dir::Left => (1.0, 0.0),
            Dir::Right => (-1.0, 0.0),
        }
    }
}

/// Paint-time properties for one element at a given `p`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub alpha: f32,
    /// Translation, dp.
    pub dx: f32,
    pub dy: f32,
    /// Clip to this rect (window dp), if any.
    pub clip: Option<Rect>,
    /// Leaf-only scale.
    pub scale: f32,
    /// Height multiplier (only `CollapseHeight`; the one preset that relayouts).
    pub height_k: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look { alpha: 1.0, dx: 0.0, dy: 0.0, clip: None, scale: 1.0, height_k: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transition {
    /// alpha = p.
    Fade,
    /// translate (1−p)·dp·dir·distance_scale; alpha = min(1, 2p).
    Slide(Dir, f32),
    /// Slide up from `dp` below, with alpha.
    Rise(f32),
    /// Clip rect lerps anchor → `to`; child translates from the anchor;
    /// alpha = smoothstep(0, 0.3, p).
    GrowFrom { anchor: Rect, to: Rect },
    /// Leaf scale from `from` to 1, with alpha.
    Scale(f32),
    /// Height × p (list removal only).
    CollapseHeight,
    /// Scrim alpha = max·p.
    Scrim(f32),
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Transition {
    /// The spring the preset is tuned for (Presence uses it).
    pub fn spring(&self) -> SpringCfg {
        match self {
            Transition::Fade | Transition::Scrim(_) => tokens::FADE,
            Transition::Slide(..) => tokens::SLIDE,
            Transition::Rise(_) | Transition::GrowFrom { .. } => tokens::LIFT,
            Transition::Scale(_) => tokens::HOLD,
            Transition::CollapseHeight => tokens::SETTLE,
        }
    }

    /// Exits use CLOSE unless the preset never overshoots anyway.
    pub fn exit_spring(&self) -> SpringCfg {
        match self {
            Transition::Fade | Transition::Scrim(_) => tokens::FADE,
            _ => tokens::CLOSE,
        }
    }

    /// Properties at `p`; `distance_scale` from [`MotionEnv`](crate::MotionEnv).
    pub fn look(&self, p: f32, distance_scale: f32) -> Look {
        let q = p.clamp(0.0, 1.0);
        match *self {
            Transition::Fade => Look { alpha: q, ..Look::default() },
            Transition::Slide(_, dp) | Transition::Rise(dp) => {
                let dir = if let Transition::Slide(d, _) = *self { d } else { Dir::Up };
                let (ux, uy) = dir.vec();
                let d = (1.0 - p) * dp * distance_scale;
                Look { alpha: (2.0 * q).min(1.0), dx: ux * d, dy: uy * d, ..Look::default() }
            }
            Transition::GrowFrom { anchor, to } => {
                let clip = Rect::lerp(anchor, to, p);
                Look {
                    alpha: smoothstep(0.0, 0.3, p),
                    dx: (anchor.x - to.x) * (1.0 - p),
                    dy: (anchor.y - to.y) * (1.0 - p),
                    clip: Some(clip),
                    ..Look::default()
                }
            }
            Transition::Scale(from) => Look { alpha: q, scale: from + (1.0 - from) * p, ..Look::default() },
            Transition::CollapseHeight => Look { height_k: q, alpha: q, ..Look::default() },
            Transition::Scrim(max) => Look { alpha: max * q, ..Look::default() },
        }
    }
}

/// Value crossfade: (old alpha, new alpha) at `p`; lay both out in a stack.
pub fn crossfade(p: f32) -> (f32, f32) {
    let q = p.clamp(0.0, 1.0);
    (1.0 - q, q)
}
