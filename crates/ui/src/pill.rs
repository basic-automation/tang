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
//! | Type | each new character pops up and fades in; the caret slides like a noodle (bottom first, top follows); solid while typing, blinks once idle | heard you |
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

use crate::motion_ext::sampled_easing;
use std::time::{Duration, Instant};

use gpui::{
    div, px, Animation, AnimationExt, AnyElement, App, IntoElement, ParentElement, Window,
    prelude::FluentBuilder as _, SharedString, SpringAnimation, SpringConfig, Styled,
};
use tang_theme::{Rgb, Theme};

use crate::tokens::{RADIUS_PILL, SHADOW};
use crate::{c, ca, TypeExt};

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
    /// Beat before the head shake starts, like a person registering the answer
    /// before shaking their head; the pill holds still meanwhile.
    pub const SHAKE_DELAY_MS: u64 = 192;
    pub const WIGGLE_SWINGS: f32 = 1.5;
    pub const MODE_MS: u64 = 160;
    /// A new character rises this far as it pops in.
    pub const CHAR_RISE: f32 = 6.0;
    /// Noodle caret: slices, and how long the top slice trails the bottom one.
    pub const CARET_SLICES: usize = 10;
    /// Where the empty-state caret sits, relative to the text start (in the padding).
    pub const EMPTY_CARET_X: f32 = -6.0;
    pub const NOODLE_LAG_MS: u64 = 64;
    /// One caret blink cycle (solid half, then off); 1024 ms ≈ the platform blink.
    pub const CARET_BLINK_MS: u64 = 1024;
    /// Focus ring: 2 dp accent line. Top-left it sits a 2 dp gap outside the
    /// body; bottom-right its outer edge is flush with the shadow's, so ring
    /// and shadow read as one outline.
    pub const RING: f32 = 2.0;
    pub const RING_GAP: f32 = 2.0;
    /// Focus lift and ring: a touch of overshoot (damping ratio 0.7).
    pub const FOCUS_SPRING: (f32, f32, f32) = tang_motion::tokens::LIFT.tuple();
    /// Key press: bouncy (damping ratio 0.45), the "happy" part.
    pub const PRESS_SPRING: (f32, f32, f32) = tang_motion::tokens::HOLD.tuple();
    /// Launch: deeper and a little slower to release.
    pub const LAUNCH_SPRING: (f32, f32, f32) = tang_motion::tokens::LAUNCH.tuple();
}
use motion::*;

/// Layout the animated pill adds above its body (lift room + ring + gap) and
/// below it (the hard shadow). Callers subtract these from their margins to
/// keep the body where a flat pill would sit.
/// Every side also keeps `text_motion::HALO` for the focus halo, which sits
/// outside the ring, so it is never clipped and never lands on a neighbour.
pub const RESERVED_ABOVE: f32 = LIFT + RING + RING_GAP + HALO;
pub const RESERVED_BELOW: f32 = SHADOW + HALO;
/// Same on the sides: the lift room is on the left, the shadow on the right.
/// A caller with a 16 dp side margin uses ml(16 - RESERVED_LEFT) and
/// mr(16 - RESERVED_RIGHT) to keep the body 16 dp from each edge.
pub const RESERVED_LEFT: f32 = LIFT + RING + RING_GAP + HALO;
pub const RESERVED_RIGHT: f32 = SHADOW + HALO;
use crate::text_motion::HALO;
/// Query, placeholder and the "T9" key: H4 size (16). Text starts 16 dp in
/// (8 body padding + 8 caret room); the caller's mode key adds its own 12 dp
/// padding, so the key ends 20 dp from the body's right edge (8 + 12).
pub const TEXT: f32 = 16.0;

fn spring((k, d, m): (f32, f32, f32)) -> SpringConfig {
    SpringConfig::new(k, d, m)
}

/// What the pill is doing besides taking input (spec 3.7 D). Empty, Focused
/// and Filled all live under `Live`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PillState {
    #[default]
    Live,
    /// The app index is still being built: a progress bar inside the body.
    Loading,
    /// The app listing failed: a ring in the danger role plus a message below.
    Error,
    /// Search is off: the whole sticker at 40 %, no input.
    Disabled,
    /// Previews and screenshots: flat surface pill, no shadow, key or caret.
    ReadOnly,
}

impl PillState {
    /// Precedence ReadOnly > Disabled > Error > Loading > Live.
    pub fn resolve(read_only: bool, disabled: bool, error: bool, loading: bool) -> Self {
        match () {
            _ if read_only => Self::ReadOnly,
            _ if disabled => Self::Disabled,
            _ if error => Self::Error,
            _ if loading => Self::Loading,
            _ => Self::Live,
        }
    }
    /// Whether the pill takes focus, opens the keyboard and accepts typing.
    /// Loading still lets you type (the query survives into Live).
    pub fn accepts_input(self) -> bool {
        matches!(self, Self::Live | Self::Loading)
    }
    /// Whether a "no match" head shake may play (never while Loading: an
    /// empty result is not a miss yet).
    pub fn may_miss(self) -> bool {
        self == Self::Live
    }
}

/// What the pill should react to. Bump a counter to play its moment once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PillMotion {
    pub focused: bool,
    /// Key wave age in ms (`TextFieldState::key_wave`), None at rest.
    pub key_wave_ms: Option<u32>,
    pub key_seq: u32,
    pub miss_seq: u32,
    pub launch_seq: u32,
    pub mode_seq: u32,
    pub state: PillState,
    /// End states only for the state animations (bar sweep, ring fade, dim).
    pub reduce_motion: bool,
}

/// Loading bar: inset from the body sides, height, radius, top below body top.
pub const BAR_INSET: f32 = 24.0;
pub const BAR_H: f32 = 4.0;
pub const BAR_TOP: f32 = 36.0;
/// Indeterminate segment length (fraction of the track) and its loop.
pub const BAR_SEGMENT: f32 = 0.4;
pub const BAR_LOOP_MS: u64 = CARET_BLINK_MS;
/// Room the Error message row adds below the pill (minimum; it grows when the
/// text wraps at a large font scale, so lay it out in flow, not by this alone).
pub const ERROR_LINE: f32 = 24.0;
/// Disabled opacity (polish.py dim()).
pub const DISABLED_OPACITY: f32 = 0.4;

/// Indeterminate sweep at loop progress `p` in 0..1: (start, width) as track
/// fractions, clipped to the track. The segment enters from the left and
/// leaves at the right.
pub fn sweep_segment(p: f32) -> (f32, f32) {
    let start = -BAR_SEGMENT + p.clamp(0.0, 1.0) * (1.0 + BAR_SEGMENT);
    let a = start.max(0.0);
    let b = (start + BAR_SEGMENT).min(1.0);
    (a, (b - a).max(0.0))
}

/// The Loading bar: a `text_dim` 50 % track with an `accent` fill, placed
/// inside the pill body (BAR_INSET from each side, BAR_TOP below its top).
/// `frac: None` is indeterminate (a sliding 40 % segment, or a static 40 %
/// under reduce motion); `Some(f)` is a fill of `f`.
pub fn pill_progress(t: &Theme, frac: Option<f32>, reduce_motion: bool) -> impl IntoElement {
    let fill = |a: f32, w: f32| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(gpui::relative(a))
            .w(gpui::relative(w))
            .rounded(px(BAR_H / 2.))
            .bg(c(t.accent()))
    };
    let track = div()
        .absolute()
        .left(px(BAR_INSET))
        .right(px(BAR_INSET))
        .top(px(BAR_TOP))
        .h(px(BAR_H))
        .rounded(px(BAR_H / 2.))
        .overflow_hidden()
        .bg(ca(t.text_dim(), 0x80));
    let bar: AnyElement = match frac {
        Some(f) => fill(0.0, f.clamp(0.0, 1.0)).into_any_element(),
        None if reduce_motion => fill(0.0, BAR_SEGMENT).into_any_element(),
        None => fill(0.0, BAR_SEGMENT)
            .with_animation("pill-sweep", Animation::new(Duration::from_millis(BAR_LOOP_MS)).repeat(), |d, p| {
                let (a, w) = sweep_segment(p);
                d.left(gpui::relative(a)).w(gpui::relative(w))
            })
            .into_any_element(),
    };
    track.child(bar)
}

/// The Error message row, laid out in flow under the pill: a 12 dp
/// danger-role dot with a vector '!' (8 dp tall, 2 dp stroke) centred at x 24
/// of the body, then the text from x 36 in DM Mono rem(12), wrapping at a
/// large font scale. Callers place it so its top is 8 dp below the Error
/// ring (body top + 64) and attach the retry tap.
pub fn pill_error_message(t: &Theme, text: impl Into<SharedString>) -> impl IntoElement {
    let ink = t.on_danger();
    let bang = div()
        .flex()
        .flex_col()
        .items_center()
        .child(div().w(px(2.)).h(px(4.)).rounded(px(1.)).bg(c(ink)))
        .child(div().mt(px(2.)).size(px(2.)).rounded(px(1.)).bg(c(ink)));
    let dot = div()
        .flex_none()
        .size(px(12.))
        .rounded(px(6.))
        .bg(c(t.danger()))
        .flex()
        .items_center()
        .justify_center()
        .child(bang);
    div()
        .min_h(px(ERROR_LINE))
        .pl(px(18.))
        .flex()
        .items_start()
        .gap(px(6.))
        .child(div().flex_none().h(crate::rem(1.0)).flex().items_center().child(dot))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .ty(crate::Type::P)
                .line_height(crate::rem(1.0))
                .text_color(c(t.text()))
                .child(text.into()),
        )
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
///
/// Typing is animated per character: each new character pops up 6 dp and fades
/// in on the key-press spring, so every key visibly lands. The caret stays
/// solid while you type and starts a soft blink ~0.5 s after the last key
/// (`key_seq` restarts it). Under reduce motion characters appear at once and
/// the caret stays solid.
///
/// Character timing comes from `typed_at` (when each character of `query` was
/// typed, kept by the caller) rather than GPUI animation state: the pill's
/// press wrapper takes a new element id on every key, which would reset any
/// per-character state below it and replay every character.
pub fn pill_label(
    t: &Theme,
    query: &str,
    typed_at: &[Instant],
    placeholder: &str,
    focused: bool,
    key_seq: u32,
    last_edit: Option<(Instant, &str)>,
    window: &mut Window,
    _cx: &App,
) -> impl IntoElement {
    let ink = t.bg();
    let (dur, ease) = sampled_easing(spring(PRESS_SPRING), 0.001);
    let now = Instant::now();
    let reduced = reduce_motion();
    let mut moving = false;

    // Noodle caret: CARET_SLICES stacked 2 dp slices. After an edit each slice
    // starts at the old caret x and springs to the new one; the bottom slice
    // goes first and each slice above starts a little later, so the caret bends
    // like a noodle and straightens.
    // Caret x relative to the text start: the empty-state caret sits in the
    // padding at EMPTY_CARET_X; otherwise just after the text (1 dp gap).
    let mut caret_x = |q: &str| if q.is_empty() { EMPTY_CARET_X } else { text_width(q, window) + 1.0 };
    let dx = match last_edit {
        Some((_, before)) if !reduced && before != query => caret_x(before) - caret_x(query),
        _ => 0.0,
    };
    let age = last_edit.map(|(at, _)| now.saturating_duration_since(at).as_secs_f32()).unwrap_or(f32::MAX);
    let lag = Duration::from_millis(NOODLE_LAG_MS).as_secs_f32();
    let slices: Vec<f32> = (0..CARET_SLICES)
        .map(|b| {
            let delay = lag * b as f32 / (CARET_SLICES - 1) as f32; // b = 0 is the bottom slice
            let off = caret_slice_offset(dx, age - delay, dur.as_secs_f32(), &ease, reduced);
            if off != 0.0 { moving = true; }
            off
        })
        .collect();
    // At rest the caret is one solid bar: 2 dp slices land on fractional
    // physical pixels at most densities (2.625 px/dp on the 10a) and the
    // rounding leaves hairline gaps between them. Slices only while it moves,
    // and each overlaps the next by 1 dp so no seam can open.
    let still = slices.iter().all(|o| *o == 0.0);
    let caret = move || {
        let n = slices.len();
        let h = 2. * n as f32;
        let bar = div().relative().w(px(2.)).h(px(h)).flex_none();
        let bar = if still {
            bar.child(div().absolute().top_0().left_0().w(px(2.)).h(px(h)).rounded(px(1.)).bg(c(ink)))
        } else {
            bar.children((0..n).map(|b| {
                // Bridge to the slice above, so a long, fast move stays one
                // unbroken noodle instead of a dotted diagonal.
                let off = slices[b];
                let up = if b + 1 < n { slices[b + 1] } else { off };
                let top = 2. * (n - 1 - b) as f32;
                // 1 dp overlap with the slice above (none for the top slice).
                let (top, hh) = if b + 1 < n { (top - 1., 3.) } else { (top, 2.) };
                div()
                    .absolute()
                    .top(px(top))
                    .left(px(off.min(up)))
                    .w(px((off - up).abs() + 2.))
                    .h(px(hh))
                    .when(b == 0, |d| d.rounded_b(px(1.)))
                    .when(b == n - 1, |d| d.rounded_t(px(1.)))
                    .bg(c(ink))
            }))
        };
        // Under reduce motion the caret is a solid, static bar in every state
        // (empty placeholder included), whatever gpui's own flag says.
        if !caret_blinks(reduced) {
            return bar.into_any_element();
        }
        bar.with_animation(
            ("pill-caret", key_seq),
            Animation::new(Duration::from_millis(CARET_BLINK_MS)).repeat(),
            |d, p| d.opacity(caret_blink(p)),
        )
        .into_any_element()
    };
    if query.is_empty() {
        return div()
            .relative()
            .child(SharedString::from(placeholder.to_string()))
            .children(focused.then(|| div().absolute().left(px(EMPTY_CARET_X)).top(px(0.)).bottom(px(0.)).flex().items_center().child(caret())))
            .into_any_element();
    }
    let chars: Vec<_> = query
        .chars()
        .enumerate()
        .map(|(i, ch)| {
            let v = match typed_at.get(i) {
                Some(at) if !reduced => {
                    let k = now.saturating_duration_since(*at).as_secs_f32() / dur.as_secs_f32();
                    if k < 1.0 { moving = true; ease(k) } else { 1.0 }
                }
                _ => 1.0,
            };
            // A plain space collapses in a div; a no-break space keeps its width.
            let s: SharedString = if ch == ' ' { "\u{a0}".into() } else { ch.to_string().into() };
            div().relative().top(px(CHAR_RISE * (1.0 - v))).opacity(v.clamp(0.0, 1.0)).child(s)
        })
        .collect();
    if moving {
        window.request_animation_frame();
    }
    div().flex().items_center().children(chars).child(div().ml(px(1.)).child(caret())).into_any_element()
}

/// Width of `text` as the pill draws it (H4).
fn text_width(text: &str, window: &mut Window) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    crate::measure(window, text, crate::Type::H4)
}

static REDUCE_MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Process-wide reduce motion (animator scale 0), set by the host alongside
/// `cx.set_reduce_motion`; the pill honours either, so the caret never noodles
/// when animations are off even if the GPUI flag is not seen by this render.
pub fn set_reduce_motion(on: bool) {
    REDUCE_MOTION.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Horizontal offset of one noodle slice `t` seconds into its move: springs
/// from `dx` to 0; always 0 (the end state, a straight bar) when motion is reduced.
fn caret_slice_offset(dx: f32, t: f32, dur: f32, ease: &dyn Fn(f32) -> f32, reduced: bool) -> f32 {
    let k = (t / dur).max(0.0);
    if reduced || dx == 0.0 || k >= 1.0 { 0.0 } else { dx * (1.0 - ease(k)) }
}

/// Whether motion is reduced for an animator duration scale: 0 (or less,
/// or not a number) turns every animation into its end state.
pub fn reduce_motion_for(anim_scale: f32) -> bool {
    !(anim_scale > 0.0)
}

/// Whether the caret blinks: never under reduce motion (pill's own flag or gpui's).
pub fn caret_blinks(reduced: bool) -> bool {
    !reduced
}

/// Caret opacity at blink phase `p`: solid at all times under reduce motion.
pub fn caret_opacity(p: f32, reduced: bool) -> f32 {
    if caret_blinks(reduced) { caret_blink(p) } else { 1.0 }
}

/// Caret opacity over one blink cycle: solid for the first half (so it is
/// steady while typing), a short fade out, off, a short fade in.
pub fn caret_blink(p: f32) -> f32 {
    match p {
        p if p < 0.5 => 1.0,
        p if p < 0.6 => 1.0 - (p - 0.5) / 0.1,
        p if p < 0.9 => 0.0,
        p => (p - 0.9) / 0.1,
    }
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
/// ring lives inside the sticker, so it also shakes with it. The 2 dp accent
/// border and the 4 dp 18 % halo outside it fade with one persistent focus
/// level (critically damped, settles in ~FOCUS_MS): it starts at the current
/// state on first paint (an unfocused pill never flashes the ring) and a blur
/// mid-fade reverses from where it is.
fn focus_ring(t: &Theme, focused: bool, wave: Option<f32>) -> impl IntoElement {
    let accent = t.accent();
    let out = RING + RING_GAP;
    let clear = gpui::Rgba { r: 0., g: 0., b: 0., a: 0. };
    let ring = div()
        .absolute()
        .right(px(0.))
        .bottom(px(0.))
        .rounded(px(RADIUS_PILL + out))
        .map(|r| match wave {
            Some(tw) => r.child(crate::text_motion::key_wave(clear, Some((c(accent).into(), RING)), RADIUS_PILL + out, tw).absolute().inset_0()),
            None => r.border(px(RING)).border_color(c(accent)),
        })
        // No halo: the ring alone is the focus mark (user, 2026-12-04).
        .with_spring(
            "pill-ring",
            SpringAnimation::new(spring(FOCUS_SPRING)).to(if focused { 1.0f32 } else { 0.0 }),
            move |r, v: f32| {
                let edge = px(-(out + LIFT * v));
                r.top(edge).left(edge)
            },
        );
    div().absolute().top_0().left_0().size_full().child(ring).with_spring(
        "pill-focus",
        SpringAnimation::new(spring(crate::text_motion::FOCUS_LEVEL)).to(if focused { 1.0f32 } else { 0.0 }),
        |w, v: f32| w.opacity(v.clamp(0.0, 1.0)),
    )
}

/// Error ring: the focus ring's box with the body unlifted, in the danger
/// role. Fades in over MODE_MS (ease_out_quint); 120 ms under reduce motion.
fn error_ring(t: &Theme, reduce_motion: bool) -> AnyElement {
    let out = RING + RING_GAP;
    let ring = div()
        .absolute()
        .top(px(-out))
        .left(px(-out))
        .right(px(0.))
        .bottom(px(0.))
        .border(px(RING))
        .rounded(px(RADIUS_PILL + out))
        .border_color(c(t.danger()));
    // The shared Text field error fade (120 ms), kept under reduce motion.
    let _ = reduce_motion;
    let ms = crate::text_motion::ERROR_MS;
    ring.with_animation(
        "pill-error-ring",
        Animation::new(Duration::from_millis(ms)).with_easing(gpui::ease_out_quint()),
        |r, v| r.opacity(v),
    )
    .into_any_element()
}

/// Read-only pill: `surface` body with a 1 dp `text` outline, no shadow, key,
/// caret or ring; RESERVED_* space kept so layout does not shift.
fn read_only_pill(t: &Theme, height: f32, label: impl IntoElement) -> AnyElement {
    div()
        .pt(px(RESERVED_ABOVE)).pr(px(HALO)).pb(px(HALO))
        .pl(px(RESERVED_LEFT))
        .child(
            div().pr(px(SHADOW)).pb(px(SHADOW)).child(
                div()
                    .h(px(height))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .rounded(px(RADIUS_PILL))
                    .bg(c(t.surface()))
                    .border(px(1.))
                    .border_color(c(t.text()))
                    .ty(crate::Type::H4)
                    .text_color(c(t.text()))
                    .child(label),
            ),
        )
        .into_any_element()
}

/// Maps progress over delay + shake to progress over the shake alone: 0 while
/// the pill holds still for `SHAKE_DELAY_MS`, then 0..1.
pub fn shake_progress(v: f32) -> f32 {
    let total = (SHAKE_DELAY_MS + WIGGLE_MS) as f32;
    ((v * total - SHAKE_DELAY_MS as f32) / WIGGLE_MS as f32).clamp(0.0, 1.0)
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
    let state = m.state;
    if state == PillState::ReadOnly {
        return read_only_pill(t, height, label);
    }
    // Out of Live (and Loading) the pill never shows focus.
    let m = PillMotion { focused: m.focused && state.accepts_input(), ..m };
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

    let paper = crate::PAPER_LOOK.load(std::sync::atomic::Ordering::Relaxed);
    let body = div()
        .relative()
        .size_full()
        .pl(px(8.))
        .pr(px(8.))
        .ty(crate::Type::H4)
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(RADIUS_PILL))
        .map(|b| match (paper, m.key_wave_ms) {
            // v2 paper look: the bar is pressed into the paper (the shader draws it).
            (true, _) => b,
            (false, Some(ms)) => b.child(crate::text_motion::key_wave(c(t.text()), None, RADIUS_PILL, ms as f32 / 1000.0).absolute().inset_0()),
            (false, None) => b.bg(c(t.text())),
        })
        .text_color(match (paper, empty) { (true, true) => ca(crate::wall_text_pair(t.text(), t.bg()).0, 0x99), (true, false) => c(crate::wall_text_pair(t.text(), t.bg()).0), (false, true) => ca(t.bg(), 0xb8), (false, false) => c(t.bg()) })
        // 8 dp of the 16 dp inset lives inside the clip, so the empty-state caret
        // (drawn left of the text) is not clipped.
        // The label (the shared text field) gets the whole row: it keeps the
        // caret in view by scrolling itself, so it must not be content-sized
        // (a content-sized field clipped its first glyph and had no room for
        // the placeholder).
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(8.))
                .overflow_hidden()
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().child(label)),
        )
        .child(key)
        .when(state == PillState::Loading, |b| b.child(pill_progress(t, None, m.reduce_motion)))
        .into_any_element();

    // Key press, then launch, nested so both can play at once.
    // No press bounce on keys (user, 2026-12-04): a keystroke waves the shape instead.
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
        .child({
            let sh = div().absolute().top(px(SHADOW)).left(px(SHADOW)).right(px(0.)).bottom(px(0.));
            // A keystroke waves the shadow with the body and ring (text_motion::key_wave).
            match (paper, m.key_wave_ms) {
                (true, _) => sh,
                (false, Some(ms)) => sh.child(crate::text_motion::key_wave(c(t.accent()).into(), None, RADIUS_PILL, ms as f32 / 1000.0).absolute().inset_0()),
                (false, None) => sh.rounded(px(RADIUS_PILL)).bg(c(t.accent())),
            }
        })
        .child(lift)
        .child(ring_follows_press(focus_ring(t, m.focused, m.key_wave_ms.map(|ms| ms as f32 / 1000.0)).into_any_element(), "ring-launch", m.launch_seq, LAUNCH, LAUNCH_SPRING))
        .when(state == PillState::Error, |s| s.child(error_ring(t, m.reduce_motion)));

    // No match: the whole sticker shakes its head. The envelope eases in over
    // the first ~15 % (no jolt) and decays after, like a real "no".
    let sticker: AnyElement = if m.miss_seq == 0 {
        sticker.into_any_element()
    } else {
        sticker
            .with_animation(
                ("pill-miss", m.miss_seq),
                Animation::new(Duration::from_millis(SHAKE_DELAY_MS + WIGGLE_MS)),
                |s, v| s.left(px(head_shake(shake_progress(v)))),
            )
            .into_any_element()
    };
    // Error: one head shake at half travel as the danger ring fades in (no
    // shake under reduce motion: the crossfade alone).
    let sticker: AnyElement = if state == PillState::Error && !m.reduce_motion {
        div()
            .relative()
            .child(sticker)
            .with_animation(
                "pill-error-shake",
                Animation::new(Duration::from_millis(WIGGLE_MS)),
                |s, v| s.left(px(crate::text_motion::error_shake(v))),
            )
            .into_any_element()
    } else {
        sticker
    };

    // Room for the lift and the ring is always reserved, so focusing never
    // shifts layout.
    let pill = div().pt(px(RESERVED_ABOVE)).pl(px(RESERVED_LEFT)).pr(px(HALO)).pb(px(HALO)).child(sticker);
    if state != PillState::Disabled {
        return pill.into_any_element();
    }
    // Disabled: the whole sticker dims to 40 % over MODE_MS (120 ms under
    // reduce motion).
    let ms = if m.reduce_motion { tang_motion::tokens::RM_IN_MS as u64 } else { MODE_MS };
    pill.with_animation(
        "pill-disabled",
        Animation::new(Duration::from_millis(ms)).with_easing(gpui::ease_out_quint()),
        |p, v| p.opacity(1.0 - (1.0 - DISABLED_OPACITY) * v),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_static_when_motion_reduced() {
        assert!(!caret_blinks(true));
        assert!(caret_blinks(false));
        for p in [0.0, 0.5, 0.75, 0.99] {
            assert_eq!(caret_opacity(p, true), 1.0, "p={p}");
        }
        assert!(caret_opacity(0.75, false) < 0.01);
    }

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

    #[test]
    fn head_shake_waits_a_beat_first() {
        let beat = SHAKE_DELAY_MS as f32 / (SHAKE_DELAY_MS + WIGGLE_MS) as f32;
        assert_eq!(shake_progress(0.0), 0.0);
        assert_eq!(shake_progress(beat * 0.99), 0.0);
        assert!(head_shake(shake_progress(beat * 0.99)).abs() < 1e-3);
        assert!(shake_progress(beat + 0.1) > 0.0);
        assert_eq!(shake_progress(1.0), 1.0);
    }

    #[test]
    fn state_precedence() {
        assert_eq!(PillState::resolve(false, false, false, false), PillState::Live);
        assert_eq!(PillState::resolve(false, false, false, true), PillState::Loading);
        assert_eq!(PillState::resolve(false, false, true, true), PillState::Error);
        assert_eq!(PillState::resolve(false, true, true, true), PillState::Disabled);
        assert_eq!(PillState::resolve(true, true, true, true), PillState::ReadOnly);
        assert!(PillState::Loading.accepts_input() && !PillState::Loading.may_miss());
        assert!(!PillState::Error.accepts_input() && !PillState::Disabled.accepts_input());
        assert_eq!(PillMotion::default().state, PillState::Live);
    }

    #[test]
    fn sweep_enters_left_and_leaves_right() {
        assert_eq!(sweep_segment(0.0), (0.0, 0.0));
        let (a, w) = sweep_segment(0.5);
        assert!(a > 0.0 && (w - BAR_SEGMENT).abs() < 1e-4);
        let (a, w) = sweep_segment(1.0);
        assert!((a - 1.0).abs() < 1e-4 && w.abs() < 1e-4);
        for i in 0..=100 {
            let (a, w) = sweep_segment(i as f32 / 100.0);
            assert!(a >= 0.0 && a + w <= 1.0 + 1e-5 && w <= BAR_SEGMENT + 1e-5);
        }
    }

    #[test]
    fn animator_scale_zero_reduces_motion() {
        assert!(reduce_motion_for(0.0));
        assert!(reduce_motion_for(f32::NAN));
        assert!(!reduce_motion_for(0.5));
        assert!(!reduce_motion_for(1.0));
    }

    #[test]
    fn caret_is_straight_bar_when_motion_reduced() {
        let ease = |k: f32| k;
        assert!(caret_slice_offset(-20.0, 0.0, 0.3, &ease, false) != 0.0);
        for t in [0.0, 0.05, 0.1, 0.29] {
            assert_eq!(caret_slice_offset(-20.0, t, 0.3, &ease, true), 0.0);
        }
        set_reduce_motion(true);
        assert!(reduce_motion());
        set_reduce_motion(false);
    }

    #[test]
    fn caret_is_solid_while_typing_then_blinks() {
        assert_eq!(caret_blink(0.0), 1.0);
        assert_eq!(caret_blink(0.49), 1.0);
        assert!(caret_blink(0.75) < 0.01);
        assert!((caret_blink(0.999) - 1.0).abs() < 0.02);
    }
}
