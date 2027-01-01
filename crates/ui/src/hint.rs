//! Hint capsule (Phase 3.7 spec R): rises in, morphs its width to new text
//! with a label cross-fade, fades on an accepted drop, shakes then fades on a
//! refused one, and as a toast holds 2 s then sinks away.
//!
//! Inverted like the search pill: `text` fill, `bg` label, P type, 2 rem tall,
//! 1 rem side padding. Timing from caller instants; `k` = 0 is reduce motion
//! (end states only).

use std::time::{Duration, Instant};

use gpui::{canvas, div, prelude::*, px, AnyElement, SharedString};
use tang_theme::Theme;

use crate::icon::motion::LIFT_SPRING;
use crate::menu::{shake_dur, spring_since};
use crate::{c, Type, TypeExt};

pub const RISE: f32 = 6.0;
pub const CROSSFADE: Duration = Duration::from_millis(120);
pub const FADE: Duration = Duration::from_millis(100);
pub const TOAST_HOLD: Duration = Duration::from_secs(2);
pub const TOAST_FADE: Duration = Duration::from_millis(160);

#[derive(Clone, Debug)]
pub struct HintMotion {
    pub text: SharedString,
    pub shown_at: Instant,
    pub text_changed_at: Option<Instant>,
    /// Label before the last change (cross-fades out).
    pub prev_text: SharedString,
    /// Capsule width when the text changed.
    pub prev_width: f32,
    pub dismissed_at: Option<Instant>,
    pub refused_at: Option<Instant>,
    /// Toast: no drag in progress; hold, then sink away.
    pub toast: bool,
}

/// What the capsule draws at `now`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HintFrame {
    pub dx: f32,
    /// Vertical offset (dp, + = down).
    pub dy: f32,
    pub opacity: f32,
    pub width: f32,
    /// (old label opacity, new label opacity).
    pub labels: (f32, f32),
    /// Fully gone (drop the state).
    pub gone: bool,
    pub moving: bool,
}

fn el(a: Instant, now: Instant, k: f32) -> f32 {
    now.saturating_duration_since(a).as_secs_f32() / k
}

/// How long a refused hint lives after the drop: shake, then fade.
pub fn refused_total() -> Duration {
    shake_dur() + FADE
}

impl HintMotion {
    pub fn new(text: impl Into<SharedString>, now: Instant) -> Self {
        let text = text.into();
        Self { prev_text: text.clone(), text, shown_at: now, text_changed_at: None, prev_width: 0.0, dismissed_at: None, refused_at: None, toast: false }
    }

    pub fn toast(text: impl Into<SharedString>, now: Instant) -> Self {
        Self { toast: true, ..Self::new(text, now) }
    }

    /// New text: the width morphs from the capsule's width at `now`.
    pub fn set_text(&mut self, text: impl Into<SharedString>, width_now: f32, now: Instant) {
        let text = text.into();
        if text == self.text {
            return;
        }
        self.prev_text = std::mem::replace(&mut self.text, text);
        self.prev_width = width_now;
        self.text_changed_at = Some(now);
    }

    pub fn accept(&mut self, now: Instant) {
        self.dismissed_at.get_or_insert(now);
    }

    pub fn refuse(&mut self, now: Instant) {
        if self.dismissed_at.is_none() {
            self.refused_at = Some(now);
            self.dismissed_at = Some(now);
        }
    }

    /// The capsule at `now` for the current text's capsule width `width`.
    pub fn frame(&self, width: f32, now: Instant, k: f32) -> HintFrame {
        let k = crate::menu::shorten(k);
        let mut moving = false;
        let (e, m) = spring_since(self.shown_at, now, LIFT_SPRING, k);
        moving |= m;
        let mut dy = RISE * (1.0 - e);
        let mut opacity = e.clamp(0.0, 1.0);
        let (mut w, mut labels) = (width, (0.0, 1.0));
        if let Some(at) = self.text_changed_at {
            let (e, m) = spring_since(at, now, LIFT_SPRING, k);
            moving |= m;
            if m {
                w = self.prev_width + (width - self.prev_width) * e;
            }
            let q = (el(at, now, k) / CROSSFADE.as_secs_f32()).min(1.0);
            moving |= q < 1.0;
            labels = (1.0 - q, q);
        }
        let mut dx = 0.0;
        let mut gone = false;
        let fade = |start: f32, dur: Duration| ((el(self.shown_at, now, k).max(0.0) - start) / dur.as_secs_f32()).clamp(0.0, 1.0);
        if let Some(at) = self.dismissed_at {
            let t = el(at, now, k);
            let shake = if self.refused_at.is_some() { shake_dur().as_secs_f32() } else { 0.0 };
            if t < shake {
                dx = crate::pill::head_shake(crate::pill::shake_progress(t / shake)) * 0.5;
                moving = true;
            } else {
                let q = ((t - shake) / FADE.as_secs_f32() + 1e-4).min(1.0);
                gone = q >= 1.0;
                opacity *= if gone { 0.0 } else { 1.0 - q };
                moving |= !gone;
            }
        } else if self.toast {
            let hold = TOAST_HOLD.as_secs_f32();
            let q = fade(hold, TOAST_FADE);
            if q > 0.0 {
                dy += RISE * q;
                opacity *= 1.0 - q;
            }
            gone = q >= 1.0;
            // A toast waits through its hold: keep frames coming only while it moves.
            moving |= q > 0.0 && !gone;
        }
        HintFrame { dx, dy, opacity, width: w, labels, gone, moving: moving && !gone }
    }

    /// When a waiting toast next needs a frame (its sink start), if any.
    pub fn wake_at(&self) -> Option<Instant> {
        (self.toast && self.dismissed_at.is_none()).then_some(self.shown_at + TOAST_HOLD)
    }
}

/// Capsule width (px) for a label `text_w` px wide: 1 rem padding each side.
pub fn width_for(text_w: f32) -> f32 {
    let r: f32 = crate::rem_size().into();
    text_w + 2.0 * r
}

/// The capsule, centred on its parent's width. Requests frames while moving.
pub fn hint(t: &Theme, m: &HintMotion, f: &HintFrame) -> AnyElement {
    let r: f32 = crate::rem_size().into();
    let label = |s: SharedString, op: f32| {
        div().absolute().inset_0().flex().items_center().justify_center().whitespace_nowrap().opacity(op).child(s)
    };
    let mut cap = div()
        .relative()
        .left(px(f.dx))
        .top(px(f.dy))
        .w(px(f.width))
        .h(px(2.0 * r))
        .rounded(px(r))
        .overflow_hidden()
        .text_color(c(if crate::skin::on() { t.text() } else { t.bg() }))
        .ty(Type::P)
        .opacity(f.opacity);
    // v2: a drop of glass over the page.
    cap = if crate::skin::on() { cap.child(crate::skin::level(f.opacity)).child(crate::skin::float(r)) } else { cap.bg(c(t.text())) };
    if f.labels.0 > 0.0 {
        cap = cap.child(label(m.prev_text.clone(), f.labels.0));
    }
    cap = cap.child(label(m.text.clone(), f.labels.1));
    if f.moving {
        cap = cap.child(canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| {}).absolute().size_0());
    }
    div().flex().justify_center().child(cap).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_ends_on_the_new_text() {
        let at = Instant::now();
        let mut m = HintMotion::new("Home is full", at);
        m.set_text("Drop to add Maps to the dock", 100.0, at);
        let mid = m.frame(240.0, at + Duration::from_millis(50), 1.0);
        assert!(mid.width > 100.0 && mid.width < 240.0, "{mid:?}");
        let end = m.frame(240.0, at + Duration::from_secs(2), 1.0);
        assert_eq!(end.width, 240.0);
        assert_eq!(end.labels, (0.0, 1.0));
    }

    #[test]
    fn refused_shakes_then_fades_in_1060_ms() {
        assert_eq!(refused_total(), Duration::from_millis(1060));
        let at = Instant::now();
        let mut m = HintMotion::new("Home is full", at);
        let drop = at + Duration::from_secs(1);
        m.refuse(drop);
        let shaking = m.frame(100.0, drop + Duration::from_millis(400), 1.0);
        assert!(shaking.dx != 0.0 && shaking.opacity == 1.0 && shaking.moving);
        let fading = m.frame(100.0, drop + Duration::from_millis(1010), 1.0);
        assert!(fading.opacity > 0.0 && fading.opacity < 1.0);
        let end = m.frame(100.0, drop + Duration::from_millis(1060), 1.0);
        assert!(end.gone && !end.moving && end.opacity == 0.0);
    }

    #[test]
    fn accepted_fades_100_ms() {
        let at = Instant::now();
        let mut m = HintMotion::new("x", at);
        m.accept(at + Duration::from_secs(1));
        assert!(!m.frame(10.0, at + Duration::from_millis(1099), 1.0).gone);
        assert!(m.frame(10.0, at + Duration::from_millis(1100), 1.0).gone);
    }

    #[test]
    fn toast_holds_then_sinks() {
        let at = Instant::now();
        let m = HintMotion::toast("Home is full", at);
        let held = m.frame(10.0, at + Duration::from_millis(1500), 1.0);
        assert_eq!((held.dy, held.opacity, held.moving), (0.0, 1.0, false));
        let sink = m.frame(10.0, at + Duration::from_millis(2080), 1.0);
        assert!(sink.dy > 0.0 && sink.opacity < 1.0 && sink.moving);
        assert!(m.frame(10.0, at + Duration::from_millis(2160), 1.0).gone);
    }

    #[test]
    fn reduce_motion_shortens_never_cuts() {
        let at = Instant::now();
        let mut m = HintMotion::new("a", at);
        m.set_text("bb", 10.0, at);
        // A legacy 0 plays at the 0.25x floor: still moving on the first frame.
        assert!(m.frame(20.0, at, 0.0).moving);
        let f = m.frame(20.0, at + Duration::from_secs(2), 0.0);
        assert!(!f.moving);
        assert_eq!((f.width, f.opacity, f.labels), (20.0, 1.0, (0.0, 1.0)));
        m.refuse(at + Duration::from_secs(2));
        assert!(m.frame(20.0, at + Duration::from_secs(4), 0.0).gone);
    }
}
