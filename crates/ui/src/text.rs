//! Rem sizing: the window's rem is 16 dp × the system font scale (Android's
//! `Configuration.fontScale`), set every frame with `Window::set_rem_size`, and
//! text sizes are written in rems ([`rem`]: a design size from the 7-style ramp
//! (34, 24, 18, 16, 12, 10, 9) divided by 16). Everything sized in rems (text,
//! and GPUI's rem-based spacing helpers) follows the system font size; sizes in
//! `px` (icons, touch targets, fixed row heights) do not.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{div, px, rems, IntoElement, ParentElement, Pixels, Rems, SharedString, Styled};
use launcher_theme::Rgb;

use crate::{c, ca};

static FONT_SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

/// Set from Android's `Configuration.fontScale` (read on start and resume).
pub fn set_font_scale(scale: f32) {
    let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    FONT_SCALE.store(s.to_bits(), Ordering::Relaxed);
}

pub fn font_scale() -> f32 {
    f32::from_bits(FONT_SCALE.load(Ordering::Relaxed))
}

/// Base rem in dp at font scale 1.
pub const REM_DP: f32 = 16.0;

/// The window rem for the current system font scale; the app sets it with
/// `window.set_rem_size(tang_ui::rem_size())` each frame.
pub fn rem_size() -> Pixels {
    px(REM_DP * font_scale())
}

/// A design size `n` (dp at font scale 1) as rems, so it follows the system font size.
pub fn rem(n: f32) -> Rems {
    rems(n / REM_DP)
}

/// App label on the wallpaper, as the GrapheneOS launcher draws it: plain text,
/// no chip, made legible by a soft dark copy 1 dp below-right. Size `size` is
/// in design dp and follows the system font scale.
pub fn label_text(text: impl Into<SharedString>, size: f32, color: Rgb, shadow: Rgb) -> impl IntoElement {
    let text: SharedString = text.into();
    div()
        .relative()
        .text_size(rem(size))
        .whitespace_nowrap()
        .child(div().absolute().top(px(1.0)).left(px(1.0)).text_color(ca(shadow, 0xb0)).child(text.clone()))
        .child(div().relative().text_color(c(color)).child(text))
}
