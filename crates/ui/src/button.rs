//! The shared Button (design: Forms · Button, `forms.py` `button()`).
//!
//! One pill, two styles:
//! * **Filled**: any fill colour with its on-colour ink ([`Fill`]).
//! * **Outlined**: transparent, 2 dp `text_dim` border, `text` ink; the
//!   border turns `accent` when focused.
//!
//! Width is **Full** (stretches) or **Split** (`flex_1`, laid out in a
//! [`button_pair`] row with an 8 dp gap). 48 dp tall, 24 dp radius, literal
//! label. States:
//! * Pressed: scale 0.98 + 8 % black veil, 60 ms in / 120 ms out (animated,
//!   never popped; shortened, not cut, under reduce motion).
//! * Disabled: Filled → `muted` fill + `text_dim` ink; Outlined → 38 %.
//! * Busy: the label crossfades (120 ms) to three dots; width unchanged.
//!
//! Press and busy timing live in a per-thread table keyed by the button id,
//! so callers pass plain booleans and get the motion for free. The caller
//! adds the id's a11y mark, margins and the click handler.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{canvas, div, px, InteractiveElement, MouseButton, ParentElement, SharedString, Stateful, Styled, Div};
use tang_theme::{Rgb, Theme};

use crate::text::{Type, TypeExt};
use crate::{c, ca};

pub const HEIGHT: f32 = 48.0;
pub const RADIUS: f32 = 24.0;
/// Gap between the two buttons of a Split pair.
pub const PAIR_GAP: f32 = 8.0;
pub const PRESS_IN: Duration = Duration::from_millis(60);
pub const PRESS_OUT: Duration = Duration::from_millis(120);
pub const BUSY_FADE: Duration = Duration::from_millis(120);
/// Black veil alpha at full press (8 %).
const VEIL: f32 = 0.08 * 255.0;
const OUTLINED_DISABLED: f32 = 0.38;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Filled,
    Outlined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Full,
    Split,
    /// As wide as its label + 16 dp each side: a compact trailing row action.
    Hug,
}

/// A Filled button's fill. Each token brings its on-colour ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// `text` fill, `bg` ink (the default primary).
    Text,
    /// `danger` fill, `on_danger` ink (destructive confirm).
    Danger,
    /// `accent` fill, `bg` ink.
    Accent,
    /// `muted` fill, `text` ink.
    Muted,
    /// Any colour: ink is whichever of `bg` / `text` contrasts more.
    Custom(Rgb),
}

impl Fill {
    pub fn colour(self, t: &Theme) -> Rgb {
        match self {
            Fill::Text => t.text(),
            Fill::Danger => t.danger(),
            Fill::Accent => t.accent(),
            Fill::Muted => crate::menu::muted(t),
            Fill::Custom(x) => x,
        }
    }
    /// The on-colour ink for this fill.
    pub fn ink(self, t: &Theme) -> Rgb {
        match self {
            Fill::Text | Fill::Accent => t.bg(),
            Fill::Danger => t.on_danger(),
            Fill::Muted => t.text(),
            Fill::Custom(x) => {
                if tang_theme::contrast_ratio(t.bg(), x) >= tang_theme::contrast_ratio(t.text(), x) {
                    t.bg()
                } else {
                    t.text()
                }
            }
        }
    }
}

/// (fill, ink, border) for a style / state; `None` fill = transparent.
pub fn colours(t: &Theme, style: Style, fill: Fill, focused: bool, disabled: bool) -> (Option<Rgb>, Rgb, Option<Rgb>) {
    match style {
        Style::Filled if disabled => (Some(crate::menu::muted(t)), t.text_dim(), None),
        Style::Filled => (Some(fill.colour(t)), fill.ink(t), None),
        Style::Outlined => (None, t.text(), Some(if focused && !disabled { t.accent() } else { t.text_dim() })),
    }
}

#[derive(Clone, Copy, Default)]
struct Live {
    down: Option<Instant>,
    up: Option<Instant>,
    busy: bool,
    busy_at: Option<Instant>,
}

thread_local! {
    static LIVE: RefCell<HashMap<SharedString, Live>> = RefCell::new(HashMap::new());
}

fn k() -> f32 {
    if crate::pill::reduce_motion() { 0.5 } else { 1.0 }
}

/// Press level 0..1 and whether it is still moving.
pub fn press_level(down: Option<Instant>, up: Option<Instant>, now: Instant, k: f32) -> (f32, bool) {
    let Some(d) = down else { return (0.0, false) };
    let din = PRESS_IN.as_secs_f32() * k;
    let dout = PRESS_OUT.as_secs_f32() * k;
    let rise = |at: Instant| (at.saturating_duration_since(d).as_secs_f32() / din).min(1.0);
    match up {
        None => {
            let l = rise(now);
            (l, l < 1.0)
        }
        Some(u) => {
            let peak = rise(u);
            let el = now.saturating_duration_since(u).as_secs_f32() / dout;
            if el >= 1.0 {
                (0.0, false)
            } else {
                (peak * (1.0 - el), true)
            }
        }
    }
}

/// Busy crossfade 0 (label) .. 1 (dots), and whether it is moving.
pub fn busy_level(busy: bool, at: Option<Instant>, now: Instant, k: f32) -> (f32, bool) {
    let p = match at {
        None => 1.0,
        Some(a) => (now.saturating_duration_since(a).as_secs_f32() / (BUSY_FADE.as_secs_f32() * k)).min(1.0),
    };
    (if busy { p } else { 1.0 - p }, p < 1.0)
}

#[derive(Clone)]
pub struct Button {
    id: SharedString,
    label: SharedString,
    style: Style,
    width: Width,
    fill: Fill,
    ty: Type,
    focused: bool,
    disabled: bool,
    busy: bool,
}

/// A Filled · Full button with a `text` fill.
pub fn button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Button {
    Button { id: id.into(), label: label.into(), style: Style::Filled, width: Width::Full, fill: Fill::Text, ty: Type::P, focused: false, disabled: false, busy: false }
}

/// A Split pair row: two buttons side by side, 8 dp apart.
pub fn button_pair() -> Div {
    div().flex().flex_row().gap(px(PAIR_GAP))
}

impl Button {
    pub fn outlined(mut self) -> Self {
        self.style = Style::Outlined;
        self
    }
    pub fn fill(mut self, f: Fill) -> Self {
        self.style = Style::Filled;
        self.fill = f;
        self
    }
    pub fn danger(self) -> Self {
        self.fill(Fill::Danger)
    }
    pub fn split(mut self) -> Self {
        self.width = Width::Split;
        self
    }
    /// Hug: label + 16 dp padding each side (trailing row action, e.g. "Change").
    pub fn hug(mut self) -> Self {
        self.width = Width::Hug;
        self
    }
    /// Full width inside a row (`flex_1`), for a lone button in a [`button_pair`].
    pub fn flex_full(mut self) -> Self {
        self.width = Width::Split;
        self
    }
    pub fn label_type(mut self, ty: Type) -> Self {
        self.ty = ty;
        self
    }
    pub fn focused(mut self, b: bool) -> Self {
        self.focused = b;
        self
    }
    pub fn disabled(mut self, b: bool) -> Self {
        self.disabled = b;
        self
    }
    pub fn busy(mut self, b: bool) -> Self {
        self.busy = b;
        self
    }

    /// The id and literal label (for the caller's a11y mark).
    pub fn id_label(&self) -> (SharedString, SharedString) {
        (self.id.clone(), self.label.clone())
    }

    /// Builds the pill. Add the a11y mark, margins and `on_click`.
    pub fn render(self, t: &Theme) -> Stateful<Div> {
        let now = Instant::now();
        let k = k();
        let live = LIVE.with(|m| {
            let mut m = m.borrow_mut();
            let e = m.entry(self.id.clone()).or_insert(Live { busy: self.busy, ..Default::default() });
            if e.busy != self.busy {
                e.busy = self.busy;
                e.busy_at = Some(now);
            }
            *e
        });
        let (press, p_moving) = if self.disabled { (0.0, false) } else { press_level(live.down, live.up, now, k) };
        let (dots, b_moving) = busy_level(live.busy, live.busy_at, now, k);
        let (mut fill, mut ink, mut border) = colours(t, self.style, self.fill, self.focused, self.disabled);
        // v2: a key raised out of whatever it lies on; the ink says what it does.
        let v2 = crate::skin::on();
        if v2 {
            if !self.disabled {
                ink = match (self.style, self.fill) {
                    (Style::Outlined, _) | (_, Fill::Muted | Fill::Custom(_)) => t.text(),
                    (_, Fill::Danger) => t.danger(),
                    _ => t.accent(),
                };
            }
            (fill, border) = (None, None);
        }

        // Scale 0.98 as an inset of the face inside the fixed hit box.
        let iy = HEIGHT * 0.01 * press;
        let ix = 2.0 * press;
        let mut face = div().absolute().top(px(iy)).bottom(px(iy)).left(px(ix)).right(px(ix)).rounded(px(RADIUS)).flex().items_center().justify_center();
        if v2 {
            face = face.child(crate::skin::piece(RADIUS, crate::skin::Kind::Raised));
        }
        if let Some(f) = fill {
            face = face.bg(c(f));
        }
        if let Some(b) = border {
            face = face.border(px(2.0)).border_color(c(b));
        }
        // Label and dots both always mounted: the busy swap is a crossfade.
        let label = div().ty(self.ty).text_color(c(ink)).whitespace_nowrap().opacity(1.0 - dots).child(self.label.clone());
        let dot = || div().size(px(6.0)).rounded(px(3.0)).bg(c(ink));
        let dots_el = div().absolute().inset_0().flex().items_center().justify_center().gap(px(6.0)).opacity(dots).child(dot()).child(dot()).child(dot());
        face = face.child(label).child(dots_el);
        let veil = div().absolute().inset_0().rounded(px(RADIUS)).bg(ca(Rgb(0), (VEIL * press).round() as u8));
        face = face.child(veil);

        let id = self.id.clone();
        let up_id = self.id.clone();
        let out_id = self.id.clone();
        let mut el = div().id(self.id.clone()).relative().h(px(HEIGHT)).min_w(px(HEIGHT)).child(face);
        el = match self.width {
            Width::Full => el,
            Width::Split => el.flex_1().min_w_0(),
            // The face is absolute; an invisible in-flow copy of the label sizes the box.
            Width::Hug => el.flex_none().child(div().px(px(16.0)).h_full().flex().items_center().ty(self.ty).whitespace_nowrap().opacity(0.0).child(self.label.clone())),
        };
        if self.style == Style::Outlined && self.disabled {
            el = el.opacity(OUTLINED_DISABLED);
        }
        if p_moving || b_moving {
            el = el.child(canvas(|_, _, _| (), |_, _, window, _| window.request_animation_frame()).absolute().size_0());
        }
        if !self.disabled && !self.busy {
            el = el
                .on_mouse_down(MouseButton::Left, move |_, window, _| {
                    LIVE.with(|m| {
                        let mut m = m.borrow_mut();
                        let e = m.entry(id.clone()).or_default();
                        e.down = Some(Instant::now());
                        e.up = None;
                    });
                    window.refresh();
                })
                .on_mouse_up(MouseButton::Left, move |_, window, _| release(&up_id, window))
                .on_mouse_up_out(MouseButton::Left, move |_, window, _| release(&out_id, window));
        }
        el
    }
}

fn release(id: &SharedString, window: &mut gpui::Window) {
    LIVE.with(|m| {
        if let Some(e) = m.borrow_mut().get_mut(id) {
            if e.down.is_some() && e.up.is_none() {
                e.up = Some(Instant::now());
            }
        }
    });
    window.refresh();
}

/// The destructive sheet's "what gets deleted" callout (design: Sheet ·
/// Danger confirm): a lightly danger-tinted box with a 1.5 dp danger edge,
/// the trash glyph in danger and the consequence text in `text`.
pub fn danger_callout(t: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(ca(t.danger(), 0x14))
        .border(px(1.5))
        .border_color(c(t.danger()))
        .child(div().flex_none().child(crate::glyph::glyph_at(crate::glyph::Glyph::Uninstall, c(t.danger()), 24.0)))
        .child(div().flex_1().min_w_0().ty(Type::Details).text_color(c(t.text())).child(text.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn themes() -> Vec<Theme> {
        tang_theme::builtin_names().filter_map(tang_theme::builtin).collect()
    }

    #[test]
    fn token_fills_bring_their_ink() {
        for t in themes() {
            assert_eq!(Fill::Text.ink(&t), t.bg());
            assert_eq!(Fill::Accent.ink(&t), t.bg());
            assert_eq!(Fill::Danger.ink(&t), t.on_danger());
            assert_eq!(Fill::Muted.ink(&t), t.text());
        }
    }

    #[test]
    fn custom_fill_picks_the_contrasting_ink() {
        for t in themes() {
            for fill in [t.bg(), t.text()] {
                let ink = Fill::Custom(fill).ink(&t);
                assert_ne!(ink, fill);
            }
        }
    }

    #[test]
    fn disabled_and_outlined_colours() {
        let t = tang_theme::builtin(tang_theme::DEFAULT).unwrap();
        assert_eq!(colours(&t, Style::Filled, Fill::Danger, false, true), (Some(crate::menu::muted(&t)), t.text_dim(), None));
        assert_eq!(colours(&t, Style::Outlined, Fill::Text, false, false), (None, t.text(), Some(t.text_dim())));
        assert_eq!(colours(&t, Style::Outlined, Fill::Text, true, false).2, Some(t.accent()));
    }

    #[test]
    fn press_animates_in_and_out() {
        let t0 = Instant::now();
        let (l, moving) = press_level(Some(t0), None, t0 + Duration::from_millis(30), 1.0);
        assert!(l > 0.4 && l < 0.6 && moving);
        assert_eq!(press_level(Some(t0), None, t0 + Duration::from_millis(80), 1.0), (1.0, false));
        let up = t0 + Duration::from_millis(100);
        let (l, moving) = press_level(Some(t0), Some(up), up + Duration::from_millis(60), 1.0);
        assert!(l > 0.4 && l < 0.6 && moving);
        assert_eq!(press_level(Some(t0), Some(up), up + Duration::from_millis(130), 1.0).0, 0.0);
    }

    #[test]
    fn busy_crossfades() {
        let t0 = Instant::now();
        let (l, m) = busy_level(true, Some(t0), t0 + Duration::from_millis(60), 1.0);
        assert!(l > 0.4 && l < 0.6 && m);
        assert_eq!(busy_level(false, None, t0, 1.0), (0.0, false));
    }
}
