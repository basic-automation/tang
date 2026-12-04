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
