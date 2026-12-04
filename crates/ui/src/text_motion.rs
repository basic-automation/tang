//! Shared Text field motion tokens (design/tools/forms.py `text_field_unified`):
//! one set for Boxed, Pill and Command, so every field focuses, errs and
//! shows its menu the same way.

/// Focus / blur: border, halo and caret crossfade.
pub const FOCUS_MS: u64 = 120;
/// Focus level spring (stiffness, damping, mass): critically damped with
/// omega = 77 /s, so it settles within ~FOCUS_MS (9.2 / omega) and never
/// overshoots. A spring, not a timed fade, so it persists across renders:
/// first sight rests at the current state and focus/blur retarget from
/// wherever the level is.
pub const FOCUS_LEVEL: (f32, f32, f32) = (77.0 * 77.0, 2.0 * 77.0, 1.0);
/// Halo width outside the 2 dp accent focus border (accent at 18 %).
pub const HALO: f32 = 4.0;
/// 18 % of 255.
pub const HALO_ALPHA: u8 = 46;
/// Error: danger border + helper fade in.
pub const ERROR_MS: u64 = 120;
/// Error head shake: the pill's no-match shake at half travel.
pub const ERROR_SHAKE_SCALE: f32 = 0.5;
/// Selection toolbar and long-press popup: one menu motion.
pub const MENU_IN_MS: u64 = 180;
pub const MENU_OUT_MS: u64 = 120;
pub const MENU_RISE: f32 = 4.0;
pub const MENU_SCALE_FROM: f32 = 0.9;

/// Sideways offset of the error shake at progress `v` (0..1 over
/// `pill::motion::WIGGLE_MS`): one head shake at half travel.
pub fn error_shake(v: f32) -> f32 {
    crate::pill::head_shake(v) * ERROR_SHAKE_SCALE
}

/// Menu presence `p` (0..1) -> (opacity, scale, rise in dp still to travel).
pub fn menu_motion(p: f32) -> (f32, f32, f32) {
    let p = p.clamp(0.0, 1.0);
    (p, MENU_SCALE_FROM + (1.0 - MENU_SCALE_FROM) * p, MENU_RISE * (1.0 - p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_motion_ends() {
        assert_eq!(menu_motion(0.0), (0.0, MENU_SCALE_FROM, MENU_RISE));
        assert_eq!(menu_motion(1.0), (1.0, 1.0, 0.0));
    }

    #[test]
    fn error_shake_is_half_the_miss_shake() {
        for i in 0..=20 {
            let v = i as f32 / 20.0;
            assert!((error_shake(v) - crate::pill::head_shake(v) * 0.5).abs() < 1e-6);
        }
        assert!(error_shake(0.0).abs() < 1e-3 && error_shake(1.0).abs() < 1e-3);
    }
}

/// Key wave: every keystroke ripples the field's own shape (Boxed r12, Pill
/// and Command r24) with the button ripple's envelope (`menu::ripple_env`,
/// 360 ms), as a sine running along the outline, displacing it along its
/// normal by up to KEY_WAVE_A dp. Waves fit the perimeter at ~KEY_WAVE_LEN dp
/// each, so a short and a wide field ripple alike. Starts and settles on the
/// plain shape: no step.
pub const KEY_WAVE_A: f32 = 2.0;
pub const KEY_WAVE_LEN: f32 = 48.0;
const KEY_WAVE_SAMPLES: usize = 144;

/// Point and outward normal at arc length `s` on a rounded rect `w`×`h`, radius `r`.
fn rrect_at(w: f32, h: f32, r: f32, s: f32) -> ((f32, f32), (f32, f32)) {
    use std::f32::consts::FRAC_PI_2;
    let (sw, sh, a) = (w - 2.0 * r, h - 2.0 * r, FRAC_PI_2 * r);
    let mut s = s;
    // top, TR arc, right, BR arc, bottom, BL arc, left, TL arc
    let segs: [(f32, u8); 8] = [(sw, 0), (a, 1), (sh, 2), (a, 3), (sw, 4), (a, 5), (sh, 6), (a, 7)];
    for (len, k) in segs {
        if s <= len || k == 7 {
            let arc = |cx: f32, cy: f32, start: f32| {
                let th = start + if r > 0.0 { s / r } else { 0.0 };
                ((cx + r * th.cos(), cy + r * th.sin()), (th.cos(), th.sin()))
            };
            return match k {
                0 => ((r + s, 0.0), (0.0, -1.0)),
                1 => arc(w - r, r, -FRAC_PI_2),
                2 => ((w, r + s), (1.0, 0.0)),
                3 => arc(w - r, h - r, 0.0),
                4 => ((w - r - s, h), (0.0, 1.0)),
                5 => arc(r, h - r, FRAC_PI_2),
                6 => ((0.0, h - r - s), (-1.0, 0.0)),
                _ => arc(r, r, std::f32::consts::PI),
            };
        }
        s -= len;
    }
    ((0.0, 0.0), (0.0, -1.0))
}

/// The field's shape waving `t` s into a keystroke: `fill`, plus an inside
/// `stroke` (colour, width) when the style has a border.
pub fn key_wave(fill: gpui::Rgba, stroke: Option<(gpui::Rgba, f32)>, radius: f32, t: f32) -> gpui::Canvas<()> {
    use gpui::{point, px};
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let r = radius.min(w / 2.0).min(h / 2.0);
            let per = 2.0 * (w - 2.0 * r) + 2.0 * (h - 2.0 * r) + std::f32::consts::TAU * r;
            if per <= 0.0 {
                return;
            }
            let waves = (per / KEY_WAVE_LEN).round().max(3.0);
            let amp = KEY_WAVE_A * crate::menu::ripple_env(t);
            let phi = std::f32::consts::TAU * 3.0 * t;
            let path = |inset: f32, mut pb: gpui::PathBuilder| {
                for k in 0..=KEY_WAVE_SAMPLES {
                    let s = per * k as f32 / KEY_WAVE_SAMPLES as f32;
                    let ((x, y), (nx, ny)) = rrect_at(w, h, r, s % per);
                    let d = amp * (std::f32::consts::TAU * waves * s / per + phi).sin() - inset;
                    let p = point(b.origin.x + px(x + nx * d), b.origin.y + px(y + ny * d));
                    if k == 0 { pb.move_to(p) } else { pb.line_to(p) }
                }
                pb.close();
                pb.build()
            };
            if fill.a > 0.0 {
                if let Ok(p) = path(0.0, gpui::PathBuilder::fill()) {
                    window.paint_path(p, fill);
                }
            }
            if let Some((c, sw)) = stroke.filter(|(c, _)| c.a > 0.0) {
                if let Ok(p) = path(sw / 2.0, gpui::PathBuilder::stroke(px(sw))) {
                    window.paint_path(p, c);
                }
            }
        },
    )
}
