//! Rem sizing: the window's rem is 16 dp × the system font scale (Android's
//! `Configuration.fontScale`), set every frame with `Window::set_rem_size`, and
//! text sizes are written in rems ([`rem`]: a design size from the 7-style ramp
//! (34, 24, 18, 16, 12, 10, 9) divided by 16). Everything sized in rems (text,
//! and GPUI's rem-based spacing helpers) follows the system font size; sizes in
//! `px` (icons, touch targets, fixed row heights) do not.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{div, px, rems, Font, FontWeight, IntoElement, ParentElement, Pixels, Rems, SharedString, Styled, TextRun, Window};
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
        .font_family(Type::P.family())
        .font_weight(Type::P.weight())
        .text_size(rem(size))
        .whitespace_nowrap()
        .child(div().absolute().top(px(1.0)).left(px(1.0)).text_color(ca(shadow, 0xb0)).child(text.clone()))
        .child(div().relative().text_color(c(color)).child(text))
}

/// The 7-style type ramp (design/tools/lib.py TYPE): H1 Shrikhand 34, H2–H4
/// Righteous 24/18/16, P/Details/Label DM Mono 12/10/9. Label is drawn in
/// capitals; its +20% tracking waits for letter spacing in the GPUI fork
/// (none today), so it is caps only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    H1,
    H2,
    H3,
    H4,
    P,
    Details,
    Label,
}

impl Type {
    /// Design size in dp at font scale 1.
    pub fn size(self) -> f32 {
        match self {
            Type::H1 => 34.0,
            Type::H2 => 24.0,
            Type::H3 => 18.0,
            Type::H4 => 16.0,
            Type::P => 12.0,
            Type::Details => 10.0,
            Type::Label => 9.0,
        }
    }

    /// Bundled family (registered by the app at launch).
    pub fn family(self) -> &'static str {
        match self {
            Type::H1 => "Shrikhand",
            Type::H2 | Type::H3 | Type::H4 => "Righteous",
            Type::P | Type::Details | Type::Label => "DM Mono",
        }
    }

    /// All three faces ship one weight.
    pub fn weight(self) -> FontWeight {
        FontWeight::NORMAL
    }

    /// Whether the text is set in capitals ([`Type::text`] applies it).
    pub fn caps(self) -> bool {
        self == Type::Label
    }

    /// The string as this style draws it (Label: upper case).
    pub fn text(self, s: &str) -> String {
        if self.caps() { s.to_uppercase() } else { s.to_string() }
    }

    /// The text run GPUI shapes this style with, for measuring.
    pub fn run(self, len: usize) -> TextRun {
        TextRun {
            len,
            font: Font { weight: self.weight(), ..gpui::font(self.family()) },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }
}

/// Applies a ramp style: family, weight and rem size.
pub trait TypeExt: Styled + Sized {
    fn ty(self, t: Type) -> Self {
        self.font_family(t.family()).font_weight(t.weight()).text_size(rem(t.size()))
    }
}
impl<E: Styled> TypeExt for E {}

/// Drawn width (logical px) of `text` in style `ty` at the current rem (so the
/// font scale is included). Label is measured in capitals. Empty -> 0.
pub fn measure(window: &Window, text: &str, ty: Type) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let s = ty.text(text);
    let size = rem(ty.size()).to_pixels(window.rem_size());
    let run = ty.run(s.len());
    let line = window.text_system().shape_line(SharedString::from(s), size, &[run], None);
    line.width.into()
}

/// Like [`measure`] but without a window (tile builders only hold an `App`):
/// the sum of glyph advances of `text` in style `ty` at [`rem_size`]. Exact for
/// DM Mono (monospace, no kerning); within kerning of shaping otherwise.
/// Characters the face lacks are measured in the fallback face GPUI resolves.
pub fn measure_cx(ts: &gpui::TextSystem, text: &str, ty: Type) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let size = rem(ty.size()).to_pixels(rem_size());
    let id = ts.resolve_font(&Font { weight: ty.weight(), ..gpui::font(ty.family()) });
    ty.text(text).chars().map(|ch| ts.advance(id, size, ch).map(|a| f32::from(a.width)).unwrap_or(f32::from(size) * 0.6)).sum()
}

/// Whether a grid label in style P fits a `cell_w` cell: its width plus the
/// 1 dp shadow offset of [`label_text`]. Never ellipsized: the caller falls
/// back to the first word, then to no label.
pub fn label_fits(width: f32, cell_w: f32) -> bool {
    width + 1.0 <= cell_w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_matches_design() {
        let all = [Type::H1, Type::H2, Type::H3, Type::H4, Type::P, Type::Details, Type::Label];
        let sizes: Vec<f32> = all.iter().map(|t| t.size()).collect();
        assert_eq!(sizes, vec![34.0, 24.0, 18.0, 16.0, 12.0, 10.0, 9.0]);
        assert_eq!(Type::H1.family(), "Shrikhand");
        assert_eq!(Type::H3.family(), "Righteous");
        assert_eq!(Type::Details.family(), "DM Mono");
        assert_eq!(Type::Label.text("Apps"), "APPS");
        assert_eq!(Type::P.text("Apps"), "Apps");
    }

    #[test]
    fn label_fit_counts_the_shadow() {
        assert!(label_fits(63.0, 64.0));
        assert!(!label_fits(63.5, 64.0));
    }
}
