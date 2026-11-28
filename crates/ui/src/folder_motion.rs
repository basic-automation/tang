//! Folder grow (motion-polish item 3): the card grows out of the folder
//! icon's own box as a clipped rect, the preview apps fly to their cells,
//! and close runs the same path back, faster. gpui can't scale a subtree,
//! so everything here is rect lerps, translates, alphas and face scales;
//! `p` is the folder spring (0 = icon, 1 = card) and may overshoot.

use crate::icon::motion::STAGGER_CAP;
use crate::icon::TileFx;

/// Card corner radius, dp.
pub const CARD_RADIUS: f32 = 20.0;
/// Folder face corner radius as a fraction of the icon.
pub const FACE_RADIUS: f32 = 0.3;
/// Shadow the open card drops into, dp.
pub const SHADOW_DROP: f32 = 4.0;
/// Rise of the non-preview apps, dp.
pub const CHILD_RISE: f32 = 6.0;
/// Per-child stagger in p units, and the window children fill.
const CHILD_STEP: f32 = 0.06;
const CHILD_END: f32 = 0.7;
/// Icon puff length, ms, and height.
pub const PUFF_MS: f32 = 240.0;
pub const PUFF: f32 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

fn lerp(a: f32, b: f32, p: f32) -> f32 {
    a + (b - a) * p
}

/// Rect `p` of the way from `a` (the icon) to `b` (the card); p < 0 clamps
/// to `a` so a close's undershoot never draws smaller than the icon.
pub fn lerp_rect(a: Rect, b: Rect, p: f32) -> Rect {
    let p = p.max(0.0);
    Rect { x: lerp(a.x, b.x, p), y: lerp(a.y, b.y, p), w: lerp(a.w, b.w, p), h: lerp(a.h, b.h, p) }
}

/// Corner radius between the face's (`icon·0.3`) and the card's.
pub fn lerp_radius(icon: f32, p: f32) -> f32 {
    lerp(icon * FACE_RADIUS, CARD_RADIUS, p.max(0.0))
}

/// Hard shadow under the card: drops in over the last 10 % of the open.
pub fn shadow_drop(p: f32) -> f32 {
    SHADOW_DROP * ((p - 0.9) / 0.1).clamp(0.0, 1.0)
}

/// Open progress of child `k` (stagger capped at 8): 1 by p = 0.7.
pub fn child_p(p: f32, k: usize) -> f32 {
    let k = k.min(STAGGER_CAP) as f32 * CHILD_STEP;
    ((p - k) / (CHILD_END - k)).clamp(0.0, 1.0)
}

/// Close progress of every child: arrives home before the rect lands.
pub fn close_q(p: f32) -> f32 {
    (p / CHILD_END).clamp(0.0, 1.0)
}

/// Preview app `k` (< 4) in flight: from its 2×2 slot centre at face scale
/// `mini/icon` to its cell centre at scale 1. Offsets are relative to the
/// cell centre; `pk` = 1 is identity.
pub fn fly(pk: f32, slot: (f32, f32), cell: (f32, f32), mini: f32, icon: f32) -> TileFx {
    let q = 1.0 - pk.clamp(0.0, 1.0);
    TileFx {
        dx: (slot.0 - cell.0) * q,
        dy: (slot.1 - cell.1) * q,
        alpha: 1.0,
        face_scale: lerp(1.0, mini / icon.max(1.0), q),
    }
}

/// Centre of preview slot `k` (0..4) in a face of size `icon` centred at `c`.
pub fn preview_slot(c: (f32, f32), k: usize, icon: f32) -> (f32, f32) {
    let mini = preview_mini(icon);
    let step = mini + 2.0;
    let (col, row) = ((k % 2) as f32, (k / 2) as f32);
    (c.0 + (col - 0.5) * step, c.1 + (row - 0.5) * step)
}

/// The preview's mini icon size (no 2×2 under 40 dp: 0).
pub fn preview_mini(icon: f32) -> f32 {
    if icon < 40.0 { 0.0 } else { ((icon - 12.0) / 2.0).floor() }
}

/// Non-preview child: rise and fade in by its progress.
pub fn rise(pk: f32) -> TileFx {
    let pk = pk.clamp(0.0, 1.0);
    TileFx { dy: CHILD_RISE * (1.0 - pk), alpha: pk, ..Default::default() }
}

/// Icon puff face scale, `t_ms` after the tap, motion scale `k`.
pub fn puff(t_ms: f32, k: f32) -> f32 {
    let k = crate::menu::shorten(k);
    let x = (t_ms / k / PUFF_MS).clamp(0.0, 1.0);
    1.0 + PUFF * (std::f32::consts::PI * x).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = Rect { x: 10.0, y: 500.0, w: 56.0, h: 56.0 };
    const B: Rect = Rect { x: 24.0, y: 200.0, w: 360.0, h: 300.0 };

    #[test]
    fn rect_lerp() {
        assert_eq!(lerp_rect(A, B, 0.0), A);
        assert_eq!(lerp_rect(A, B, 1.0), B);
        assert_eq!(lerp_rect(A, B, -0.01), A);
        assert!((lerp_radius(56.0, 0.5) - (56.0 * 0.3 + 20.0) / 2.0).abs() < 1e-4);
    }

    #[test]
    fn shadow() {
        assert_eq!(shadow_drop(0.89), 0.0);
        assert_eq!(shadow_drop(1.0), 4.0);
    }

    #[test]
    fn flight() {
        let (slot, cell, mini, icon) = ((40.0, 520.0), (100.0, 260.0), 22.0, 56.0);
        let f = fly(0.0, slot, cell, mini, icon);
        assert_eq!((cell.0 + f.dx, cell.1 + f.dy), slot);
        assert!((f.face_scale - mini / icon).abs() < 1e-6);
        assert!(fly(1.0, slot, cell, mini, icon).is_identity());
    }

    #[test]
    fn children() {
        assert_eq!(child_p(0.7, 0), 1.0);
        assert!(child_p(0.69, 0) < 1.0);
        assert_eq!(child_p(0.5, 9), child_p(0.5, 8));
        // Continuous in p.
        for k in 0..10 {
            let mut last = 0.0;
            for i in 0..=1000 {
                let v = child_p(i as f32 / 1000.0, k);
                assert!((v - last).abs() < 0.01, "k {k} jump at {i}");
                last = v;
            }
        }
        assert_eq!(close_q(0.0), 0.0);
        assert_eq!(close_q(0.7), 1.0);
        assert_eq!(close_q(0.9), 1.0);
    }

    #[test]
    fn puff_curve() {
        assert_eq!(puff(0.0, 1.0), 1.0);
        assert!((puff(240.0, 1.0) - 1.0).abs() < 1e-5);
        assert!((puff(120.0, 1.0) - 1.08).abs() < 1e-5);
        assert!((puff(240.0, 2.0) - 1.08).abs() < 1e-5);
        // Reduce motion shortens (0.25x floor), never cuts.
        assert!((puff(30.0, 0.0) - 1.08).abs() < 1e-5);
    }
}
