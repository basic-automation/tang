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
    /// Height multiplier (`CollapseHeight`, `Pattern::Item`; the presets that relayout).
    pub height_k: f32,
    /// Wrapper size progress for grow-from-anchor (`Pattern::Popover`): see [`Look::size`].
    pub size_t: f32,
}

impl Look {
    /// Wrapper size lerped `from → to` by `size_t` (P3 / P4 wrapper size).
    pub fn size(&self, from: [f32; 2], to: [f32; 2]) -> [f32; 2] {
        [from[0] + (to[0] - from[0]) * self.size_t, from[1] + (to[1] - from[1]) * self.size_t]
    }
}

impl Default for Look {
    fn default() -> Self {
        Look { alpha: 1.0, dx: 0.0, dy: 0.0, clip: None, scale: 1.0, height_k: 1.0, size_t: 1.0 }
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

/// Popover anchor corner (motion-entrances P3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The motion-entrances patterns (docs/specs/motion-entrances.md §3), by the
/// same names, so sites map 1:1. Each knows its in/out springs and its look;
/// `Custom` wraps a raw [`Transition`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pattern {
    /// P1 page push: in tx dir·48 → 0 (PAGE); out tx 0 → dir·32, α → 0 (CLOSE×0.6).
    Push { dir: i8 },
    /// P2 sheet rise: in ty +96 → 0, α over the first 40 % (SLIDE); out ty → +64 (CLOSE×0.6).
    Sheet,
    /// P3 popover: grow from the anchor + ty 8 → 0 (LIFT); out shrink to 60 % (CLOSE×0.6).
    Popover { anchor: Corner },
    /// P4 list item: height 0 → h (GROW), content α/ty in the second half; out α + tx −16, then height.
    Item,
    /// P5/P9 swap: in α, ty +8 → 0 (FADE); out α, ty −8 (CLOSE×0.5).
    Swap,
    /// P8 toast / line / banner: ty +8 → 0 (LAUNCH, α clamped); out CLOSE×0.6.
    Toast,
    /// P8 dot / badge: leaf scale 0 → 1 (LAUNCH); out scale → 0.6 (CLOSE×0.5).
    Dot,
    /// P8 ring: α (LIFT); out CLOSE.
    Ring,
    /// P7 scrim at `max` α (FADE in, CLOSE×0.6 out with the content).
    Scrim(f32),
    /// P6 async image: α (FADE×0.5), icons scale 0.92 → 1; out CLOSE×0.5.
    Image,
    Custom(Transition),
}

impl From<Transition> for Pattern {
    fn from(t: Transition) -> Self {
        Pattern::Custom(t)
    }
}

impl Pattern {
    pub fn enter_spring(&self) -> SpringCfg {
        match self {
            Pattern::Push { .. } => tokens::PAGE,
            Pattern::Sheet => tokens::SLIDE,
            Pattern::Popover { .. } | Pattern::Ring => tokens::LIFT,
            Pattern::Item => tokens::GROW,
            Pattern::Swap | Pattern::Scrim(_) => tokens::FADE,
            Pattern::Toast | Pattern::Dot => tokens::LAUNCH,
            Pattern::Image => tokens::FADE.faster(0.5),
            Pattern::Custom(t) => t.spring(),
        }
    }

    pub fn exit_spring(&self) -> SpringCfg {
        match self {
            Pattern::Push { .. } | Pattern::Sheet | Pattern::Popover { .. } | Pattern::Toast | Pattern::Scrim(_) => tokens::CLOSE.faster(0.6),
            Pattern::Swap | Pattern::Dot | Pattern::Image => tokens::CLOSE.faster(0.5),
            // Height collapse is layout: GROW (content fades in the first half of it).
            Pattern::Item => tokens::GROW,
            Pattern::Ring => tokens::CLOSE,
            Pattern::Custom(t) => t.exit_spring(),
        }
    }

    /// Look at `p` (0 gone … 1 shown). `exiting` picks the exit geometry
    /// (exits travel less). `rm` = reduce-motion path: α only (heights and
    /// wrapper sizes still follow `p`, so layout never jumps).
    pub fn look(&self, p: f32, exiting: bool, rm: bool, distance_scale: f32) -> Look {
        let q = p.clamp(0.0, 1.0);
        let r = 1.0 - p;
        let ds = distance_scale;
        if rm {
            let a = match self {
                Pattern::Scrim(max) => max * q,
                _ => q,
            };
            let item = matches!(self, Pattern::Item | Pattern::Custom(Transition::CollapseHeight));
            return Look { alpha: a, height_k: if item { q } else { 1.0 }, size_t: q, ..Look::default() };
        }
        match *self {
            Pattern::Push { dir } => {
                let d = dir.signum() as f32 * if exiting { 32.0 } else { 48.0 };
                Look { alpha: q, dx: d * r * ds, ..Look::default() }
            }
            Pattern::Sheet => {
                if exiting {
                    Look { alpha: q, dy: 64.0 * r * ds, ..Look::default() }
                } else {
                    Look { alpha: (q / 0.4).min(1.0), dy: 96.0 * r * ds, ..Look::default() }
                }
            }
            Pattern::Popover { anchor } => {
                let sgn = match anchor {
                    Corner::TopLeft | Corner::TopRight => -1.0,
                    _ => 1.0,
                };
                if exiting {
                    Look { alpha: q, size_t: 0.6 + 0.4 * p, ..Look::default() }
                } else {
                    Look { alpha: q, dy: sgn * 8.0 * r * ds, size_t: p, ..Look::default() }
                }
            }
            Pattern::Item => {
                if exiting {
                    // Content leaves in the first half, then the slot closes.
                    let c = smoothstep(0.5, 1.0, p);
                    Look { alpha: c, dx: -16.0 * (1.0 - c) * ds, height_k: q, ..Look::default() }
                } else {
                    let c = smoothstep(0.5, 1.0, p);
                    Look { alpha: c, dy: 8.0 * (1.0 - c) * ds, height_k: q, ..Look::default() }
                }
            }
            Pattern::Swap => Look { alpha: q, dy: if exiting { -8.0 } else { 8.0 } * r * ds, ..Look::default() },
            Pattern::Toast => Look { alpha: q, dy: 8.0 * r * ds, ..Look::default() },
            Pattern::Dot => Look { alpha: q, scale: if exiting { 0.6 + 0.4 * p } else { p.max(0.0) }, ..Look::default() },
            Pattern::Ring => Look { alpha: q, ..Look::default() },
            Pattern::Scrim(max) => Look { alpha: max * q, ..Look::default() },
            Pattern::Image => Look { alpha: q, scale: if exiting { 1.0 } else { 0.92 + 0.08 * p }, ..Look::default() },
            Pattern::Custom(t) => t.look(p, ds),
        }
    }
}
