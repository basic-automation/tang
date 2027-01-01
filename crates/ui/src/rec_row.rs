//! Recording row (design `rec_row`, polish.py "Recording row"): a GrapheneOS
//! call recording. States: Default, Playing (accent outline + hard shadow,
//! the app adds the waveform and action pills below the head), Selecting
//! (check box instead of the play button), Selected (checked, accent outline).
//!
//! The card and its 64 dp head are separate so the app can append the
//! expanded player under the head.

use crate::pen::{self, PathBuilder};
use gpui::{canvas, div, point, px, Div, IntoElement, ParentElement, Pixels, Point, Rgba, Styled};
use tang_theme::{output_gamut, Theme};

use crate::{c, hard_shadow, Type, TypeExt};

/// Sizes (power of two or a sum of two). Design values in brackets.
pub mod rec_tokens {
    /// Collapsed row / head height [64].
    pub const ROW_H: f32 = 64.0;
    /// Round play button [r 18].
    pub const PLAY: f32 = 36.0;
    /// Check box [20, radius 6].
    pub const CHECK: f32 = 20.0;
    pub const CHECK_RADIUS: f32 = 6.0;
    pub const RADIUS: f32 = 16.0;
    /// Outline: default [1.2], playing / selected [2].
    pub const OUTLINE: f32 = 1.2;
    pub const OUTLINE_ON: f32 = 2.0;
    /// Hard shadow when playing [3].
    pub const SHADOW: f32 = 3.0;
    /// Left / right padding [14 / 14].
    pub const PAD: f32 = 12.0;
    pub const PAD_R: f32 = 16.0;
    /// Direction arrow [~14 box].
    pub const DIR: f32 = 12.0;
    /// Text ramp: name H4, detail + size Details, duration P.
    pub const NAME: f32 = 16.0;
    pub const DETAIL: f32 = 10.0;
    pub const DURATION: f32 = 12.0;
}
use rec_tokens::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecRowState {
    Default,
    Playing,
    Selecting,
    Selected,
}

impl RecRowState {
    fn on(self) -> bool {
        matches!(self, RecRowState::Playing | RecRowState::Selected)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecDir {
    In,
    Out,
}

/// What a row shows; strings are preformatted by the caller.
#[derive(Debug, Clone)]
pub struct RecRowData {
    pub title: String,
    /// A bare number (not in contacts): title in `accent` (render cr_list).
    pub title_dim: bool,
    pub dir: Option<RecDir>,
    /// "number · time".
    pub detail: String,
    pub duration: String,
    pub size: String,
    /// Playing (not paused): the button shows a pause glyph.
    pub sounding: bool,
}

fn muted(t: &Theme) -> Rgba {
    c(t.palette.muted.to_rgb_in(output_gamut()))
}

/// The outlined card. Playing / Selected: accent outline 2; Playing also the
/// accent hard shadow.
pub fn rec_row_card(t: &Theme, st: RecRowState) -> Div {
    let d = div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(px(RADIUS))
        .bg(c(t.surface()))
        .border(px(if st.on() { OUTLINE_ON } else { OUTLINE }))
        .border_color(c(if st.on() { t.accent() } else { t.text() }));
    if st == RecRowState::Playing {
        d.shadow(hard_shadow(t.accent(), SHADOW, SHADOW))
    } else {
        d
    }
}

/// The 64 dp head: play button or check box, name + direction + detail,
/// duration + size right-aligned. `well`: the v2 paper under the play button
/// (a 40 dp key), drawn by the app; `None` is the flat disc.
pub fn rec_row_head(t: &Theme, st: RecRowState, d: &RecRowData, well: Option<gpui::AnyElement>) -> Div {
    let lead = match st {
        RecRowState::Selecting | RecRowState::Selected => {
            let on = st == RecRowState::Selected;
            let b = div()
                .size(px(CHECK))
                .flex_none()
                .rounded(px(CHECK_RADIUS))
                .border(px(1.5))
                .border_color(c(t.text()))
                .flex()
                .items_center()
                .justify_center();
            if on {
                b.bg(c(t.accent())).child(rec_glyph(RecGlyph::Check, c(t.bg()), 16.0))
            } else {
                b
            }
        }
        _ => {
            let playing = st == RecRowState::Playing;
            let paper = well.is_some();
            let size = if paper { 40.0 } else { PLAY };
            let mut key = div().relative().size(px(size)).flex_none().rounded(px(size / 2.0)).children(well);
            if playing {
                let inset = if paper { 4.0 } else { 0.0 };
                key = key.child(div().absolute().inset(px(inset)).rounded_full().bg(c(t.accent())));
            } else if !paper {
                key = key.bg(muted(t));
            }
            key
                .flex()
                .items_center()
                .justify_center()
                .child(rec_glyph(
                    if d.sounding { RecGlyph::Pause } else { RecGlyph::Play },
                    c(if playing { t.bg() } else { t.text() }),
                    16.0,
                ))
        }
    };
    let detail = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .min_w_0()
        .children(d.dir.map(|dir| rec_glyph(if dir == RecDir::In { RecGlyph::In } else { RecGlyph::Out }, c(t.text_dim()), DIR)))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .ty(Type::Details)
                .text_color(c(t.text_dim()))
                .child(d.detail.clone()),
        );
    div()
        .h(px(ROW_H))
        .flex_none()
        .pl(px(PAD))
        .pr(px(PAD_R))
        .flex()
        .items_center()
        .gap(px(PAD))
        .child(lead)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .ty(Type::H4)
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(c(if d.title_dim { t.accent() } else { t.text() }))
                        .child(d.title.clone()),
                )
                .child(detail),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(6.0))
                .child(div().ty(Type::P).text_color(c(t.text())).child(d.duration.clone()))
                .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(d.size.clone())),
        )
}

/// Stroked / filled glyphs for the recordings screen, in a 24-unit box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecGlyph {
    Play,
    Pause,
    Check,
    /// Incoming call (arrow down-left, design `g_dir` "in").
    In,
    /// Outgoing call (arrow up-right).
    Out,
    /// Back chevron.
    Back,
    Close,
    /// Feed header: sort (three bars, shortening).
    Sort,
    /// Feed header: refresh (open circle + arrow head).
    Refresh,
    /// Feed header: add.
    Plus,
    /// Feed header: history (a clock: ring and two hands).
    History,
    /// Item overflow ⋮.
    More,
}

pub fn rec_glyph(g: RecGlyph, color: Rgba, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            // Always at rest: a cached CPU-rasterized sprite (see crate::pen).
            let sf = window.scale_factor();
            let side = f32::from(b.size.width.min(b.size.height));
            let n = (side * sf).round().max(1.0) as u32;
            // Key space apart from `Glyph` ids.
            let key: pen::Key = (1000 + g as u64, n, 0, pen::color_bytes(color));
            let img = pen::cached(key, || pen::rasterize(&rec_glyph_paths(g, point(px(0.0), px(0.0)), px(n as f32 / 24.0)), n, n, color));
            if let Some(img) = img {
                let bounds = gpui::Bounds::new(b.origin, gpui::size(px(side), px(side)));
                let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), img, 0, false);
            }
        },
    )
    .size(px(size))
    .flex_none()
}

/// The glyph's paths in a box at `o` with `s` px per grid unit.
fn rec_glyph_paths(g: RecGlyph, o: Point<Pixels>, s: Pixels) -> Vec<PathBuilder> {
    {
        {
            let p = |x: f32, y: f32| -> Point<Pixels> { point(o.x + s * x, o.y + s * y) };
            let stroke = |w: f32| PathBuilder::stroke(s * w);
            let mut paths: Vec<PathBuilder> = vec![];
            match g {
                RecGlyph::Play => {
                    let mut f = PathBuilder::fill();
                    f.move_to(p(8., 5.));
                    f.line_to(p(19., 12.));
                    f.line_to(p(8., 19.));
                    f.close();
                    paths.push(f);
                }
                RecGlyph::Pause => {
                    for x in [7., 14.] {
                        let mut f = PathBuilder::fill();
                        f.move_to(p(x, 5.));
                        f.line_to(p(x + 3.5, 5.));
                        f.line_to(p(x + 3.5, 19.));
                        f.line_to(p(x, 19.));
                        f.close();
                        paths.push(f);
                    }
                }
                RecGlyph::Check => {
                    let mut k = stroke(2.6);
                    k.move_to(p(5., 12.5));
                    k.line_to(p(10., 17.5));
                    k.line_to(p(19., 7.));
                    paths.push(k);
                }
                RecGlyph::In => {
                    let mut a = stroke(2.8);
                    a.move_to(p(20., 4.));
                    a.line_to(p(5., 19.));
                    a.move_to(p(5., 8.));
                    a.line_to(p(5., 19.));
                    a.line_to(p(16., 19.));
                    paths.push(a);
                }
                RecGlyph::Out => {
                    let mut a = stroke(2.8);
                    a.move_to(p(5., 19.));
                    a.line_to(p(20., 4.));
                    a.move_to(p(9., 4.));
                    a.line_to(p(20., 4.));
                    a.line_to(p(20., 15.));
                    paths.push(a);
                }
                RecGlyph::Back => {
                    let mut a = stroke(2.2);
                    a.move_to(p(15., 3.));
                    a.line_to(p(6., 12.));
                    a.line_to(p(15., 21.));
                    paths.push(a);
                }
                RecGlyph::Close => {
                    let mut a = stroke(2.2);
                    a.move_to(p(6., 6.));
                    a.line_to(p(18., 18.));
                    a.move_to(p(18., 6.));
                    a.line_to(p(6., 18.));
                    paths.push(a);
                }
                RecGlyph::Sort => {
                    let mut a = stroke(2.2);
                    for (y, x1) in [(7., 19.), (12., 15.), (17., 11.)] { a.move_to(p(5., y)); a.line_to(p(x1, y)); }
                    paths.push(a);
                }
                RecGlyph::Refresh => {
                    let mut a = stroke(2.2);
                    let (cx_, cy_, r) = (12., 12.5, 7.);
                    let steps = 18;
                    for i in 0..=steps {
                        let t = (0.35 + 1.6 * (i as f32) / steps as f32) * std::f32::consts::PI;
                        let (x, y) = (cx_ + r * t.cos(), cy_ - r * t.sin());
                        if i == 0 { a.move_to(p(x, y)) } else { a.line_to(p(x, y)) }
                    }
                    paths.push(a);
                    let t = 0.35 * std::f32::consts::PI;
                    let (x, y) = (cx_ + r * t.cos(), cy_ - r * t.sin());
                    let mut h = PathBuilder::fill();
                    h.move_to(p(x + 3.5, y - 1.0));
                    h.line_to(p(x - 2.5, y - 3.0));
                    h.line_to(p(x - 0.5, y + 3.0));
                    h.close();
                    paths.push(h);
                }
                RecGlyph::History => {
                    let mut a = stroke(2.2);
                    let (cx_, cy_, r) = (12., 12., 7.5);
                    for i in 0..=32 {
                        let t = (i as f32) / 32.0 * std::f32::consts::TAU;
                        let (x, y) = (cx_ + r * t.cos(), cy_ - r * t.sin());
                        if i == 0 { a.move_to(p(x, y)) } else { a.line_to(p(x, y)) }
                    }
                    a.move_to(p(12., 7.5)); a.line_to(p(12., 12.)); a.line_to(p(15., 14.));
                    paths.push(a);
                }
                RecGlyph::Plus => {
                    let mut a = stroke(2.4);
                    a.move_to(p(12., 5.)); a.line_to(p(12., 19.));
                    a.move_to(p(5., 12.)); a.line_to(p(19., 12.));
                    paths.push(a);
                }
                RecGlyph::More => {
                    for y in [6., 12., 18.] {
                        let mut f = PathBuilder::fill();
                        f.move_to(p(10.8, y - 1.2)); f.line_to(p(13.2, y - 1.2)); f.line_to(p(13.2, y + 1.2)); f.line_to(p(10.8, y + 1.2)); f.close();
                        paths.push(f);
                    }
                }
            }
            paths
        }
    }
}
