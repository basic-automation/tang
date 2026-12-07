//! Rem sizing: the window's rem is 16 dp × the system font scale (Android's
//! `Configuration.fontScale`), set every frame with `Window::set_rem_size`, and
//! text sizes are written in rems ([`rem`]: a design size from the 7-style ramp
//! (34, 24, 18, 16, 12, 10, 9) divided by 16). Everything sized in rems (text,
//! and GPUI's rem-based spacing helpers) follows the system font size; sizes in
//! `px` (icons, touch targets, fixed row heights) do not.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{div, px, rems, Font, FontWeight, IntoElement, ParentElement, Pixels, Rems, SharedString, Styled, TextRun, Window};
use tang_theme::Rgb;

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
        .text_color(c(color))
        .child(div().absolute().top(px(1.0)).left(px(1.0)).text_color(ca(shadow, 0xb0)).child(text.clone()))
        // The fill is the box's own text, not a third div: grids draw a label
        // per tile every frame (2026-12-03 drawer/filter frame budget).
        .child(text)
}

/// Average colour of the wallpaper strip behind the home's top text
/// (wordmark, date), measured from the wallpaper image when it changes.
/// `None` until measured (or for a live wallpaper).
static WALL_TOP: std::sync::Mutex<Option<Rgb>> = std::sync::Mutex::new(None);

/// Record the measured wallpaper strip (see [`WALL_TOP`]).
pub fn set_wall_sample(c: Option<Rgb>) {
    *WALL_TOP.lock().unwrap() = c;
}

pub fn wall_sample() -> Option<Rgb> {
    *WALL_TOP.lock().unwrap()
}

/// Text drawn straight on the wallpaper (wordmark, lowdown). The system's
/// dark/light hint describes the whole wallpaper, not the strip under the
/// text (a cream sky over dark stripes reports "dark"), so Tang measures that
/// strip ([`set_wall_sample`]) and the text also carries its own backdrop: a
/// halo of [`HALO_OFFSETS`] copies in a colour that contrasts with the fill.
///
/// Returns `(fill, halo)`. With a measured strip: of the theme's `text` and
/// `bg`, the one that contrasts more with the strip is the fill and the other
/// the halo (cream wallpaper + light text → dark fill, cream halo). Without
/// one: `text` on `bg` when that pair meets 4.5:1, else `text` on whichever
/// of black / white contrasts more.
pub fn wall_text_pair(text: Rgb, bg: Rgb) -> (Rgb, Rgb) {
    wall_text_pair_on(text, bg, wall_sample())
}

pub fn wall_text_pair_on(text: Rgb, bg: Rgb, wall: Option<Rgb>) -> (Rgb, Rgb) {
    use tang_theme::contrast_ratio;
    if let Some(w) = wall {
        let (fill, halo) = if contrast_ratio(bg, w) > contrast_ratio(text, w) { (bg, text) } else { (text, bg) };
        if contrast_ratio(fill, halo) >= 4.5 {
            return (fill, halo);
        }
        // A palette whose text/bg pair is weak: black or white fill, whichever
        // stands out on the strip, ringed by the other.
        let (black, white) = (Rgb(0x000000), Rgb(0xffffff));
        return if contrast_ratio(black, w) >= contrast_ratio(white, w) { (black, white) } else { (white, black) };
    }
    if contrast_ratio(text, bg) >= 4.5 {
        return (text, bg);
    }
    let (black, white) = (Rgb(0x000000), Rgb(0xffffff));
    let halo = if contrast_ratio(text, black) >= contrast_ratio(text, white) { black } else { white };
    (text, halo)
}

/// Halo radius in dp: 2 dp at the eight compass points.
pub const HALO_DP: f32 = 2.0;
pub const HALO_OFFSETS: [(f32, f32); 8] = [
    (-HALO_DP, -HALO_DP),
    (0.0, -HALO_DP),
    (HALO_DP, -HALO_DP),
    (-HALO_DP, 0.0),
    (HALO_DP, 0.0),
    (-HALO_DP, HALO_DP),
    (0.0, HALO_DP),
    (HALO_DP, HALO_DP),
];
/// Body-size text (the lowdown detail line, DM Mono at P): its strokes are
/// thinner than 2 dp, so a 2 dp halo fills the counters and staircases the
/// edges; 1 dp still rings every stroke.
pub const HALO_SMALL_DP: f32 = 1.0;
pub const HALO_OFFSETS_SMALL: [(f32, f32); 8] = [
    (-HALO_SMALL_DP, -HALO_SMALL_DP),
    (0.0, -HALO_SMALL_DP),
    (HALO_SMALL_DP, -HALO_SMALL_DP),
    (-HALO_SMALL_DP, 0.0),
    (HALO_SMALL_DP, 0.0),
    (-HALO_SMALL_DP, HALO_SMALL_DP),
    (0.0, HALO_SMALL_DP),
    (HALO_SMALL_DP, HALO_SMALL_DP),
];

/// Face for glyph-text (arrows, monogram letters, scrub bubble): the system
/// face, so the DM Mono window default does not change their metrics.
pub const GLYPH_FAMILY: &str = "Roboto";

/// The 7-style type ramp (design/tools/lib.py TYPE): H1 Shrikhand 34, H2–H4
/// Righteous 24/18/16, P/Details/Label DM Mono 12/10/9. Label is drawn in
/// capitals. Decision (Phase 3.7): its +20% tracking is not drawn. The
/// gpui-mobile fork has no letter spacing in `TextStyle`, and emulating it by
/// laying out each glyph in its own box would break wrapping, ellipsis and
/// [`measure`]; Label is caps only until the fork gains letter spacing.
/// DM Mono ships Regular (400) only: decision recorded in the Phase 3.7 spec.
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
/// Characters the face lacks (CJK, emoji, ...) are drawn from a system
/// fallback face that `advance` cannot see, so they are estimated by
/// [`fallback_em`] instead.
pub fn measure_cx(ts: &gpui::TextSystem, text: &str, ty: Type) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let size = rem(ty.size()).to_pixels(rem_size());
    let id = ts.resolve_font(&Font { weight: ty.weight(), ..gpui::font(ty.family()) });
    let px = f32::from(size);
    ty.text(text)
        .chars()
        .map(|ch| match ts.advance(id, size, ch) {
            Ok(a) if f32::from(a.width) > 0.0 || ch.is_whitespace() => f32::from(a.width),
            _ => px * fallback_em(ch),
        })
        .sum()
}

/// Estimated advance, in em, of a character the requested face lacks:
/// wide (CJK, Hangul, kana, fullwidth) 1.0, emoji and pictographs 1.2,
/// anything else 0.6. Deliberately generous so labels never overflow.
pub fn fallback_em(ch: char) -> f32 {
    let c = ch as u32;
    let emoji = matches!(c, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF);
    let wide = matches!(c,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD);
    if emoji { 1.2 } else if wide { 1.0 } else { 0.6 }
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
    fn wall_text_halo_contrasts_on_any_wallpaper() {
        use tang_theme::contrast_ratio;
        // A pale wallpaper, dark wallpaper palette: cream text on the
        // cream sky is illegible alone (exit 3.7 evidence) ...
        let (wall, text, bg) = (Rgb(0xefe2cc), Rgb(0xfdede4), Rgb(0x2a1410));
        assert!(contrast_ratio(text, wall) < 3.0);
        // ... the halo gives every glyph edge >= 4.5:1.
        let (fill, halo) = wall_text_pair(text, bg);
        assert_eq!((fill, halo), (text, bg));
        assert!(contrast_ratio(fill, halo) >= 4.5);
        // Light palette on the dark stripes: same guarantee.
        let (fill, halo) = wall_text_pair(Rgb(0x231813), Rgb(0xfde9e4));
        assert!(contrast_ratio(fill, halo) >= 4.5);
        // A user theme whose text/bg pair is weak falls back to black/white.
        for text in [Rgb(0x808080), Rgb(0xfdede4), Rgb(0x231813), Rgb(0x7f7f7f)] {
            let (fill, halo) = wall_text_pair(text, Rgb(0x888888));
            assert_eq!(fill, text);
            assert!(contrast_ratio(fill, halo) >= 4.5, "{text:?} on {halo:?}");
        }
        // Against ANY wallpaper, fill or halo stands off it by >= 2:1: the
        // pair is >= 4.5:1 apart, so the wall cannot sit close to both.
        for (text, bg) in [(Rgb(0xfdede4), Rgb(0x2a1410)), (Rgb(0x231813), Rgb(0xfde9e4)), (Rgb(0x808080), Rgb(0x888888))] {
            let (fill, halo) = wall_text_pair(text, bg);
            for v in (0..=255u32).step_by(5) {
                let wall = Rgb(v << 16 | v << 8 | v);
                let best = contrast_ratio(fill, wall).max(contrast_ratio(halo, wall));
                assert!(best >= 2.0, "{fill:?}/{halo:?} on {wall:?}: {best}");
            }
        }
        assert_eq!(HALO_OFFSETS.len(), 8);
        assert!(HALO_OFFSETS.iter().all(|&(x, y)| (x, y) != (0.0, 0.0)));
    }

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
    fn missing_cjk_and_emoji_are_not_measured_at_0_6_em() {
        let cjk: f32 = "微信支付".chars().map(fallback_em).sum();
        assert!(cjk >= 4.0, "CJK measured at {cjk} em");
        assert!(fallback_em('한') >= 1.0);
        assert!(fallback_em('😀') >= 1.2);
        assert_eq!(fallback_em('a'), 0.6);
    }

    #[test]
    fn label_fit_counts_the_shadow() {
        assert!(label_fits(63.0, 64.0));
        assert!(!label_fits(63.5, 64.0));
    }
}

#[cfg(test)]
mod wall_tests {
    use super::*;
    use tang_theme::contrast_ratio;

    #[test]
    fn cream_wallpaper_gets_a_dark_fill() {
        // Dark palette (cream text, navy bg) over a cream sky: was ~1.25:1.
        let (text, bg, cream) = (Rgb(0xf6eef5), Rgb(0x141c26), Rgb(0xf3ead7));
        let (fill, halo) = wall_text_pair_on(text, bg, Some(cream));
        assert_eq!((fill, halo), (bg, text));
        assert!(contrast_ratio(fill, cream) >= 3.0);
        // Dark wallpaper keeps the light fill.
        let (fill, _) = wall_text_pair_on(text, bg, Some(Rgb(0x10131a)));
        assert_eq!(fill, text);
        // Unmeasured: old rule.
        assert_eq!(wall_text_pair_on(text, bg, None), (text, bg));
    }

    #[test]
    fn weak_palette_falls_back_to_black_or_white() {
        let (fill, halo) = wall_text_pair_on(Rgb(0x808080), Rgb(0x8a8a8a), Some(Rgb(0xf3ead7)));
        assert_eq!((fill, halo), (Rgb(0x000000), Rgb(0xffffff)));
    }
}
