//! Filter chips (Phase 3.7 spec R): one horizontally scrolling row whose
//! selection fill slides and stretches between chips (item P's knob curve),
//! with the 2 dp accent sticker shadow under the selected chip only.
//!
//! The row lays its chips out itself (absolute boxes from measured label
//! widths), so the travelling fill, the label colour flip and scroll into view
//! are pure maths over chip boxes. Nothing scales a subtree: an added chip
//! grows its box (clipped) while its label stays at its final size.
//!
//! Timing comes from caller instants like `IconMotion`; `k` is the animator
//! duration scale and `k` = 0 (reduce motion) gives end states only.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{canvas, div, linear_color_stop, linear_gradient, prelude::*, px, AnyElement, App, ClickEvent, MouseButton, MouseDownEvent, MouseUpEvent, ScrollHandle, ScrollWheelEvent, SharedString, TouchPhase, Window};
use tang_theme::Theme;

use crate::icon::motion::{HOLD_SPRING, LIFT_SPRING, SETTLE_SPRING};
use crate::menu::{card_shake, muted, overscroll_offset, overscroll_return, spring_since};
use crate::icon::motion::{SLIDE_SPRING, STAGGER_CAP};
use crate::{c, hard_shadow, rem_size, stagger, Type, TypeExt};

/// Selected chip's sticker shadow (dp).
pub const SHADOW: f32 = 2.0;
/// How far a held chip moves into its shadow (dp).
pub const PRESS: f32 = 2.0;
/// Gap between chips (dp).
pub const GAP: f32 = 8.0;
/// Scroll-into-view margin (dp).
pub const MARGIN: f32 = 16.0;
/// Width of the edge fades on a row that scrolls (dp).
pub const FADE: f32 = 24.0;
/// Pop-in rise (dp).
pub const RISE: f32 = 6.0;
/// Removed chip collapse.
pub const REMOVE: Duration = Duration::from_millis(120);
/// Outline of unselected chips (1 dp line, exempt from the size rule).
pub const OUTLINE: f32 = 1.0;
/// Minimum touch target (dp, spec J); the chip's hit area is centred on its box.
pub const TARGET: f32 = 48.0;
/// Overscroll with no Ended phase is released after this quiet spell.
pub const OVER_FALLBACK: Duration = Duration::from_millis(600);

/// State the row's event handlers write (they outlive the render borrow).
#[derive(Clone, Copy, Debug, Default)]
pub struct Live {
    /// Held chip: (index, finger down at, finger up at).
    pub press: Option<(usize, Instant, Option<Instant>)>,
    /// Finger travel past either end (dp, signed; + = pulled right).
    pub over: f32,
    pub over_last: Option<Instant>,
    /// Release spring: (from offset, released at).
    pub over_release: Option<(f32, Instant)>,
    /// The user scrolled the row: any scroll-into-view easing stops.
    pub user_scrolled: bool,
    /// A disabled chip was tapped at.
    pub reject: Option<Instant>,
}

/// Press offset (dp) at `now`: +PRESS on HOLD_SPRING while held, back on
/// HOLD_SPRING after release. Reduce motion: at once.
pub fn press_offset(down: Instant, up: Option<Instant>, now: Instant, k: f32) -> (f32, bool) {
    let (d, m1) = spring_since(down, now, HOLD_SPRING, k);
    match up {
        None => (PRESS * d, m1),
        Some(u) => {
            let (r, m2) = spring_since(u, now, HOLD_SPRING, k);
            (PRESS * d * (1.0 - r), m2)
        }
    }
}

/// Accumulate horizontal overscroll `o` for a finger delta `dx` at scroll
/// offset `off` (positive) of `max`: past an end it grows; back toward the
/// end it shrinks, never crossing.
pub fn overscroll_step(o: f32, dx: f32, off: f32, max: f32) -> f32 {
    if o != 0.0 {
        let n = o + dx;
        if n.signum() != o.signum() { 0.0 } else { n }
    } else if (off <= 0.5 && dx > 0.0) || (off >= max - 0.5 && dx < 0.0) {
        dx
    } else {
        0.0
    }
}

/// Chip height and side padding in px: 2 rem and 1 rem (follows the font scale).
pub fn metrics() -> (f32, f32) {
    let r: f32 = rem_size().into();
    (2.0 * r, r)
}

/// Motion state of one chip row.
#[derive(Clone, Debug, Default)]
pub struct ChipRowMotion {
    pub selected: usize,
    pub selected_at: Option<Instant>,
    /// Fill box (x, w) the slide starts from.
    pub from: Option<(f32, f32)>,
    pub pressed: Option<usize>,
    pub appeared_at: Option<Instant>,
    /// Added chip index and when.
    pub added: Option<(usize, Instant)>,
    /// Removed chip's old box (x, w) and when.
    pub removed: Option<(f32, f32, Instant)>,
    pub reject_at: Option<Instant>,
    /// Scroll into view: (from offset, to offset, at). Offsets are positive.
    pub scroll: Option<(f32, f32, Instant)>,
    /// Labels seen last frame (to spot a single add / remove).
    pub labels: Vec<SharedString>,
    /// Chip boxes drawn last frame.
    pub boxes: Vec<(f32, f32)>,
    /// Handler-written state (press, overscroll, user scroll, reject).
    pub live: Rc<Cell<Live>>,
    /// Measured label widths, keyed by the labels and the rem size.
    pub measured: (Vec<SharedString>, f32, Vec<f32>),
}

// ------------------------------------------------------------------ maths

/// Left-to-right chip boxes (x, w) for chip widths, starting at `x0`.
/// `added` (index, factor) grows that chip's box and the gap after it by the
/// factor; `removed` (x, w, factor) keeps a closing gap of (w + gap)·factor
/// where the removed chip was, so its right-hand neighbours close the gap.
pub fn layout(widths: &[f32], x0: f32, gap: f32, added: Option<(usize, f32)>, removed: Option<(f32, f32, f32)>) -> Vec<(f32, f32)> {
    let mut x = x0;
    let mut out = Vec::with_capacity(widths.len());
    let mut hole = removed.map(|(rx, w, f)| (rx, (w + gap) * f.max(0.0)));
    for (i, &w) in widths.iter().enumerate() {
        if let Some((rx, g)) = hole {
            if x >= rx - 0.5 {
                x += g;
                hole = None;
            }
        }
        let f = match added {
            Some((a, f)) if a == i => f.max(0.0),
            _ => 1.0,
        };
        out.push((x, w * f));
        x += (w + gap) * f;
    }
    out
}

/// Total content width of `boxes` (to the last chip's right edge).
pub fn content_width(boxes: &[(f32, f32)]) -> f32 {
    boxes.last().map(|&(x, w)| x + w).unwrap_or(0.0)
}

/// Stretch factor at slide progress `e` (LIFT_SPRING, may overshoot):
/// 1 + 0.4·sin(π·p_travel), exactly 1 at either end.
pub fn stretch(e: f32) -> f32 {
    if e <= 0.0 || e >= 1.0 {
        1.0
    } else {
        1.0 + 0.4 * (std::f32::consts::PI * e).sin()
    }
}

/// Selection fill box (x, w) travelling from box `a` to box `b` at progress
/// `e`: left edge and width ease, then the width stretches about the box centre.
pub fn fill_box(a: (f32, f32), b: (f32, f32), e: f32) -> (f32, f32) {
    let x = a.0 + (b.0 - a.0) * e;
    let w = (a.1 + (b.1 - a.1) * e).max(0.0);
    let s = stretch(e);
    let cx = x + w / 2.0;
    (cx - w * s / 2.0, w * s)
}

/// Whether a label centred at `centre` is drawn on the fill (`bg`) rather
/// than on the surface (`text`).
pub fn on_fill(centre: f32, fill: (f32, f32)) -> bool {
    centre >= fill.0 && centre <= fill.0 + fill.1
}

/// Scroll offset (positive, content moved left) that shows `b` fully with
/// `margin` in a `view` px wide viewport of `content` px, or None when it
/// already shows.
pub fn scroll_target(b: (f32, f32), scroll: f32, view: f32, content: f32, margin: f32) -> Option<f32> {
    let max = (content - view).max(0.0);
    let t = if b.0 - scroll < margin {
        b.0 - margin
    } else if b.0 + b.1 - scroll > view - margin {
        b.0 + b.1 - view + margin
    } else {
        return None;
    };
    let t = t.clamp(0.0, max);
    ((t - scroll).abs() > 0.5).then_some(t)
}

/// Pop-in of chip `i`: (rise dp, opacity, moving), staggered (capped at
/// `STAGGER_CAP`) on HOLD_SPRING.
pub fn pop_in(appeared_at: Option<Instant>, i: usize, now: Instant, k: f32) -> (f32, f32, bool) {
    let Some(at) = appeared_at else { return (0.0, 1.0, false) };
    let k = crate::menu::shorten(k);
    let start = stagger(at, i.min(STAGGER_CAP));
    let start = at + (start - at).mul_f32(k);
    if now < start {
        return (RISE, 0.0, true);
    }
    let (e, m) = spring_since(start, now, HOLD_SPRING, k);
    (RISE * (1.0 - e), e.clamp(0.0, 1.0), m)
}

/// Added chip's box factor 0 → 1 on SETTLE_SPRING (overshoots: a pop).
pub fn add_factor(at: Instant, now: Instant, k: f32) -> (f32, bool) {
    spring_since(at, now, SETTLE_SPRING, k)
}

/// Removed chip's remaining box factor 1 → 0 over 120 ms, accelerating.
pub fn remove_factor(at: Instant, now: Instant, k: f32) -> (f32, bool) {
    let k = crate::menu::shorten(k);
    let t = (now.saturating_duration_since(at).as_secs_f32() / k / REMOVE.as_secs_f32()).min(1.0);
    (1.0 - t * t, t < 1.0)
}

/// Scroll offset easing from `from` to `to` on SLIDE_SPRING (reduce motion: jumps).
pub fn scroll_at(from: f32, to: f32, at: Instant, now: Instant, k: f32) -> (f32, bool) {
    let (e, m) = spring_since(at, now, SLIDE_SPRING, k);
    (from + (to - from) * e, m)
}

/// Everything the row draws at `now`.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub boxes: Vec<(f32, f32)>,
    pub fill: (f32, f32),
    pub shake: f32,
    pub moving: bool,
}

impl ChipRowMotion {
    /// Label widths in px, measured only when the labels or the rem size
    /// change (not every animation frame).
    pub fn widths(&mut self, labels: &[SharedString], measure: impl Fn(&SharedString) -> f32) -> Vec<f32> {
        let r: f32 = rem_size().into();
        if self.measured.0.as_slice() != labels || self.measured.1 != r {
            self.measured = (labels.to_vec(), r, labels.iter().map(measure).collect());
        }
        self.measured.2.clone()
    }

    /// The selection fill and chip boxes at `now` for chip `widths` from `x0`.
    pub fn frame(&self, widths: &[f32], x0: f32, now: Instant, k: f32) -> Frame {
        let mut moving = false;
        let added = self.added.map(|(i, at)| {
            let (f, m) = add_factor(at, now, k);
            moving |= m;
            (i, if m { f } else { 1.0 })
        });
        let removed = self.removed.and_then(|(x, w, at)| {
            let (f, m) = remove_factor(at, now, k);
            moving |= m;
            m.then_some((x, w, f))
        });
        let boxes = layout(widths, x0, GAP, added, removed);
        let to = boxes.get(self.selected).copied().unwrap_or((x0, 0.0));
        let fill = match (self.selected_at, self.from) {
            (Some(at), Some(a)) if k > 0.0 => {
                let (e, m) = spring_since(at, now, LIFT_SPRING, k);
                moving |= m;
                if m { fill_box(a, to, e) } else { to }
            }
            _ => to,
        };
        let shake = match self.reject_at {
            Some(at) => {
                let (dx, m) = card_shake(at, now, k);
                moving |= m;
                dx
            }
            None => 0.0,
        };
        for i in 0..widths.len() {
            moving |= pop_in(self.appeared_at, i, now, k).2;
        }
        Frame { boxes, fill, shake, moving }
    }

    /// Selection changes to `i`: the fill slides from where it is now.
    pub fn select(&mut self, i: usize, widths: &[f32], x0: f32, now: Instant, k: f32) {
        if i == self.selected && self.selected_at.is_some() {
            return;
        }
        let cur = self.frame(widths, x0, now, k).fill;
        self.from = Some(cur);
        self.selected = i;
        self.selected_at = Some(now);
    }

    /// Sync with this frame's labels: a single insertion or removal animates;
    /// any other change just takes the new list.
    pub fn sync_labels(&mut self, labels: &[SharedString], now: Instant) {
        if self.labels.as_slice() == labels {
            return;
        }
        let old = std::mem::replace(&mut self.labels, labels.to_vec());
        if old.is_empty() {
            return;
        }
        if labels.len() == old.len() + 1 {
            if let Some(i) = (0..labels.len()).find(|&i| old.get(i) != labels.get(i)) {
                if old[i..] == labels[i + 1..] {
                    self.added = Some((i, now));
                    // A chip inserted before the selection re-indexes it: no slide.
                    if i <= self.selected && self.appeared_at.is_some() {
                        self.selected += 1;
                    }
                }
            }
        } else if labels.len() + 1 == old.len() {
            if let Some(i) = (0..old.len()).find(|&i| old.get(i) != labels.get(i)) {
                if old[i + 1..] == labels[i..] {
                    if let Some(&(x, w)) = self.boxes.get(i) {
                        self.removed = Some((x, w, now));
                    }
                    if i < self.selected {
                        self.selected -= 1;
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------- render

thread_local! {
    /// Set just before a `chip_row` call to draw it as glass: the bodies go,
    /// and the selected pill is pushed here (x, y, w, h, r, -2: a raised glass
    /// pill in the renderer's well) instead of being painted.
    pub static GLASS_SINK: std::cell::RefCell<Option<std::rc::Rc<std::cell::RefCell<Vec<[f32; 6]>>>>> = const { std::cell::RefCell::new(None) };
}

/// The chip row. `selected` is the app's current selection; `widths` the
/// labels' measured widths in px (`ChipRowMotion::widths`, Type::P); `taps`
/// one handler per chip; `disabled[i]` makes chip i refuse a tap with the
/// shake (missing entries are enabled); `marks[i]` (an accessibility node
/// probe) is laid over chip i's 48 dp hit area. Requests animation frames only while
/// something moves.
#[allow(clippy::too_many_arguments)]

pub fn chip_row(
    t: &Theme,
    id: &'static str,
    m: &mut ChipRowMotion,
    labels: &[SharedString],
    widths: &[f32],
    selected: usize,
    disabled: &[bool],
    scroll: &ScrollHandle,
    side: f32,
    k: f32,
    mut taps: Vec<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    mut marks: Vec<Option<AnyElement>>,
) -> AnyElement {
    let now = Instant::now();
    let (h, pad) = metrics();
    // Chip widths on the stack (no per-frame heap allocation for ≤ 16 chips).
    let mut buf = [0.0f32; 16];
    let heap: Vec<f32>;
    let chip_w: &[f32] = if widths.len() <= buf.len() {
        for (b, w) in buf.iter_mut().zip(widths) {
            *b = w + 2.0 * pad;
        }
        &buf[..widths.len()]
    } else {
        heap = widths.iter().map(|w| w + 2.0 * pad).collect();
        &heap
    };
    if m.appeared_at.is_none() {
        m.appeared_at = Some(now);
        m.selected = selected;
    }
    m.sync_labels(labels, now);
    let mut live = m.live.get();
    if live.user_scrolled {
        // The finger owns the scroll: stop easing it.
        m.scroll = None;
        live.user_scrolled = false;
    }
    if let Some(at) = live.reject.take() {
        m.reject_at = Some(at);
    }
    m.pressed = live.press.map(|p| p.0);
    if selected != m.selected {
        m.select(selected, chip_w, side, now, k);
        // Scroll the tapped chip fully into view (16 dp margin).
        let b = layout(chip_w, side, GAP, None, None);
        let view: f32 = scroll.bounds().size.width.into();
        let cur = -f32::from(scroll.offset().x);
        if let Some(&bx) = b.get(selected) {
            if let Some(to) = scroll_target(bx, cur, view, content_width(&b) + side, MARGIN) {
                m.scroll = Some((cur, to, now));
            }
        }
    }
    let f = m.frame(chip_w, side, now, k);
    let mut moving = f.moving;
    if let Some((a, b, at)) = m.scroll {
        let (x, mv) = scroll_at(a, b, at, now, k);
        scroll.set_offset(gpui::point(px(-x), px(0.0)));
        moving |= mv;
        if !mv {
            m.scroll = None;
        }
    }
    // Overscroll rubber band 8·tanh(o/8), back on SETTLE_SPRING (shortened under reduce motion).
    if live.over != 0.0 && live.over_last.is_some_and(|t| now.saturating_duration_since(t) > OVER_FALLBACK) {
        live.over_release = Some((overscroll_offset(live.over), now));
        live.over = 0.0;
    }
    let over = if let Some((from, at)) = live.over_release {
        let (o, mv) = overscroll_return(from, at, now, k);
        moving |= mv;
        if !mv {
            live.over_release = None;
        }
        o
    } else {
        if live.over != 0.0 {
            // Keep frames coming so the fallback release is seen.
            moving = true;
        }
        overscroll_offset(live.over)
    };
    // Press (HOLD_SPRING down and back up).
    let press = live.press.map(|(i, down, up)| {
        let (dy, mv) = press_offset(down, up, now, k);
        moving |= mv;
        (i, dy, up.is_none(), mv)
    });
    if press.is_some_and(|p| !p.2 && !p.3) {
        // Released and back at rest.
        live.press = None;
    }
    m.live.set(live);
    if !moving {
        m.added = None;
        m.removed = None;
        m.reject_at = None;
    }
    m.boxes = f.boxes.clone();
    let sel_pop = pop_in(m.appeared_at, m.selected, now, k);
    let press_dy = |i: usize| press.filter(|p| p.0 == i).map_or(0.0, |p| p.1);
    let held = |i: usize| press.is_some_and(|p| p.0 == i && p.2);

    // Hit targets are at least 48 dp tall: the row reserves the slop above and
    // below the 2 rem chips (negative margins keep the caller's layout).
    let hit_h = h.max(TARGET);
    let vpad = (hit_h - h) / 2.0;
    let row_h = h + SHADOW + PRESS + 2.0 * vpad;
    let glass = GLASS_SINK.with(|g| g.borrow_mut().take());
    let sunk = glass.is_some();
    let mut inner = div().relative().flex_none().w(px(content_width(&f.boxes) + side + SHADOW + TARGET / 2.0)).h(px(row_h)).left(px(f.shake + over));
    // Bodies: surface fill, 1 dp text outline; muted while held.
    for (i, &(x, w)) in f.boxes.iter().enumerate().filter(|_| glass.is_none()) {
        let (dy, op, _) = pop_in(m.appeared_at, i, now, k);
        let bg = if held(i) && i != m.selected { muted(t) } else { t.surface() };
        inner = inner.child(
            div().absolute().left(px(x)).top(px(vpad + dy + press_dy(i))).w(px(w)).h(px(h)).rounded(px(h / 2.0)).bg(c(bg)).border(px(OUTLINE)).border_color(c(t.text())).opacity(op),
        );
    }
    // Sticker shadow under the fill, then the fill (text colour, radius h/2).
    let (fx, fw) = f.fill;
    if let Some(out) = glass.clone() {
        // Glass: the renderer draws the pill (unclipped: it trims it to the well).
        inner = inner.child(
            div().absolute().left(px(fx)).top(px(vpad + sel_pop.0 + press_dy(m.selected))).w(px(fw)).h(px(h)).child(gpui::canvas(|_, _, _| {}, move |b, _, _, _| {
                out.borrow_mut().push([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), f32::from(b.size.height) / 2.0, -2.0]);
            }).absolute().inset_0()),
        );
    } else {
    inner = inner.child(
        div().absolute().left(px(fx)).top(px(vpad + sel_pop.0 + press_dy(m.selected))).w(px(fw)).h(px(h)).rounded(px(h / 2.0)).opacity(sel_pop.1).shadow(hard_shadow(t.accent(), SHADOW, SHADOW)).bg(c(t.text())),
    );
    }
    // Labels (clipped to their box, at final size).
    for (i, (&(x, w), label)) in f.boxes.iter().zip(labels).enumerate() {
        let (dy, op, _) = pop_in(m.appeared_at, i, now, k);
        let full = chip_w.get(i).copied().unwrap_or(w);
        let col = if glass.is_none() && on_fill(x + w / 2.0, f.fill) { t.bg() } else { t.text() };
        inner = inner.child(
            div()
                .absolute()
                .left(px(x))
                .top(px(vpad + dy + press_dy(i)))
                .w(px(w))
                .h(px(h))
                .rounded(px(h / 2.0))
                .overflow_hidden()
                .opacity(op)
                .child(div().absolute().left(px((w - full) / 2.0)).w(px(full)).h_full().flex().items_center().justify_center().whitespace_nowrap().ty(Type::P).text_color(c(col)).child(label.clone())),
        );
    }
    // Transparent hit targets, at least 48 × 48 dp, centred on each chip.
    for (i, &(x, w)) in f.boxes.iter().enumerate() {
        let hw = w.max(TARGET);
        let cell = m.live.clone();
        let up_cell = m.live.clone();
        let out_cell = m.live.clone();
        let mut hit = div()
            .id((id, i))
            .absolute()
            .left(px(x + w / 2.0 - hw / 2.0))
            .top(px(0.0))
            .w(px(hw))
            .h(px(hit_h))
            .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, window, _| {
                let mut l = cell.get();
                l.press = Some((i, Instant::now(), None));
                cell.set(l);
                window.refresh();
            })
            .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, window, _| {
                let mut l = up_cell.get();
                if let Some(p) = l.press.as_mut().filter(|p| p.2.is_none()) {
                    p.2 = Some(Instant::now());
                }
                up_cell.set(l);
                window.refresh();
            })
            .on_mouse_up_out(MouseButton::Left, move |_: &MouseUpEvent, window, _| {
                let mut l = out_cell.get();
                if let Some(p) = l.press.as_mut().filter(|p| p.0 == i && p.2.is_none()) {
                    p.2 = Some(Instant::now());
                }
                out_cell.set(l);
                window.refresh();
            });
        if disabled.get(i).copied().unwrap_or(false) {
            let cell = m.live.clone();
            hit = hit.on_click(move |_, window, _| {
                let mut l = cell.get();
                l.reject = Some(Instant::now());
                cell.set(l);
                window.refresh();
            });
        } else if let Some(tap) = taps.get_mut(i).map(|t| std::mem::replace(t, Box::new(|_, _, _| {}))) {
            hit = hit.on_click(tap);
        }
        if let Some(mk) = marks.get_mut(i).and_then(Option::take) {
            hit = hit.child(mk);
        }
        inner = inner.child(hit);
    }
    if moving {
        inner = inner.child(canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| {}).absolute().size_0());
    }
    let wheel = m.live.clone();
    let wheel_scroll = scroll.clone();
    // Edge fades hint there's more to scroll; each fades in over its first FADE dp of travel.
    let off = -f32::from(scroll.offset().x);
    let max = f32::from(scroll.max_offset().x);
    let (fade_l, fade_r) = ((off / FADE).clamp(0.0, 1.0), ((max - off) / FADE).clamp(0.0, 1.0));
    let overflows = max > 0.5;
    let fade = |angle: f32| div().absolute().top_0().bottom_0().w(px(FADE)).bg(linear_gradient(angle, linear_color_stop(c(t.bg()), 0.0), linear_color_stop(c(t.bg()).opacity(0.0), 1.0)));
    let row = div()
        .id(id)
        .w_full()
        .h(px(row_h))
        .mt(px(-vpad))
        .mb(px(-vpad))
        .overflow_x_scroll()
        .track_scroll(scroll)
        .on_scroll_wheel(move |e: &ScrollWheelEvent, window, cx| {
            let mut l = wheel.get();
            l.user_scrolled = true;
            if e.touch_phase == TouchPhase::Ended {
                if l.over != 0.0 {
                    l.over_release = Some((overscroll_offset(l.over), Instant::now()));
                    l.over = 0.0;
                }
            } else {
                let d = e.delta.pixel_delta(px(16.0));
                // Horizontal row: a vertical wheel scrolls it too.
                let dx = f32::from(if d.x != px(0.0) { d.x } else { d.y });
                let off = -f32::from(wheel_scroll.offset().x);
                let max = f32::from(wheel_scroll.max_offset().x);
                let n = overscroll_step(l.over, dx, off, max);
                if n != 0.0 {
                    l.over_release = None;
                    l.over_last = Some(Instant::now());
                }
                l.over = n;
            }
            wheel.set(l);
            window.refresh();
            // A row with more chips than fit owns its swipes: the page under it doesn't move.
            if f32::from(wheel_scroll.max_offset().x) > 0.5 { cx.stop_propagation() }
        })
        .child(inner);
    // In a well (paper / glass) its lip hides the ends; a flat-colour fade would show.
    if !overflows || sunk {
        return row.into_any_element();
    }
    div()
        .relative()
        .w_full()
        .child(row)
        .child(fade(90.0).left_0().opacity(fade_l))
        .child(fade(270.0).right_0().opacity(fade_r))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_ends_on_the_chips() {
        let (a, b) = ((16.0, 40.0), (100.0, 64.0));
        assert_eq!(fill_box(a, b, 0.0), a);
        assert_eq!(fill_box(a, b, 1.0), b);
        let mid = fill_box(a, b, 0.5);
        assert!(mid.1 > 52.0, "stretched in the middle: {mid:?}");
    }

    #[test]
    fn stretch_is_one_at_the_ends() {
        assert_eq!(stretch(0.0), 1.0);
        assert_eq!(stretch(1.0), 1.0);
        assert_eq!(stretch(1.05), 1.0);
        assert!((stretch(0.5) - 1.4).abs() < 1e-6);
    }

    #[test]
    fn label_flips_at_the_fill_edge() {
        let fill = (10.0, 20.0);
        assert!(!on_fill(9.999, fill));
        assert!(on_fill(10.0, fill));
        assert!(on_fill(30.0, fill));
        assert!(!on_fill(30.001, fill));
    }

    #[test]
    fn stagger_capped_at_8() {
        let at = Instant::now();
        let now = at + Duration::from_millis(24 * 8 + 1);
        // Chips past the cap start with chip 8.
        assert_eq!(pop_in(Some(at), 8, now, 1.0), pop_in(Some(at), 20, now, 1.0));
        assert_ne!(pop_in(Some(at), 7, now, 1.0), pop_in(Some(at), 8, now, 1.0));
    }

    #[test]
    fn layout_gaps_and_add_remove() {
        let b = layout(&[40.0, 50.0, 30.0], 16.0, 8.0, None, None);
        assert_eq!(b, vec![(16.0, 40.0), (64.0, 50.0), (122.0, 30.0)]);
        let half = layout(&[40.0, 50.0, 30.0], 16.0, 8.0, Some((1, 0.5)), None);
        assert_eq!(half[1], (64.0, 25.0));
        assert_eq!(half[2].0, 64.0 + 29.0);
        // Chip 1 (x 64, w 50) removed: chip 2 is now at index 1, gap closing.
        let r = layout(&[40.0, 30.0], 16.0, 8.0, None, Some((64.0, 50.0, 1.0)));
        assert_eq!(r[1].0, 122.0);
        let r = layout(&[40.0, 30.0], 16.0, 8.0, None, Some((64.0, 50.0, 0.0)));
        assert_eq!(r[1].0, 64.0);
    }

    #[test]
    fn scroll_into_view_with_margin() {
        // Chip at 300..360 in a 200 wide view, content 500.
        assert_eq!(scroll_target((300.0, 60.0), 0.0, 200.0, 500.0, 16.0), Some(176.0));
        assert_eq!(scroll_target((20.0, 40.0), 100.0, 200.0, 500.0, 16.0), Some(4.0));
        assert_eq!(scroll_target((50.0, 40.0), 0.0, 200.0, 500.0, 16.0), None);
    }

    #[test]
    fn reduce_motion_shortens_never_cuts() {
        let now = Instant::now();
        let mut m = ChipRowMotion { appeared_at: Some(now), ..Default::default() };
        let w = [40.0, 50.0];
        m.select(1, &w, 0.0, now, 0.0);
        m.added = Some((0, now));
        // A legacy 0 plays at the 0.25x floor: moving now, at rest soon after.
        let f = m.frame(&w, 0.0, now, 0.0);
        assert!(f.moving);
        let later = now + Duration::from_secs(1);
        let f = m.frame(&w, 0.0, later, 0.0);
        assert!(!f.moving);
        assert_eq!(f.fill, (48.0, 50.0));
        assert!(pop_in(Some(now), 3, now, 0.0).2);
        assert_eq!(pop_in(Some(now), 3, later, 0.0), (0.0, 1.0, false));
    }

    #[test]
    fn slide_moves_then_rests() {
        let at = Instant::now();
        let mut m = ChipRowMotion::default();
        let w = [40.0, 50.0];
        m.select(1, &w, 0.0, at, 1.0);
        assert_eq!(m.from, Some((0.0, 40.0)));
        let f = m.frame(&w, 0.0, at + Duration::from_millis(60), 1.0);
        assert!(f.moving && f.fill.0 > 0.0 && f.fill.0 < 48.0);
        let f = m.frame(&w, 0.0, at + Duration::from_secs(3), 1.0);
        assert!(!f.moving);
        assert_eq!(f.fill, (48.0, 50.0));
    }

    #[test]
    fn sync_spots_single_add_and_remove() {
        let now = Instant::now();
        let s = |v: &[&str]| v.iter().map(|x| SharedString::from(x.to_string())).collect::<Vec<_>>();
        let mut m = ChipRowMotion::default();
        m.sync_labels(&s(&["All", "a", "c"]), now);
        assert!(m.added.is_none());
        m.boxes = vec![(0.0, 10.0), (18.0, 10.0), (36.0, 10.0)];
        m.sync_labels(&s(&["All", "a", "b", "c"]), now);
        assert_eq!(m.added.map(|a| a.0), Some(2));
        m.boxes = vec![(0.0, 10.0), (18.0, 10.0), (36.0, 10.0), (54.0, 10.0)];
        m.sync_labels(&s(&["All", "b", "c"]), now);
        assert_eq!(m.removed.map(|r| r.0), Some(18.0));
    }

    #[test]
    fn reindex_does_not_slide() {
        let now = Instant::now();
        let s = |v: &[&str]| v.iter().map(|x| SharedString::from(x.to_string())).collect::<Vec<_>>();
        let mut m = ChipRowMotion { appeared_at: Some(now), selected: 2, ..Default::default() };
        m.sync_labels(&s(&["All", "a", "b"]), now);
        m.boxes = vec![(0.0, 10.0), (18.0, 10.0), (36.0, 10.0)];
        // "a" removed: "b" is now index 1 and stays selected without a slide.
        m.sync_labels(&s(&["All", "b"]), now);
        assert_eq!(m.selected, 1);
        // "x" inserted before it: index 2 again.
        m.sync_labels(&s(&["All", "x", "b"]), now);
        assert_eq!(m.selected, 2);
    }

    #[test]
    fn press_holds_then_returns() {
        let at = Instant::now();
        assert_eq!(press_offset(at, None, at + Duration::from_secs(2), 1.0), (PRESS, false));
        let (dy, mv) = press_offset(at, Some(at + Duration::from_secs(2)), at + Duration::from_secs(5), 1.0);
        assert!(!mv && dy.abs() < 1e-6);
        // Reduce motion shortens, never cuts.
        assert!(press_offset(at, None, at, 0.0).1 || press_offset(at, None, at, 0.0).0 == PRESS);
    }

    #[test]
    fn overscroll_only_past_the_ends() {
        assert_eq!(overscroll_step(0.0, 5.0, 0.0, 100.0), 5.0);
        assert_eq!(overscroll_step(0.0, 5.0, 50.0, 100.0), 0.0);
        assert_eq!(overscroll_step(0.0, -5.0, 100.0, 100.0), -5.0);
        assert_eq!(overscroll_step(5.0, -8.0, 0.0, 100.0), 0.0);
        assert!(overscroll_offset(1000.0) <= 8.0);
    }
}
