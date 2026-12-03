//! Tang's component library: the retro look (thick outlines, hard offset
//! shadows, rounded pills) as themed gpui building blocks.
//!
//! Every colour comes from the active [`Theme`], which is derived from the
//! wallpaper, so components never hardcode a palette. Role mapping:
//! outline = `text`, fills = `surface`, hard shadow = `accent` (a `text`
//! shadow vanishes when a light theme sits on a dark wallpaper); the search
//! pill is inverted (`text` fill, `bg` label).

pub mod chip_row;
pub use tang_theme::corner_shape;
pub mod enter;
pub mod flip;
pub mod folder_motion;
pub mod glyph;
pub mod pen;
pub mod hint;
pub mod icon;
pub mod menu;
pub mod motion_ext;
pub mod pill;
pub mod rec_row;
pub mod results;
pub mod results_motion;
pub mod text_field;
pub use rec_row::{rec_glyph, rec_row_card, rec_row_head, RecDir, RecGlyph, RecRowData, RecRowState};
pub use chip_row::{chip_row, ChipRowMotion};
pub use hint::{hint, HintMotion};
pub use glyph::{glyph, glyph_at, glyph_moment, Glyph};
pub use icon::{animated_icon, animated_icon_ex, letter_face, stagger, welcome_curve, IconMotion, TileFx};
pub mod text;
pub mod reading;
pub use text::{wall_text_pair, wall_text_pair_on, set_wall_sample, wall_sample, HALO_OFFSETS, font_scale, GLYPH_FAMILY, label_fits, label_text, measure, measure_cx, rem, rem_size, set_font_scale, Type, TypeExt};
pub use pill::{animated_search_pill, keyboard_glyph, pill_error_message, pill_label, pill_progress, PillMotion, PillState};

use gpui::{div, point, px, rgb, rgba, BoxShadow, Div, Hsla, ParentElement, Rgba, SharedString, Styled};
use tang_theme::{Rgb, Theme};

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

/// App icon shape, set by the app from Home settings → Icon shape (System
/// uses the system adaptive-icon mask). Corner radius as a fraction of the
/// icon size, with a CSS `corner-shape` K ([`corner_shape`]): Squircle is
/// 0.5 + K 2; `teardrop` = every corner round except a small bottom-right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconShape {
    pub corner: f32,
    pub teardrop: bool,
    pub k: f32,
}

impl IconShape {
    /// The four corners of a `size` square, [TL, TR, BR, BL].
    pub fn corners(self, size: f32) -> [corner_shape::Corner; 4] {
        use corner_shape::{Corner, ROUND};
        if self.teardrop {
            let big = Corner::new(size / 2.0, ROUND);
            [big, big, Corner::new(size * 0.12, ROUND), big]
        } else {
            [Corner::new(size * self.corner, self.k); 4]
        }
    }
    /// GPUI can draw it with rounded corners alone.
    pub fn is_round(self) -> bool {
        self.teardrop || self.k == corner_shape::ROUND || self.corner <= 0.0
    }
}

static ICON_SHAPE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f00_0000); // 0.5 = circle
static ICON_TEARDROP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ICON_K: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000); // 1.0 = round

pub fn set_icon_shape(shape: IconShape) {
    ICON_SHAPE.store(shape.corner.clamp(0.0, 0.5).to_bits(), std::sync::atomic::Ordering::Relaxed);
    ICON_TEARDROP.store(shape.teardrop, std::sync::atomic::Ordering::Relaxed);
    ICON_K.store(shape.k.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn icon_shape() -> IconShape {
    IconShape {
        corner: f32::from_bits(ICON_SHAPE.load(std::sync::atomic::Ordering::Relaxed)),
        teardrop: ICON_TEARDROP.load(std::sync::atomic::Ordering::Relaxed),
        k: f32::from_bits(ICON_K.load(std::sync::atomic::Ordering::Relaxed)),
    }
}

/// Clip `d` (a square of `size`) to the current icon shape, where rounded
/// corners can express it. Icon bitmaps arrive already masked, so a
/// non-round shape (squircle) leaves `d` square; fill shapes with
/// [`icon_fill`] instead of `.bg()`.
pub fn icon_shaped(d: Div, size: f32) -> Div {
    let s = icon_shape();
    if s.teardrop {
        let big = px(size / 2.0);
        d.rounded_tl(big).rounded_tr(big).rounded_bl(big).rounded_br(px(size * 0.12))
    } else if s.is_round() {
        d.rounded(px(size * s.corner))
    } else {
        d
    }
}

/// `d` (a `size` square) filled with `color` in the current icon shape:
/// rounded corners when they can express it, else the [`corner_shape`]
/// outline rasterised once per size/colour (a cached sprite) behind `d`'s
/// children. `d` must be positioned (relative or absolute).
pub fn icon_fill(d: Div, size: f32, color: Rgba) -> Div {
    let s = icon_shape();
    if s.is_round() {
        return icon_shaped(d, size).bg(color);
    }
    let id = pen::id(&format!("icon-shape {:?} {:?} {:?}", s.corner, s.k, s.teardrop));
    d.child(
        gpui::canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                pen::paint_cached(window, b, id, color, |w, h, _| {
                    let mut pb = pen::PathBuilder::fill();
                    for (i, &(x, y)) in corner_shape::outline(w, h, s.corners(w.min(h)), 32).iter().enumerate() {
                        let p = gpui::point(px(x), px(y));
                        if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
                    }
                    pb.close();
                    vec![pb]
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size(px(size)),
    )
}

/// Fallback app icon: the first letter on an accent tile (no outline, small
/// hard shadow), in the same shape as real icons (system mask or Home
/// settings → Icon shape), so a missing icon never looks out of place.
pub fn letter_tile(t: &Theme, size: f32, label: &str) -> Div {
    let letter: SharedString = label.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default().into();
    if icon_shape().is_round() {
        return icon_shaped(div(), size)
            .size(px(size))
            .flex_none()
            .bg(c(t.accent()))
            .shadow(hard_shadow(t.text(), 2.0, 2.0))
            .flex()
            .items_center()
            .justify_center()
            .text_color(c(t.bg()))
            .child(letter);
    }
    // A path-drawn shape: the hard shadow is a second fill, offset.
    let shadow = icon_fill(div().absolute().top(px(2.0)).left(px(2.0)).size(px(size)), size, c(t.text()));
    let face = icon_fill(div().relative().size(px(size)), size, c(t.accent()))
        .flex()
        .items_center()
        .justify_center()
        .text_color(c(t.bg()))
        .child(div().relative().child(letter));
    div().relative().size(px(size)).flex_none().child(shadow).child(face)
}

/// Small outlined label, e.g. the `work` badge.
/// 16 dp tall (grows with the font), radius 8, 1 dp `accent` outline (3.7 M).
pub fn tag(t: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .px_2()
        .h(px(results::tag_height()))
        .flex()
        .items_center()
        .rounded(px(results::metrics::TAG_RADIUS))
        .border(px(1.0))
        .border_color(c(t.accent()))
        .ty(Type::Details)
        .text_color(c(t.accent()))
        .child(text.into())
}
