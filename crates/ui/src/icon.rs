//! App icons with motion: the same sticker as the search pill, so icons share
//! its cheerful disposition. The system owns the icon's shape (the adaptive-
//! icon mask; see [`crate::icon_shape`]), so the outline never morphs; what
//! moves is the icon over a static hard shadow cut to that same shape.
//!
//! | Moment | Motion | Says |
//! |---|---|---|
//! | Finger down | body presses 2 dp into its shadow | heard you |
//! | Release | springs back with a little overshoot | let go |
//! | Launch | deeper 4 dp press, slower release | opening |
//! | Long-press (menu, drag) | lifts 4 dp up-left, the shadow reads 8 dp | picked up |
//! | Drop refused | a beat, then a head shake | can't go there |
//! | Drop accepted | settles with a small bounce | placed |
//! | Appear | rises 6 dp and fades in, staggered by the caller | here I am |
//!
//! Held states (`pressed`, `lifted`) are springs keyed by the icon's element id
//! (a newly mounted spring starts at its target, so they never replay).
//! One-shot moments (launch, settle, reject, appear) are timed from instants
//! the caller keeps: GPUI forgets an element's animation state when it leaves
//! the screen, so a counter-keyed one-shot would replay every time home
//! reappears (after search, after the drawer). Everything respects
//! [`gpui::App::reduce_motion`].

use std::time::{Duration, Instant};

use gpui::{
    div, px, sampled_easing, AnimationExt, AnyElement, App, Div, ElementId, IntoElement, ParentElement, SharedString,
    SpringAnimation, SpringConfig, Styled, Window,
};
use launcher_theme::Theme;

use crate::pill::{head_shake, shake_progress};
use crate::{c, icon_shaped};

/// Motion constants, in dp; springs as (stiffness, damping, mass). They match
/// the pill's so the whole home screen moves with one personality.
pub mod motion {
    /// Shadow offset at rest; a press or launch lands the icon exactly on it
    /// (deeper would show the shadow on the wrong side).
    pub const SHADOW: f32 = 2.0;
    pub const PRESS: f32 = SHADOW;
    pub const LAUNCH: f32 = SHADOW;
    pub const LIFT: f32 = 4.0;
    pub const RISE: f32 = 6.0;
    /// Appear stagger between neighbouring icons.
    pub const STAGGER_MS: u64 = 24;
    pub const HOLD_SPRING: (f32, f32, f32) = (600.0, 22.0, 1.0);
    pub const LIFT_SPRING: (f32, f32, f32) = (400.0, 28.0, 1.0);
    pub const LAUNCH_SPRING: (f32, f32, f32) = (300.0, 16.0, 1.0);
    pub const SETTLE_SPRING: (f32, f32, f32) = (500.0, 18.0, 1.0);
    /// Page settle, page edge release, folder open (ζ ≈ 0.795, < 280 ms to 2%).
    pub const PAGE_SPRING: (f32, f32, f32) = (380.0, 31.0, 1.0);
    /// Alpha, scrim, colour: critically damped, never overshoots (~200 ms).
    pub const FADE_SPRING: (f32, f32, f32) = (800.0, 57.0, 1.0);
    /// Exits and folder close: ≈ PAGE scaled 1.36× (< 210 ms to 2%).
    pub const CLOSE_SPRING: (f32, f32, f32) = (700.0, 42.0, 1.0);
    /// Re-rank / scroll slide spring (ζ ≈ 0.63, ~250 ms, a little overshoot).
    pub const SLIDE_SPRING: (f32, f32, f32) = (500.0, 28.0, 1.0);
    /// Staggers are capped at this many steps.
    pub const STAGGER_CAP: usize = 8;
}
use motion::*;

fn spring((k, d, m): (f32, f32, f32)) -> SpringConfig {
    SpringConfig::new(k, d, m)
}

/// What an icon is doing. Bump a counter to play its moment once.
#[derive(Clone, Copy, Debug, Default)]
pub struct IconMotion {
    /// Finger down on it (held: springs in and out).
    pub pressed: bool,
    /// Picked up: popup open or being dragged (held).
    pub lifted: bool,
    /// When it was launched / dropped / refused; each plays once from then.
    pub launch_at: Option<Instant>,
    pub settle_at: Option<Instant>,
    pub reject_at: Option<Instant>,
    /// When it appeared (drawer opening, results, a new app), if it should pop in.
    pub appear_at: Option<Instant>,
}

/// The letter-tile face (no shadow: the sticker draws it) in the current icon shape.
pub fn letter_face(t: &Theme, size: f32, label: &str) -> Div {
    let letter: SharedString = label.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default().into();
    icon_shaped(div(), size)
        .size(px(size))
        .flex_none()
        .bg(c(t.accent()))
        .flex()
        .items_center()
        .justify_center()
        .text_color(c(t.bg()))
        .child(letter)
}

/// Progress 0..1 of a one-shot that started at `at` and lasts `dur`; None once
/// it is over (or never started). Sets `moving` while it runs.
fn progress(at: Option<Instant>, dur: Duration, reduce: bool, moving: &mut bool) -> Option<f32> {
    let at = at?;
    if reduce {
        return None;
    }
    let k = Instant::now().saturating_duration_since(at).as_secs_f32() / dur.as_secs_f32();
    if k >= 1.0 {
        return None;
    }
    *moving = true;
    Some(k.max(0.0))
}

/// An icon as a sticker. `face` is the icon itself (a masked icon image or
/// [`letter_face`]), `size` its side in dp, `id` a stable id for this icon
/// (its springs live there). The caller passes `window`/`cx` for the appear
/// timing (and to keep frames coming while it plays).
pub fn animated_icon(
    t: &Theme,
    id: impl Into<ElementId>,
    m: IconMotion,
    size: f32,
    face: impl IntoElement,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let (el, moving) = animated_icon_ex(t, id, m, size, face, cx.reduce_motion());
    if moving {
        window.request_animation_frame();
    }
    el
}

/// As [`animated_icon`] without a window: returns whether a timed moment is
/// still running, so the caller can request the next frame itself.
pub fn animated_icon_ex(t: &Theme, id: impl Into<ElementId>, m: IconMotion, size: f32, face: impl IntoElement, reduce: bool) -> (AnyElement, bool) {
    let mut moving = false;
    let id: ElementId = id.into();
    // Held press and lift, as springs on stable ids.
    let body = div()
        .relative()
        .size(px(size))
        .child(face)
        .with_spring(
            (SharedString::from(format!("icon-press-{id:?}")), 0usize),
            SpringAnimation::new(spring(HOLD_SPRING)).to(if m.pressed { 1.0f32 } else { 0.0 }),
            |w, v: f32| {
                let d = px(PRESS * v);
                w.top(d).left(d)
            },
        )
        .into_any_element();
    // Launch and settle: a press that springs back (overshooting a touch).
    let mut dip = 0.0;
    for (at, depth, cfg) in [(m.launch_at, LAUNCH, LAUNCH_SPRING), (m.settle_at, PRESS, SETTLE_SPRING)] {
        let (dur, ease) = sampled_easing(spring(cfg), 0.001);
        if let Some(k) = progress(at, dur, reduce, &mut moving) {
            dip += depth * (1.0 - ease(k));
        }
    }
    let body = div().relative().size(px(size)).top(px(dip)).left(px(dip)).child(body);
    let body = div()
        .relative()
        .size(px(size))
        .child(body)
        .with_spring(
            (SharedString::from(format!("icon-lift-{id:?}")), 0usize),
            SpringAnimation::new(spring(LIFT_SPRING)).to(if m.lifted { 1.0f32 } else { 0.0 }),
            |w, v: f32| {
                let d = px(-LIFT * v);
                w.top(d).left(d)
            },
        );

    // Sticker: a static hard shadow in the icon's (system) shape.
    let shadow = icon_shaped(div(), size).absolute().top(px(SHADOW)).left(px(SHADOW)).size(px(size)).bg(c(t.text()));
    let sticker = div().relative().size(px(size)).flex_none().child(shadow).child(body);

    // Drop refused: the whole sticker shakes its head (the pill's shake, at half travel).
    let shake_dur = Duration::from_millis(crate::pill::motion::SHAKE_DELAY_MS + crate::pill::motion::WIGGLE_MS);
    let shake = progress(m.reject_at, shake_dur, reduce, &mut moving).map_or(0.0, |v| head_shake(shake_progress(v)) * 0.5);
    let sticker = sticker.left(px(shake));

    // Appear: rise and fade in, timed from the caller's appear_at.
    let (dur, ease) = sampled_easing(spring(HOLD_SPRING), 0.001);
    let v = match m.appear_at {
        Some(at) if !reduce => {
            let k = Instant::now().saturating_duration_since(at).as_secs_f32() / dur.as_secs_f32();
            if k < 1.0 {
                moving = true;
                if k <= 0.0 { 0.0 } else { ease(k) }
            } else {
                1.0
            }
        }
        _ => 1.0,
    };
    let el = div()
        .relative()
        .top(px(RISE * (1.0 - v)))
        .opacity(v.clamp(0.0, 1.0))
        // Room for the shadow so it is never clipped by the cell.
        .pr(px(SHADOW))
        .pb(px(SHADOW))
        .child(sticker)
        .into_any_element();
    (el, moving)
}

/// Staggered appear time for the `i`-th icon of a group that appeared at `start`.
pub fn stagger(start: Instant, i: usize) -> Instant {
    start + Duration::from_millis(STAGGER_MS * i as u64)
}
