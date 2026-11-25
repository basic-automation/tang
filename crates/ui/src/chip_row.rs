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

use std::time::{Duration, Instant};

use gpui::{canvas, div, prelude::*, px, AnyElement, App, ClickEvent, ScrollHandle, SharedString, Window};
use launcher_theme::Theme;

use crate::icon::motion::{HOLD_SPRING, LIFT_SPRING, SETTLE_SPRING};
use crate::menu::{card_shake, muted, spring_since};
use crate::results_motion::{SLIDE_SPRING, STAGGER_CAP};
use crate::{c, hard_shadow, rem_size, stagger, Type, TypeExt};

/// Selected chip's sticker shadow (dp).
pub const SHADOW: f32 = 2.0;
/// How far a held chip moves into its shadow (dp).
pub const PRESS: f32 = 2.0;
/// Gap between chips (dp).
pub const GAP: f32 = 8.0;
/// Scroll-into-view margin (dp).
pub const MARGIN: f32 = 16.0;
/// Pop-in rise (dp).
pub const RISE: f32 = 6.0;
/// Removed chip collapse.
pub const REMOVE: Duration = Duration::from_millis(120);
/// Outline of unselected chips (1 dp line, exempt from the size rule).
pub const OUTLINE: f32 = 1.0;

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
    if k <= 0.0 {
        return (0.0, 1.0, false);
    }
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
    if k <= 0.0 {
        return (0.0, false);
    }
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
                }
            }
        } else if labels.len() + 1 == old.len() {
            if let Some(i) = (0..old.len()).find(|&i| old.get(i) != labels.get(i)) {
                if old[i + 1..] == labels[i..] {
                    if let Some(&(x, w)) = self.boxes.get(i) {
                        self.removed = Some((x, w, now));
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------- render

/// The chip row. `selected` is the app's current selection; `widths` the
/// labels' measured widths in px (`measure_cx`, Type::P); `taps` one handler
/// per chip. Requests animation frames only while something moves.
#[allow(clippy::too_many_arguments)]
pub fn chip_row(
    t: &Theme,
    id: &'static str,
    m: &mut ChipRowMotion,
    labels: &[SharedString],
    widths: &[f32],
    selected: usize,
    scroll: &ScrollHandle,
    side: f32,
    k: f32,
    mut taps: Vec<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
) -> AnyElement {
    let now = Instant::now();
    let (h, pad) = metrics();
    let chip_w: Vec<f32> = widths.iter().map(|w| w + 2.0 * pad).collect();
    if m.appeared_at.is_none() {
        m.appeared_at = Some(now);
        m.selected = selected;
    }
    m.sync_labels(labels, now);
    if selected != m.selected {
        m.select(selected, &chip_w, side, now, k);
        // Scroll the tapped chip fully into view (16 dp margin).
        let b = layout(&chip_w, side, GAP, None, None);
        let view: f32 = scroll.bounds().size.width.into();
        let cur = -f32::from(scroll.offset().x);
        if let Some(&bx) = b.get(selected) {
            if let Some(to) = scroll_target(bx, cur, view, content_width(&b) + side, MARGIN) {
                if k <= 0.0 {
                    scroll.set_offset(gpui::point(px(-to), px(0.0)));
                } else {
                    m.scroll = Some((cur, to, now));
                }
            }
        }
    }
    let f = m.frame(&chip_w, side, now, k);
    let mut moving = f.moving;
    if let Some((a, b, at)) = m.scroll {
        let (x, mv) = scroll_at(a, b, at, now, k);
        scroll.set_offset(gpui::point(px(-x), px(0.0)));
        moving |= mv;
        if !mv {
            m.scroll = None;
        }
    }
    if !moving {
        m.added = None;
        m.removed = None;
        m.reject_at = None;
    }
    m.boxes = f.boxes.clone();
    let sel_pop = pop_in(m.appeared_at, m.selected, now, k);

    let mut inner = div().relative().flex_none().w(px(content_width(&f.boxes) + side + SHADOW)).h(px(h + SHADOW + PRESS)).left(px(f.shake));
    // Bodies: surface fill, 1 dp text outline; muted while held.
    for (i, &(x, w)) in f.boxes.iter().enumerate() {
        let (dy, op, _) = pop_in(m.appeared_at, i, now, k);
        inner = inner.child(
            div().absolute().left(px(x)).top(px(dy)).w(px(w)).h(px(h)).rounded(px(h / 2.0)).bg(c(t.surface())).border(px(OUTLINE)).border_color(c(t.text())).opacity(op),
        );
    }
    // Sticker shadow under the fill, then the fill (text colour, radius h/2).
    let (fx, fw) = f.fill;
    inner = inner
        .child(div().absolute().left(px(fx)).top(px(sel_pop.0)).w(px(fw)).h(px(h)).rounded(px(h / 2.0)).opacity(sel_pop.1).shadow(hard_shadow(t.accent(), SHADOW, SHADOW)).bg(c(t.text())));
    // Labels (clipped to their box, at final size) and hit areas.
    for (i, (&(x, w), label)) in f.boxes.iter().zip(labels).enumerate() {
        let (dy, op, _) = pop_in(m.appeared_at, i, now, k);
        let full = chip_w.get(i).copied().unwrap_or(w);
        let col = if on_fill(x + w / 2.0, f.fill) { t.bg() } else { t.text() };
        let selected_here = i == m.selected;
        let mut hit = div()
            .id((id, i))
            .absolute()
            .left(px(x))
            .top(px(dy))
            .w(px(w))
            .h(px(h))
            .rounded(px(h / 2.0))
            .overflow_hidden()
            .opacity(op)
            .child(div().absolute().left(px((w - full) / 2.0)).w(px(full)).h_full().flex().items_center().justify_center().whitespace_nowrap().ty(Type::P).text_color(c(col)).child(label.clone()));
        if !selected_here {
            hit = hit.active(|s| s.bg(c(muted(t))).top(px(dy + PRESS)));
        } else {
            hit = hit.active(|s| s.top(px(dy + PRESS)));
        }
        if let Some(tap) = taps.get_mut(i).map(|t| std::mem::replace(t, Box::new(|_, _, _| {}))) {
            hit = hit.on_click(tap);
        }
        inner = inner.child(hit);
    }
    if moving {
        inner = inner.child(canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| {}).absolute().size_0());
    }
    div().id(id).w_full().h(px(h + SHADOW + PRESS)).overflow_x_scroll().track_scroll(scroll).child(inner).into_any_element()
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
    fn reduce_motion_end_states() {
        let now = Instant::now();
        let mut m = ChipRowMotion { appeared_at: Some(now), ..Default::default() };
        let w = [40.0, 50.0];
        m.select(1, &w, 0.0, now, 0.0);
        m.added = Some((0, now));
        m.reject_at = Some(now);
        let f = m.frame(&w, 0.0, now, 0.0);
        assert!(!f.moving);
        assert_eq!(f.fill, (48.0, 50.0));
        assert_eq!(f.shake, 0.0);
        assert_eq!(pop_in(Some(now), 3, now, 0.0), (0.0, 1.0, false));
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
}
