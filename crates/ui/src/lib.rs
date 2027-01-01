//! Tang's component library: the retro look (thick outlines, hard offset
//! shadows, rounded pills) as themed gpui building blocks.
//!
//! Every colour comes from the active [`Theme`], which is derived from the
//! wallpaper, so components never hardcode a palette. Role mapping:
//! outline = `text`, fills = `surface`, hard shadow = `accent` (a `text`
//! shadow vanishes when a light theme sits on a dark wallpaper); the search
//! pill is inverted (`text` fill, `bg` label).

/// The v2 paper look is on (the shader draws icon shadows; set by the app).
pub static PAPER_LOOK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub mod button;
pub use button::{button, button_pair, danger_callout, Button, Fill as ButtonFill};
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
pub mod skin;
pub mod results_motion;
pub mod text_field;
pub mod text_motion;
pub use rec_row::{rec_glyph, rec_row_card, rec_row_head, RecDir, RecGlyph, RecRowData, RecRowState};
pub use chip_row::{chip_row, ChipRowMotion};
pub use hint::{hint, HintMotion};
pub use glyph::{glyph, glyph_at, glyph_moment, Glyph};
pub use icon::{animated_icon, animated_icon_ex, animated_icon_with, letter_face, stagger, welcome_curve, IconMotion, TileFx};
pub mod text;
pub mod reading;
pub use text::{wall_text_pair, wall_text_pair_on, set_wall_sample, wall_sample, HALO_OFFSETS, HALO_OFFSETS_SMALL, font_scale, GLYPH_FAMILY, label_fits, label_text, measure, measure_cx, rem, rem_size, set_font_scale, Type, TypeExt};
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

/// A card that lies in a page or sheet (not floating over it): raised out of
/// its surface (v2), else [`card`].
pub fn inset_card(t: &Theme) -> Div {
    if skin::on() {
        return div().relative().rounded(px(16.0)).child(skin::piece(16.0, skin::Kind::Raised));
    }
    card(t)
}

/// A small filled pill button's face and ink: a raised key (v2) in `fill`'s
/// colour, else a `fill` pill with `ink` on it.
pub fn pill_key<E: Styled + ParentElement>(d: E, r: f32, fill: Rgb, ink: Rgb) -> E {
    if skin::on() {
        return d.relative().rounded(px(r)).text_color(c(fill)).child(skin::piece(r, skin::Kind::Raised));
    }
    d.rounded(px(r)).bg(c(fill)).text_color(c(ink))
}

/// A bottom sheet's face: glass (v2), else a surface with an outline.
pub fn sheet_face<E: Styled + ParentElement>(t: &Theme, d: E) -> E {
    if skin::on() {
        return d.child(skin::sheet(24.0));
    }
    d.rounded_t(px(24.0)).bg(c(t.surface())).border_2().border_color(c(t.text()))
}

/// The dim behind a sheet or menu; glass has none (what is behind shows through).
pub fn scrim(col: Rgb, a: u8) -> Rgba {
    if skin::on() { ca(col, 0) } else { ca(col, a) }
}

/// Outlined card with a hard shadow: results panel, menus.
pub fn card(t: &Theme) -> Div {
    // v2: a floating card is glass.
    if skin::on() {
        return div().relative().rounded(px(24.0)).child(skin::float(24.0));
    }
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
/// uses the system adaptive-icon mask): four CSS corner-shapes ([TL, TR,
/// BR, BL]) with radii as fractions of the icon size
/// (`tang_theme::bundle::IconShape::corners(1.0)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconShape {
    pub corners: [corner_shape::Corner; 4],
}

impl IconShape {
    /// Every corner round at `frac` of the size.
    pub fn round(frac: f32) -> Self {
        Self { corners: [corner_shape::Corner::new(frac, corner_shape::ROUND); 4] }
    }
    /// The four corners of a `size` square.
    pub fn corners(self, size: f32) -> [corner_shape::Corner; 4] {
        self.corners.map(|c| corner_shape::Corner::new(c.radius * size, c.k))
    }
    /// GPUI can draw it with rounded corners alone.
    pub fn is_round(self) -> bool {
        self.corners.iter().all(|c| c.k == corner_shape::ROUND || c.radius <= 0.0)
    }
}

static ICON_SHAPE: std::sync::Mutex<IconShape> = std::sync::Mutex::new(IconShape { corners: [corner_shape::Corner::new(0.5, corner_shape::ROUND); 4] });

pub fn set_icon_shape(shape: IconShape) {
    *ICON_SHAPE.lock().unwrap() = shape;
}

pub fn icon_shape() -> IconShape {
    *ICON_SHAPE.lock().unwrap()
}

/// Clip `d` (a square of `size`) to the current icon shape, where rounded
/// corners can express it. Icon bitmaps arrive already masked, so other
/// shapes leave `d` square; fill shapes with [`icon_fill`] instead of `.bg()`.
pub fn icon_shaped(d: Div, size: f32) -> Div {
    shaped(d, size, icon_shape())
}

/// [`icon_shaped`] for any shape.
pub fn shaped(d: Div, size: f32, s: IconShape) -> Div {
    if !s.is_round() {
        return d;
    }
    let [tl, tr, br, bl] = s.corners(size);
    d.rounded_tl(px(tl.radius)).rounded_tr(px(tr.radius)).rounded_br(px(br.radius)).rounded_bl(px(bl.radius))
}

/// `d` (a `size` square) filled with `color` in the current icon shape.
/// `d` must be positioned (relative or absolute).
pub fn icon_fill(d: Div, size: f32, color: Rgba) -> Div {
    shape_fill(d, size, color, icon_shape())
}

/// `d` filled with `color` in shape `s`: rounded corners when they can
/// express it, else the [`corner_shape`] outline rasterised once per
/// size/colour (a cached sprite) behind `d`'s children.
pub fn shape_fill(d: Div, size: f32, color: Rgba, s: IconShape) -> Div {
    if s.is_round() {
        return shaped(d, size, s).bg(color);
    }
    // A monochrome SVG sprite tinted at draw time: one byte per pixel in
    // GPUI's glyph atlas (already resident for text), not an RGBA image per
    // size and colour in the polychrome atlas. The RGBA sprites tipped the
    // home screen's polychrome atlas into a second 2048² texture (+16 MB GL,
    // 2026-12-03).
    let (key, svg) = shape_svg(s);
    let color: gpui::Hsla = color.into();
    d.child(
        gpui::canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let _ = window.paint_svg(b, key.clone(), Some(svg.as_bytes()), gpui::TransformationMatrix::unit(), color, cx);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size(px(size)),
    )
}

/// Paint `bounds` (a square) filled with `color` in the current icon shape,
/// from inside a canvas: the same pixels as [`icon_fill_at`], no element.
pub fn paint_icon_fill(b: gpui::Bounds<gpui::Pixels>, color: Rgba, window: &mut gpui::Window, cx: &mut gpui::App) {
    let s = icon_shape();
    if s.is_round() {
        let [tl, tr, br, bl] = s.corners(f32::from(b.size.width));
        let radii = gpui::Corners { top_left: px(tl.radius), top_right: px(tr.radius), bottom_right: px(br.radius), bottom_left: px(bl.radius) };
        window.paint_quad(gpui::fill(b, color).corner_radii(radii));
        return;
    }
    let (key, svg) = shape_svg(s);
    let _ = window.paint_svg(b, key, Some(svg.as_bytes()), gpui::TransformationMatrix::unit(), color.into(), cx);
}

/// A `size` square at (`x`, `y`) in its parent, filled with `color` in the
/// current icon shape, as ONE layout node (a canvas for non-round shapes,
/// not a div holding a canvas): hot grids pay per node every frame.
pub fn icon_fill_at(x: f32, y: f32, size: f32, color: Rgba) -> gpui::AnyElement {
    use gpui::IntoElement;
    let s = icon_shape();
    if s.is_round() {
        return shaped(div().absolute().left(px(x)).top(px(y)).size(px(size)), size, s).bg(color).into_any_element();
    }
    let (key, svg) = shape_svg(s);
    let color: gpui::Hsla = color.into();
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, cx| {
            let _ = window.paint_svg(b, key.clone(), Some(svg.as_bytes()), gpui::TransformationMatrix::unit(), color, cx);
        },
    )
    .absolute()
    .left(px(x))
    .top(px(y))
    .size(px(size))
    .into_any_element()
}

/// The SVG for shape `s` (exact corner-shape outline in a 1024 box) and
/// its atlas key; built once per shape.
fn shape_svg(s: IconShape) -> (SharedString, std::sync::Arc<str>) {
    thread_local! {
        static SVGS: std::cell::RefCell<std::collections::HashMap<String, (SharedString, std::sync::Arc<str>)>> = Default::default();
    }
    thread_local! {
        // Every icon asks every frame: the last shape skips the Debug key
        // (it was ~100 formats a drawer frame, 2026-12-04 keytrace profile).
        static LAST: std::cell::RefCell<Option<(IconShape, (SharedString, std::sync::Arc<str>))>> = const { std::cell::RefCell::new(None) };
    }
    if let Some(hit) = LAST.with(|l| l.borrow().as_ref().filter(|(k, _)| *k == s).map(|(_, v)| v.clone())) {
        return hit;
    }
    let name = format!("tang-icon-shape {:?}", s.corners);
    let out = SVGS.with(|m| {
        m.borrow_mut()
            .entry(name.clone())
            .or_insert_with(|| {
                const N: f32 = 1024.0;
                let mut d = String::new();
                for (i, (x, y)) in corner_shape::outline(N, N, s.corners(N), 64).into_iter().enumerate() {
                    use std::fmt::Write;
                    let _ = write!(d, "{}{x:.2} {y:.2}", if i == 0 { "M" } else { "L" });
                }
                let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {N} {N}" width="{N}" height="{N}"><path d="{d}Z"/></svg>"#);
                (SharedString::from(name), std::sync::Arc::from(svg))
            })
            .clone()
    });
    LAST.with(|l| *l.borrow_mut() = Some((s, out.clone())));
    out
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

/// The current icon shape filled with `color`, its outline waving `t` s into
/// the press ripple (design: FAB · Pressed): each outline point moves along
/// its ray from the centre by `menu::ripple_radius`.
pub fn icon_wave(color: Rgba, t: f32) -> gpui::Canvas<()> {
    let s = icon_shape();
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let size = f32::from(b.size.width.min(b.size.height));
            let r = size / 2.0;
            let mut pb = gpui::PathBuilder::fill();
            for (i, (x, y)) in corner_shape::outline(size, size, s.corners(size), 24).into_iter().enumerate() {
                let (dx, dy) = (x - r, y - r);
                let d = (dx * dx + dy * dy).sqrt().max(1e-3);
                let th = dy.atan2(dx);
                let k = menu::ripple_radius(d, th, t) / d;
                let pt = point(b.origin.x + px(r + dx * k), b.origin.y + px(r + dy * k));
                if i == 0 { pb.move_to(pt) } else { pb.line_to(pt) }
            }
            pb.close();
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
}

/// Selection marker kinds for [`marker`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkerKind {
    /// Rounded box (radius 6 at 22); the check draws itself in.
    Check,
    /// Ring; the dot grows in.
    Radio,
}

fn lerp_rgba(a: Rgba, b: Rgba, p: f32) -> Rgba {
    let p = p.clamp(0.0, 1.0);
    Rgba { r: a.r + (b.r - a.r) * p, g: a.g + (b.g - a.g) * p, b: a.b + (b.b - a.b) * p, a: a.a + (b.a - a.a) * p }
}

/// A checkbox / radio at level `p` (0 off … 1 on), `size` px, `border` px
/// ring in `ring`, over `bg`. Checked: the box fills `accent` and the check
/// (in `bg`) strokes in from its short arm; radio: an accent dot grows.
/// `wave` = seconds into the press ripple: the outline waves like an icon
/// button's (`menu::ripple_radius`), the same for both kinds.
pub fn marker(kind: MarkerKind, size: f32, border: f32, p: f32, ring: Rgba, accent: Rgba, bg: Rgba, wave: Option<f32>) -> gpui::Canvas<()> {
    let p = p.clamp(0.0, 1.0);
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (ox, oy) = (b.origin.x, b.origin.y);
            let r = size / 2.0;
            let outline: Vec<(f32, f32)> = match kind {
                MarkerKind::Check => {
                    let rad = 6.0 * size / 22.0;
                    corner_shape::outline(size, size, [corner_shape::Corner::new(rad, corner_shape::ROUND); 4], 12)
                }
                MarkerKind::Radio => (0..72).map(|k| {
                    let th = std::f32::consts::TAU * k as f32 / 72.0;
                    (r + r * th.cos(), r + r * th.sin())
                }).collect(),
            };
            // Each point scaled about the centre: `inset` px in, then waved.
            let poly = |inset: f32| {
                let mut pb = gpui::PathBuilder::fill();
                for (i, &(x, y)) in outline.iter().enumerate() {
                    let (dx, dy) = (x - r, y - r);
                    let d = (dx * dx + dy * dy).sqrt().max(1e-3);
                    let dd = (d - inset).max(0.0);
                    let rr = wave.map_or(dd, |t| menu::ripple_radius(dd, dy.atan2(dx), t));
                    let pt = point(ox + px(r + dx / d * rr), oy + px(r + dy / d * rr));
                    if i == 0 { pb.move_to(pt) } else { pb.line_to(pt) }
                }
                pb.close();
                pb.build().ok()
            };
            let (ring_c, fill_c) = match kind {
                MarkerKind::Check => (lerp_rgba(ring, accent, p), lerp_rgba(bg, accent, p)),
                MarkerKind::Radio => (lerp_rgba(ring, accent, p), bg),
            };
            if let Some(path) = poly(0.0) { window.paint_path(path, ring_c); }
            if let Some(path) = poly(border) { window.paint_path(path, fill_c); }
            match kind {
                MarkerKind::Check if p > 0.0 => {
                    // Short arm, then long arm, drawn to length p of the whole.
                    let pts = [(0.27, 0.52), (0.44, 0.69), (0.75, 0.34)].map(|(x, y)| (x * size, y * size));
                    let segs = [(pts[0], pts[1]), (pts[1], pts[2])];
                    let lens: Vec<f32> = segs.iter().map(|((a, b), (c, d))| ((c - a).powi(2) + (d - b).powi(2)).sqrt()).collect();
                    let mut left = p * (lens[0] + lens[1]);
                    let mut pb = gpui::PathBuilder::stroke(px(2.0 * size / 22.0));
                    pb.move_to(point(ox + px(pts[0].0), oy + px(pts[0].1)));
                    for (i, &((ax, ay), (bx, by))) in segs.iter().enumerate() {
                        if left <= 0.0 { break; }
                        let f = (left / lens[i]).min(1.0);
                        pb.line_to(point(ox + px(ax + (bx - ax) * f), oy + px(ay + (by - ay) * f)));
                        left -= lens[i];
                    }
                    if let Ok(path) = pb.build() { window.paint_path(path, bg); }
                }
                MarkerKind::Radio if p > 0.0 => {
                    let dr = 5.0 * size / 22.0 * p;
                    let mut pb = gpui::PathBuilder::fill();
                    for k in 0..=36 {
                        let th = std::f32::consts::TAU * k as f32 / 36.0;
                        let pt = point(ox + px(r + dr * th.cos()), oy + px(r + dr * th.sin()));
                        if k == 0 { pb.move_to(pt) } else { pb.line_to(pt) }
                    }
                    pb.close();
                    if let Ok(path) = pb.build() { window.paint_path(path, accent); }
                }
                _ => {}
            }
        },
    )
}
