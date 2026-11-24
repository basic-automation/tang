//! The search pill with motion: the heart of Home, so it reacts to every touch.
//!
//! The pill is a sticker: a `text`-coloured body over a hard `accent` shadow.
//! GPUI cannot scale or rotate a div, so all motion is position, colour and
//! opacity, which suits the sticker look:
//!
//! | Moment | Motion | Says |
//! |---|---|---|
//! | Focus | body lifts 4 dp up-left (shadow doubles to 8 dp); a ring wraps body + shadow and grows with the lift | ready for you |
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
//! two); one-shots run under 400 ms except the head shake (768 ms), which only moves
//! the pill sideways and never blocks typing.

use std::time::Duration;

use gpui::{
    div, px, sampled_easing, Animation, AnimationExt, AnyElement, IntoElement, ParentElement,
    SharedString, SpringAnimation, SpringConfig, Styled,
};
use launcher_theme::{Rgb, Theme};

use crate::tokens::{RADIUS_PILL, SHADOW};
use crate::{c, ca};

/// Motion constants. Distances in dp, springs as (stiffness, damping, mass).
pub mod motion {
    /// How far the body lifts off its shadow when focused: the shadow reads
    /// 8 dp instead of 4, a change of shape rather than colour.
    pub const LIFT: f32 = 4.0;
    /// How far a key press pushes the body into its shadow.
    pub const PRESS: f32 = 2.0;
    /// How far a launch pushes it: all the way onto the shadow.
    pub const LAUNCH: f32 = 4.0;
    /// No match: a head shake. Peak sideways travel, length and swings: about
    /// 1.5 swings (left, right, back), widest on the first turn, then fading.
    pub const WIGGLE: f32 = 16.0;
    pub const WIGGLE_MS: u64 = 768;
    pub const WIGGLE_SWINGS: f32 = 1.5;
    pub const MODE_MS: u64 = 160;
    /// Focus ring: 2 dp accent line. Top-left it sits a 2 dp gap outside the
    /// body; bottom-right its outer edge is flush with the shadow's, so ring
    /// and shadow read as one outline.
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

/// The pill's text: the query with a trailing caret, or the placeholder. Both
/// start at the same x. When focused and empty, the caret is a 2 dp bar drawn
/// in the left padding, so it never pushes the placeholder sideways.
pub fn pill_label(t: &Theme, query: &str, placeholder: &str, focused: bool) -> impl IntoElement {
    let text: SharedString = if query.is_empty() { placeholder.to_string().into() } else { format!("{query}▏").into() };
    div()
        .relative()
        .child(text)
        .children((focused && query.is_empty()).then(|| {
            div().absolute().left(px(-6.)).top(px(2.)).bottom(px(2.)).w(px(2.)).rounded(px(1.)).bg(c(t.bg()))
        }))
}

/// Moves only the ring's top-left edge with a press (same spring as the body),
/// so the ring keeps its gap while the body dips into the shadow. The wrapper
/// fills the sticker and is inset from the top-left by the press depth.
fn ring_follows_press(el: AnyElement, id: &'static str, seq: u32, depth: f32, cfg: (f32, f32, f32)) -> AnyElement {
    let wrap = div().absolute().top(px(0.)).left(px(0.)).right(px(0.)).bottom(px(0.)).child(el);
    if seq == 0 {
        return wrap.into_any_element();
    }
    let (dur, ease) = sampled_easing(spring(cfg), 0.001);
    wrap.with_animation((id, seq), Animation::new(dur).with_easing(ease), move |w, v| {
        let d = px(depth * (1.0 - v));
        w.top(d).left(d)
    })
    .into_any_element()
}

/// Focus ring around body + shadow. Bottom and right are flush with the
/// shadow's outer edge; top and left follow the body's lift on the same spring, and the
/// ring lives inside the sticker, so it also shakes with it. It fades with the
/// lift, so blurring never leaves a ring behind.
fn focus_ring(t: &Theme, focused: bool) -> impl IntoElement {
    let accent = t.accent();
    let out = RING + RING_GAP;
    div()
        .absolute()
        .right(px(0.))
        .bottom(px(0.))
        .border(px(RING))
        .rounded(px(RADIUS_PILL + out))
        .with_spring(
            "pill-ring",
            SpringAnimation::new(spring(FOCUS_SPRING)).to(if focused { 1.0f32 } else { 0.0 }),
            move |r, v: f32| {
                let edge = px(-(out + LIFT * v));
                r.top(edge).left(edge).border_color(ca(accent, (v.clamp(0.0, 1.0) * 255.0) as u8))
            },
        )
}

/// Sideways offset of the no-match head shake at progress `v` in 0..1.
pub fn head_shake(v: f32) -> f32 {
    let attack = (v / 0.15).min(1.0);
    let attack = attack * attack * (3.0 - 2.0 * attack); // smoothstep
    let decay = (1.0 - v).powf(1.6);
    WIGGLE * attack * decay * (v * std::f32::consts::TAU * WIGGLE_SWINGS).sin()
}

/// The animated search pill. `label` is the query or placeholder, `key` the
/// mode key on the right; `height` is the body height (the shadow adds
/// `SHADOW` below-right, the lift room `LIFT` above-left).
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
        .pl(px(8.))
        .pr_4()
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(RADIUS_PILL))
        .bg(c(t.text()))
        .text_color(if empty { ca(t.bg(), 0xb8) } else { c(t.bg()) })
        // 8 dp of the 16 dp inset lives inside the clip, so the empty-state caret
        // (drawn left of the text) is not clipped.
        .child(div().flex_1().pl(px(8.)).overflow_hidden().child(label))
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
        .child(lift)
        .child(ring_follows_press(ring_follows_press(focus_ring(t, m.focused).into_any_element(), "ring-key", m.key_seq, PRESS, PRESS_SPRING), "ring-launch", m.launch_seq, LAUNCH, LAUNCH_SPRING));

    // No match: the whole sticker shakes its head. The envelope eases in over
    // the first ~15 % (no jolt) and decays after, like a real "no".
    let sticker: AnyElement = if m.miss_seq == 0 {
        sticker.into_any_element()
    } else {
        sticker
            .with_animation(("pill-miss", m.miss_seq), Animation::new(Duration::from_millis(WIGGLE_MS)), |s, v| {
                s.left(px(head_shake(v)))
            })
            .into_any_element()
    };

    // Room for the lift and the ring is always reserved, so focusing never
    // shifts layout.
    let out = RING + RING_GAP;
    div().pt(px(LIFT + out)).pl(px(LIFT + out)).child(sticker)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_shake_starts_and_ends_at_rest_and_peaks_early() {
        assert!(head_shake(0.0).abs() < 1e-3);
        assert!(head_shake(1.0).abs() < 1e-3);
        let samples: Vec<f32> = (0..=200).map(|i| head_shake(i as f32 / 200.0)).collect();
        let (peak_i, peak) = samples.iter().enumerate().fold((0, 0f32), |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b });
        assert!(peak > WIGGLE * 0.6, "first swing should be wide: {peak}");
        assert!(peak_i < 80, "widest swing comes early: {peak_i}");
        // No jolt: the first 2 % barely moves.
        assert!(samples[..4].iter().all(|v| v.abs() < 1.0));
    }
}
