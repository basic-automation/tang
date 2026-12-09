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

use crate::motion_ext::sampled_easing;
use std::time::{Duration, Instant};

use gpui::{
    div, px, AnimationExt, AnyElement, App, Div, ElementId, IntoElement, ParentElement, SharedString,
    SpringAnimation, SpringConfig, Styled, Window,
};
use tang_theme::Theme;

use crate::pill::{head_shake, shake_progress};
use crate::c;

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
    pub const STAGGER_MS: u64 = tang_motion::Stagger::new(24, 8).step_ms as u64;
    pub const HOLD_SPRING: (f32, f32, f32) = tang_motion::tokens::HOLD.tuple();
    pub const LIFT_SPRING: (f32, f32, f32) = tang_motion::tokens::LIFT.tuple();
    pub const LAUNCH_SPRING: (f32, f32, f32) = tang_motion::tokens::LAUNCH.tuple();
    pub const SETTLE_SPRING: (f32, f32, f32) = tang_motion::tokens::SETTLE.tuple();
    /// Page settle, page edge release, folder open (ζ ≈ 0.795, < 280 ms to 2%).
    pub const PAGE_SPRING: (f32, f32, f32) = tang_motion::tokens::PAGE.tuple();
    /// Alpha, scrim, colour: critically damped, never overshoots (~200 ms).
    pub const FADE_SPRING: (f32, f32, f32) = tang_motion::tokens::FADE.tuple();
    /// Exits and folder close: ≈ PAGE scaled 1.36× (< 210 ms to 2%).
    pub const CLOSE_SPRING: (f32, f32, f32) = tang_motion::tokens::FOLDER_CLOSE.tuple();
    /// Re-rank / scroll slide spring (ζ ≈ 0.63, ~250 ms, a little overshoot).
    pub const SLIDE_SPRING: (f32, f32, f32) = tang_motion::tokens::SLIDE.tuple();
    /// Staggers are capped at this many steps.
    pub const STAGGER_CAP: usize = 8;

    /// Page edge stretch asymptote, dp (32 + 16).
    pub const EDGE_STRETCH: f32 = 48.0;
    /// Page follow-through: the leading column lags at most this far, dp.
    pub const FOLLOW_LAG: f32 = 6.0;

    /// Rubber-band `x` dp of overshoot (either sign) toward the asymptote `d`.
    /// Monotonic, 0 at 0, never reaches `d`; dragging back retraces it.
    pub fn rubber(x: f32, d: f32) -> f32 {
        let a = x.abs();
        x.signum() * d * (1.0 - 1.0 / (a * 0.55 / d + 1.0))
    }

    /// Column index counted from the edge leading the motion (0 = leading).
    /// `travel` is the content's direction on screen (< 0 = moving left),
    /// already multiplied by the page direction (RTL flips it).
    pub fn lead_index(col: usize, cols: usize, travel: f32) -> usize {
        if travel < 0.0 { col } else { cols.saturating_sub(1).saturating_sub(col) }
    }

    /// Follow-through lag (dp, ≥ 0, applied against travel) of leading-index
    /// column `j` of `cols` after a release at `v_px_s` on a `vw` wide pager.
    pub fn follow_lag(v_px_s: f32, vw: f32, j: usize, cols: usize) -> f32 {
        if cols < 2 || vw <= 0.0 {
            return 0.0;
        }
        let lag = FOLLOW_LAG * (v_px_s.abs() / (4.0 * vw)).clamp(0.0, 1.0);
        lag * (cols - 1).saturating_sub(j) as f32 / (cols - 1) as f32
    }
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
    crate::icon_fill(div().relative().size(px(size)), size, c(t.accent()))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .font_family(crate::text::GLYPH_FAMILY)
        .text_color(c(t.bg()))
        .child(div().relative().child(letter))
}

/// Progress 0..1 of a one-shot that started at `at` and lasts `dur`; None once
/// it is over (or never started). Sets `moving` while it runs.
fn progress(at: Option<Instant>, dur: Duration, reduce: bool, moving: &mut bool) -> Option<f32> {
    let at = at?;
    if reduce {
        return None;
    }
    // Scheduled for later (welcome wiggle): nothing yet, keep frames coming.
    if Instant::now() < at {
        *moving = true;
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
    _cx: &App,
) -> AnyElement {
    let (el, moving) = animated_icon_ex(t, id, m, size, face, crate::pill::reduce_motion());
    if moving {
        window.request_animation_frame();
    }
    el
}

/// As [`animated_icon`] without a window: returns whether a timed moment is
/// still running, so the caller can request the next frame itself.
pub fn animated_icon_ex(t: &Theme, id: impl Into<ElementId>, m: IconMotion, size: f32, face: impl IntoElement, reduce: bool) -> (AnyElement, bool) {
    animated_icon_with(t, id, m, size, face, reduce, Vec::new())
}

/// [`animated_icon_ex`] with `extras` (badges, paint probes) laid inside the
/// sticker's own box, whose top-left is the face's: saves the caller a
/// wrapper div per icon (2026-12-03, drawer frame budget).
pub fn animated_icon_with(t: &Theme, id: impl Into<ElementId>, m: IconMotion, size: f32, face: impl IntoElement, reduce: bool, extras: Vec<AnyElement>) -> (AnyElement, bool) {
    let mut moving = false;
    let id: ElementId = id.into();
    // Spring keys: the caller's name plus an index, not a Debug-formatted
    // string per spring per icon per frame (2026-12-04 keytrace profile).
    let spring_key = |n: usize, tag: &str| -> ElementId {
        match &id {
            ElementId::Name(s) => (s.clone(), n).into(),
            other => SharedString::from(format!("{tag}-{other:?}")).into(),
        }
    };
    let (press_key, lift_key) = (spring_key(1, "icon-press"), spring_key(2, "icon-lift"));
    // Launch and settle: a press that springs back (overshooting a touch).
    let mut dip = 0.0;
    for (at, depth, cfg) in [(m.launch_at, LAUNCH, LAUNCH_SPRING), (m.settle_at, PRESS, SETTLE_SPRING)] {
        let (dur, ease) = sampled_easing(spring(cfg), 0.001);
        if let Some(k) = progress(at, dur, reduce, &mut moving) {
            dip += depth * (1.0 - ease(k));
        }
    }
    // Held press as a spring on a stable id; the launch / settle dip rides
    // the same offset (its own wrapper div cost every drawer frame a layout
    // node per icon, 2026-12-03).
    let body = div()
        .relative()
        .size(px(size))
        .child(face)
        .with_spring(
            press_key,
            SpringAnimation::new(spring(HOLD_SPRING)).to(if m.pressed { 1.0f32 } else { 0.0 }),
            move |w, v: f32| {
                let d = px(PRESS * v + dip);
                w.top(d).left(d)
            },
        )
        .into_any_element();
    let body = div()
        .relative()
        .size(px(size))
        .child(body)
        .with_spring(
            lift_key,
            SpringAnimation::new(spring(LIFT_SPRING)).to(if m.lifted { 1.0f32 } else { 0.0 }),
            |w, v: f32| {
                let d = px(-LIFT * v);
                w.top(d).left(d)
            },
        );

    // Sticker: a static hard shadow in the icon's (system) shape.
    // Not under the v2 paper look: the raised paper casts the shadow there.
    let shadow = (!crate::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed)).then(|| crate::icon_fill_at(SHADOW, SHADOW, size, c(t.text())));
    // One box holds the shadow's room too (it is never clipped by the
    // cell): a separate padding wrapper cost a layout node per icon.
    let sticker = div().relative().w(px(size + SHADOW)).h(px(size + SHADOW)).flex_none().children(shadow).child(body).children(extras);

    // Drop refused: the whole sticker shakes its head (the pill's shake, at half travel).
    let shake_dur = Duration::from_millis(crate::pill::motion::SHAKE_DELAY_MS + crate::pill::motion::WIGGLE_MS);
    let shake = progress(m.reject_at, shake_dur, reduce, &mut moving).map_or(0.0, |v| head_shake(shake_progress(v)) * 0.5);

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
    let el = sticker.left(px(shake)).top(px(RISE * (1.0 - v))).opacity(v.clamp(0.0, 1.0)).into_any_element();
    (el, moving)
}

/// Per-tile override a caller layers on a tile: translate, alpha and the
/// icon face's scale (labels never scale). gpui can't scale a subtree, so
/// the face is drawn at `size · face_scale`, centred in its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileFx {
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
    pub face_scale: f32,
}

impl Default for TileFx {
    fn default() -> Self {
        TileFx { dx: 0.0, dy: 0.0, alpha: 1.0, face_scale: 1.0 }
    }
}

impl TileFx {
    pub fn is_identity(&self) -> bool {
        *self == TileFx::default()
    }
}

/// Welcome back (motion-polish item 2): rows start this far down, dp.
pub const WELCOME_DROP: f32 = 16.0;
/// ... at this alpha (never lower: the pose is set under the app).
pub const WELCOME_ALPHA: f32 = 0.85;
/// ... with icon faces at this scale.
pub const WELCOME_FACE: f32 = 0.94;

/// A welcome row started at `start`: (dy dp, alpha, face scale, moving).
/// Offset and face land on SETTLE (a ~4 dp happy overshoot), alpha on FADE.
/// `k` is the motion scale: elapsed time is divided by it; 0 = at rest.
pub fn welcome_curve(now: Instant, start: Instant, k: f32) -> (f32, f32, f32, bool) {
    let k = crate::menu::shorten(k);
    let t = now.saturating_duration_since(start).as_secs_f32() / k;
    let (sd, settle) = sampled_easing(spring(SETTLE_SPRING), 0.001);
    let (fd, fade) = sampled_easing(spring(FADE_SPRING), 0.001);
    let at = |d: Duration, e: &dyn Fn(f32) -> f32| {
        let x = t / d.as_secs_f32();
        if x >= 1.0 { 1.0 } else { e(x.max(0.0)) }
    };
    let s = at(sd, &settle);
    let f = at(fd, &fade).clamp(0.0, 1.0);
    let moving = t < sd.as_secs_f32().max(fd.as_secs_f32());
    (WELCOME_DROP * (1.0 - s), WELCOME_ALPHA + (1.0 - WELCOME_ALPHA) * f, WELCOME_FACE + (1.0 - WELCOME_FACE) * s, moving)
}

/// Staggered appear time for the `i`-th icon of a group that appeared at `start`.
pub fn stagger(start: Instant, i: usize) -> Instant {
    start + Duration::from_millis(STAGGER_MS * i as u64)
}

#[cfg(test)]
mod welcome_tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn welcome_curve_shape() {
        let s = Instant::now();
        assert_eq!(welcome_curve(s, s, 1.0), (16.0, 0.85, 0.94, true));
        let mut low: f32 = 0.0;
        let mut end = (1.0, 0.0, 0.0, true);
        for ms in 0..=1000 {
            let v = welcome_curve(s + Duration::from_millis(ms), s, 1.0);
            assert!((0.85..=1.0).contains(&v.1), "alpha {}", v.1);
            low = low.min(v.0);
            end = v;
        }
        assert!(low >= -4.5, "overshoot {low}");
        assert!(low < 0.0, "SETTLE should land with a little overshoot");
        assert_eq!(end, (0.0, 1.0, 1.0, false));
        // Reduce motion shortens (0.25x floor), never cuts.
        assert!(welcome_curve(s + Duration::from_millis(50), s, 0.0).3);
        assert_eq!(welcome_curve(s + Duration::from_secs(2), s, 0.0), (0.0, 1.0, 1.0, false));
        for ms in [30u64, 90, 200] {
            let a = welcome_curve(s + Duration::from_millis(2 * ms), s, 2.0);
            let b = welcome_curve(s + Duration::from_millis(ms), s, 1.0);
            assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-4, "{ms}: {a:?} vs {b:?}");
        }
    }

    #[test]
    fn stagger_caps() {
        let s = Instant::now();
        assert_eq!(stagger(s, 9.min(motion::STAGGER_CAP)), stagger(s, 8));
    }
}

#[cfg(test)]
mod page_motion_tests {
    use super::motion::*;

    #[test]
    fn rubber_band() {
        assert_eq!(rubber(0.0, 48.0), 0.0);
        let mut last = 0.0;
        for x in (1..=10_000).step_by(7) {
            let r = rubber(x as f32, 48.0);
            assert!(r < 48.0 && r > last, "{x}: {r}");
            last = r;
        }
        assert_eq!(rubber(-30.0, 48.0), -rubber(30.0, 48.0));
    }

    #[test]
    fn follow_through_lag() {
        let vw = 400.0;
        for j in 0..5 {
            assert!(follow_lag(9e9, vw, j, 5) <= 6.0);
        }
        assert_eq!(follow_lag(4.0 * vw, vw, 0, 5), 6.0);
        assert_eq!(follow_lag(-4.0 * vw, vw, 4, 5), 0.0);
        // Leading column flips with travel (page_dir = -1 mirrors it).
        assert_eq!(lead_index(0, 5, -1.0), 0);
        assert_eq!(lead_index(0, 5, 1.0), 4);
        assert_eq!(lead_index(4, 5, -1.0 * -1.0), 0);
    }
}
