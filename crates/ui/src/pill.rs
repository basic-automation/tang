//! The search pill with motion: the heart of Home, so it reacts to every touch.
//!
//! The pill is a sticker: a `text`-coloured body over a hard `accent` shadow.
//! GPUI cannot scale or rotate a div, so all motion is position, colour and
//! opacity, which suits the sticker look:
//!
//! | Moment | Motion | Says |
//! |---|---|---|
//! | Focus | body lifts up-left off its shadow, accent ring fades in | ready for you |
//! | Key | body presses into its shadow and springs back | heard you |
//! | Mode key | key label slides up and fades in | input changed |
//! | No match | whole sticker wiggles side to side | nothing found (not an error) |
//! | Launch | deep press, slower release | done |
//!
//! Each moment is driven by a counter the caller bumps (`key_seq`, …): a new
//! value gives the animation a new element id, which replays it once. A zero
//! counter renders static, so nothing plays when Home first appears.
//!
//! Every animation goes through [`AnimationExt`], so it respects
//! [`gpui::App::reduce_motion`]: one-shots render their end state and springs
//! jump to their target. Sizes follow the token rule (powers of two or sums of
//! two); every one-shot is under 400 ms so it never slows typing.

use std::time::Duration;

use gpui::{
    div, px, sampled_easing, Animation, AnimationExt, AnyElement, IntoElement, ParentElement,
    SpringAnimation, SpringConfig, Styled,
};
use launcher_theme::{Rgb, Theme};

use crate::tokens::{RADIUS_PILL, SHADOW};
use crate::{c, ca};

/// Motion constants. Distances in dp, springs as (stiffness, damping, mass).
pub mod motion {
    /// How far the body lifts off its shadow when focused.
    pub const LIFT: f32 = 2.0;
    /// How far a key press pushes the body into its shadow.
    pub const PRESS: f32 = 2.0;
    /// How far a launch pushes it: all the way onto the shadow.
    pub const LAUNCH: f32 = 4.0;
    /// Peak sideways travel of the no-match wiggle.
    pub const WIGGLE: f32 = 6.0;
    pub const WIGGLE_MS: u64 = 360;
    pub const MODE_MS: u64 = 160;
    /// Focus ring: 2 dp accent line with a 2 dp gap (meets 3:1 non-text contrast).
    pub const RING: f32 = 2.0;
    pub const RING_GAP: f32 = 2.0;
    /// Focus lift and ring: a touch of overshoot (damping ratio 0.7).
    pub const FOCUS_SPRING: (f32, f32, f32) = (400.0, 28.0, 1.0);
    /// Key press: bouncy (damping ratio 0.45), the "happy" part.
    pub const PRESS_SPRING: (f32, f32, f32) = (600.0, 22.0, 1.0);
    /// Launch: deeper and a little slower to release.
    pub const LAUNCH_SPRING: (f32, f32, f32) = (300.0, 16.0, 1.0);
}
use motion::*;

fn spring((k, d, m): (f32, f32, f32)) -> SpringConfig {
    SpringConfig::new(k, d, m)
}

/// What the pill should react to. Bump a counter to play its moment once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PillMotion {
    pub focused: bool,
    pub key_seq: u32,
    pub miss_seq: u32,
    pub launch_seq: u32,
    pub mode_seq: u32,
}

/// A spring-back press: offset starts at `depth` and settles at 0, overshooting
/// a little past rest (a brief lift) on the way.
fn press(el: AnyElement, id: &'static str, seq: u32, depth: f32, cfg: (f32, f32, f32)) -> AnyElement {
    if seq == 0 {
        return el;
    }
    let (dur, ease) = sampled_easing(spring(cfg), 0.001);
    div()
        .relative()
        .size_full()
        .child(el)
        .with_animation((id, seq), Animation::new(dur).with_easing(ease), move |w, v| {
            let d = px(depth * (1.0 - v));
            w.top(d).left(d)
        })
        .into_any_element()
}

/// Keyboard icon for the mode key (offers letters when typing in T9):
/// a 24×16 outlined key cap with two rows of keys and a space bar.
pub fn keyboard_glyph(color: Rgb) -> impl IntoElement {
    let key = || div().size(px(2.)).bg(c(color));
    let row = || div().flex().gap(px(2.)).children((0..4).map(|_| key()));
    div()
        .w(px(24.))
        .h(px(16.))
        .flex_none()
        .rounded(px(3.))
        .border(px(1.5))
        .border_color(c(color))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.))
        .child(row())
        .child(row())
        .child(div().w(px(10.)).h(px(1.5)).bg(c(color)))
}

/// The animated search pill. `label` is the query or placeholder, `key` the
/// mode key on the right; `height` is the body height (the shadow and focus
/// ring add `SHADOW` and `RING + RING_GAP` around it).
pub fn animated_search_pill(
    t: &Theme,
    m: PillMotion,
    empty: bool,
    height: f32,
    label: impl IntoElement,
    key: impl IntoElement,
) -> impl IntoElement {
    // Mode key: slides up 4 dp and fades in when the mode changes.
    let key = div().relative().child(key);
    let key: AnyElement = if m.mode_seq == 0 {
        key.into_any_element()
    } else {
        key.with_animation(
            ("pill-mode", m.mode_seq),
            Animation::new(Duration::from_millis(MODE_MS)).with_easing(gpui::ease_out_quint()),
            |k, v| k.opacity(v).top(px(4.0 * (1.0 - v))),
        )
        .into_any_element()
    };

    let body = div()
        .size_full()
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(RADIUS_PILL))
        .bg(c(t.text()))
        .text_color(if empty { ca(t.bg(), 0xb8) } else { c(t.bg()) })
        .child(div().flex_1().overflow_hidden().child(label))
        .child(key)
        .into_any_element();

    // Key press, then launch, nested so both can play at once.
    let body = press(body, "pill-key", m.key_seq, PRESS, PRESS_SPRING);
    let body = press(body, "pill-launch", m.launch_seq, LAUNCH, LAUNCH_SPRING);

    // Focus lift: the body rises up-left, so more shadow shows.
    let lift = div().relative().size_full().child(body).with_spring(
        "pill-lift",
        SpringAnimation::new(spring(FOCUS_SPRING)).to(if m.focused { 1.0f32 } else { 0.0 }),
        |w, v: f32| {
            let d = px(-LIFT * v);
            w.top(d).left(d)
        },
    );

    // Sticker: static hard shadow behind the moving body.
    let sticker = div()
        .relative()
        .h(px(height + SHADOW))
        .pr(px(SHADOW))
        .pb(px(SHADOW))
        .child(
            div()
                .absolute()
                .top(px(SHADOW))
                .left(px(SHADOW))
                .right(px(0.))
                .bottom(px(0.))
                .rounded(px(RADIUS_PILL))
                .bg(c(t.accent())),
        )
        .child(lift);

    // No match: the whole sticker wiggles (damped sine, 1.5 cycles).
    let sticker: AnyElement = if m.miss_seq == 0 {
        sticker.into_any_element()
    } else {
        sticker
            .with_animation(("pill-miss", m.miss_seq), Animation::new(Duration::from_millis(WIGGLE_MS)), |s, v| {
                s.left(px(WIGGLE * (v * std::f32::consts::TAU * 1.5).sin() * (1.0 - v)))
            })
            .into_any_element()
    };

    // Focus ring: space is always reserved so focusing never shifts layout.
    let accent = t.accent();
    div()
        .p(px(RING_GAP))
        .border(px(RING))
        .rounded(px(RADIUS_PILL + RING + RING_GAP))
        .child(sticker)
        .with_spring(
            "pill-ring",
            SpringAnimation::new(spring(FOCUS_SPRING)).to(if m.focused { 1.0f32 } else { 0.0 }),
            move |r, v: f32| r.border_color(ca(accent, (v.clamp(0.0, 1.0) * 255.0) as u8)),
        )
}
