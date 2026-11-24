//! Tang's component library: the retro look (thick outlines, hard offset
//! shadows, rounded pills) as themed gpui building blocks.
//!
//! Every colour comes from the active [`Theme`], which is derived from the
//! wallpaper, so components never hardcode a palette. Role mapping:
//! outline = `text`, fills = `surface`, hard shadow = `accent` (a `text`
//! shadow vanishes when a light theme sits on a dark wallpaper); the search
//! pill is inverted (`text` fill, `bg` label).

pub mod pill;
pub mod rec_row;
pub use rec_row::{rec_glyph, rec_row_card, rec_row_head, RecDir, RecGlyph, RecRowData, RecRowState};
pub mod text;
pub use text::{font_scale, label_text, rem, rem_size, set_font_scale};
pub use pill::{animated_search_pill, keyboard_glyph, pill_label, PillMotion};

use gpui::{div, point, px, rgb, rgba, BoxShadow, Div, Hsla, ParentElement, Rgba, SharedString, Styled};
use launcher_theme::{Rgb, Theme};

/// Design tokens shared by all components. Every size is a power of two or the
/// sum of two powers of two (2, 4, 6, 8, 10, 12, 16, 18, 20, 24, 32, 36, 40, 48, …).
pub mod tokens {
    /// Outline width.
    pub const BORDER: f32 = 2.0;
    /// Hard-shadow offset for cards and tiles.
    pub const SHADOW: f32 = 4.0;
    /// Smaller offset for compact elements (menu items, tags).
    pub const SHADOW_SM: f32 = 3.0;
    pub const RADIUS_CARD: f32 = 20.0;
    pub const RADIUS_PILL: f32 = 24.0;
    pub const RADIUS_TILE: f32 = 12.0;
    pub const RADIUS_ITEM: f32 = 12.0;
    /// Fill alpha of cards drawn over the wallpaper.
    pub const CARD_ALPHA: u8 = 0xf4;
}

use tokens::*;

/// Opaque colour.
pub fn c(x: Rgb) -> Rgba {
    rgb(x.0)
}

/// Colour with alpha.
pub fn ca(x: Rgb, alpha: u8) -> Rgba {
    rgba((x.0 << 8) | alpha as u32)
}

/// A blur-free offset shadow: the retro "sticker" edge.
pub fn hard_shadow(color: Rgb, dx: f32, dy: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: Hsla::from(c(color)),
        offset: point(px(dx), px(dy)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// Outlined card with a hard shadow: results panel, menus.
pub fn card(t: &Theme) -> Div {
    div()
        .rounded(px(RADIUS_CARD))
        .bg(ca(t.surface(), CARD_ALPHA))
        .border(px(BORDER))
        .border_color(c(t.text()))
        .shadow(hard_shadow(t.accent(), SHADOW, SHADOW))
}

/// The search pill. Inverted so it reads on any wallpaper; `empty` dims the
/// label for the placeholder. Caller sets height and margins.
pub fn search_pill(t: &Theme, empty: bool) -> Div {
    div()
        .px_4()
        .flex()
        .items_center()
        .rounded(px(RADIUS_PILL))
        .bg(c(t.text()))
        .text_color(if empty { ca(t.bg(), 0xb8) } else { c(t.bg()) })
        .shadow(hard_shadow(t.accent(), SHADOW, SHADOW))
}

/// Fallback app icon: the first letter on an accent tile (no outline, small hard shadow).
pub fn letter_tile(t: &Theme, size: f32, label: &str) -> Div {
    let letter: SharedString = label.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default().into();
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(RADIUS_TILE))
        .bg(c(t.accent()))
        .shadow(hard_shadow(t.text(), 2.0, 2.0))
        .flex()
        .items_center()
        .justify_center()
        .text_color(c(t.bg()))
        .child(letter)
}

/// Small outlined label, e.g. the `work` badge.
pub fn tag(t: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .px_2()
        .rounded(px(RADIUS_ITEM))
        .border(px(1.0))
        .border_color(c(t.accent()))
        .text_size(rem(10.0))
        .text_color(c(t.accent()))
        .child(text.into())
}
