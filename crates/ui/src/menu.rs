//! The context menu (long-press popup) as a component (Phase 3.7 A–C):
//! card, notch, header caps, state switch, round sticker buttons, the scrolling list's cue (bottom fade + thumb), the scrim, and
//! the pure layout and motion maths behind them. The app keeps only the
//! wiring (which rows, what a tap does).
//!
//! Sizes are dp and follow the size rule (powers of two or sums of two;
//! 1 dp lines exempt). Every colour is a theme role.

use crate::motion_ext::sampled_easing;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, px, AnyElement, Div, ElementId, Hsla,
    InteractiveElement, IntoElement, ParentElement, PathBuilder, Rgba,
    SharedString, SpringConfig, Stateful, StatefulInteractiveElement, Styled,
};
use tang_theme::{Rgb, Theme};

pub use crate::glyph::{glyph, glyph_at, glyph_moment, Glyph, GLYPH};
use crate::icon::motion::LIFT_SPRING;
use crate::{c, ca, hard_shadow, Type, TypeExt};

/// Close: emphasized accelerate from wherever the open had got to.
pub const CLOSE: Duration = Duration::from_millis(100);
/// Close after tapping a row or button (spec Q): 120 ms accelerate, then the action.
pub const CLOSE_TAP: Duration = Duration::from_millis(120);
pub const RADIUS: f32 = 20.0;
pub const BORDER: f32 = 2.0;
pub const SHADOW: f32 = 4.0;
pub const HEADER_H: f32 = 24.0;
/// List row: 48 dp visual and hit (no slop; raised from 40 dp, user decision 2026-11-30).
pub const ROW_H: f32 = 48.0;
pub const ROW_HIT: f32 = 48.0;
pub const SHORTCUT_ICON: f32 = 24.0;
/// Round system-action button: 36 dp sticker in a 48 dp target.
pub const BUTTON: f32 = 36.0;
pub const BUTTON_HIT: f32 = 48.0;
/// The button's hard shadow offset (and its press travel).
pub const BUTTON_SHADOW: f32 = 2.0;
pub const PAD: f32 = 8.0;
/// Gap between the anchor and the card.
pub const GAP: f32 = 10.0;
pub const NOTCH: f32 = 8.0;
/// The notch tip keeps at least this far from either card edge.
pub const NOTCH_CLEAR: f32 = 24.0;
/// Tab band (design TABS 34): a 24 dp `muted` track with a 20 dp selected
/// segment (2 dp inset), then a 10 dp gap to the list. Hits are 48 dp.
pub const TABS: f32 = 34.0;
pub const TABS_H: f32 = 24.0;
pub const TAB_INSET: f32 = 2.0;
pub const TABS_GAP: f32 = TABS - TABS_H;
pub const TAB_GLYPH: f32 = 18.0;
/// Card-edge inset of the header, tab bar and footer text.
pub const INSET: f32 = 16.0;
pub const PERM_GLYPH: f32 = 20.0;
/// Actions footer: one 48 dp button row, the 1 dp divider on its top edge.
pub const ACT_FOOTER: f32 = 48.0;
/// Permissions footer: the hint line.
pub const PERM_FOOTER: f32 = 24.0;
/// Short enough for one line at font scale 1 on a [`MAX_W`] card; larger
/// scales wrap it at word breaks and the footer reserves every line
/// ([`perm_footer_lines`]), so it never ellipsizes.
pub const FOOTER_TEXT: &str = "Tap a switch, go there. Bang!";
/// DM Mono advance per em (~0.60), padded ~10% so subpixel snapping, letter
/// spacing or a fallback glyph cannot push a line past the estimate.
pub const MONO_ADVANCE: f32 = 0.66;
/// State switch: 36×20 track, 16 dp knob (2 dp inset).
pub const SWITCH_W: f32 = 36.0;
pub const SWITCH_H: f32 = 20.0;
pub const KNOB: f32 = 16.0;
pub const MAX_W: f32 = 256.0;
/// Scrim: the theme `bg` at this alpha when fully open.
pub const SCRIM: f32 = 0.55;
/// Bottom fade of an overflowing list.
pub const FADE: f32 = 20.0;
pub const FADE_MAX: f32 = 0.95;
/// Scroll thumb: 3 dp wide, ≥ 18 long, 2 dp from the right, 3 dp from the top.
pub const THUMB_W: f32 = 3.0;
pub const THUMB_MIN: f32 = 18.0;
pub const THUMB_RIGHT: f32 = 2.0;
pub const THUMB_TOP: f32 = 3.0;
/// Focus ring radius (2 dp accent stroke).
pub const FOCUS_R: f32 = 20.0;

fn spring((k, d, m): (f32, f32, f32)) -> SpringConfig {
    SpringConfig::new(k, d, m)
}

// ---------------------------------------------------------------- layout

/// Details (rem 10) header line size at font scale 1.
pub const HEADER_TEXT: f32 = 10.0;

/// Header band height at font scale `scale`: [`HEADER_H`], growing with its
/// Details line (plus [`ROW_PAD`] each side) so large text keeps a gap above
/// the tab pill.
pub fn header_height(scale: f32) -> f32 {
    HEADER_H.max(HEADER_TEXT * scale * LINE + 2.0 * ROW_PAD)
}

fn chrome(tabs: bool, scale: f32) -> f32 {
    2.0 * PAD + header_height(scale) + if tabs { TABS } else { 0.0 } + 2.0 * BORDER
}

/// Line height of popup text, relative to its font size (rows set it
/// explicitly so [`text_row_height`] matches what is drawn).
pub const LINE: f32 = 1.25;
/// Vertical padding inside a row that has grown past [`ROW_H`].
pub const ROW_PAD: f32 = 4.0;
/// The Actions footer's 1 dp top divider sits outside its 48 dp targets.
pub const DIVIDER: f32 = 1.0;
/// Design sizes (dp at font scale 1) of a permission row's lines.
pub const PERM_LABEL: f32 = 12.0;
pub const PERM_SUB: f32 = 10.0;

/// Height of a row of text lines (design sizes at font scale 1) at font
/// scale `scale`: `max(ROW_H, content)`, so rows grow with the text and a
/// line never draws over the next row.
pub fn text_row_height(scale: f32, lines: &[f32]) -> f32 {
    let content: f32 = lines.iter().map(|s| s * scale * LINE).sum::<f32>() + 2.0 * ROW_PAD;
    ROW_H.max(content)
}

/// A Permissions-tab row: the label, plus the sub-line when there is one.
pub fn perm_row_height(scale: f32, sub: bool) -> f32 {
    if sub { text_row_height(scale, &[PERM_LABEL, PERM_SUB]) } else { text_row_height(scale, &[PERM_LABEL]) }
}

/// Actions-tab row (one P line).
pub fn action_row_height(scale: f32) -> f32 {
    text_row_height(scale, &[PERM_LABEL])
}

/// Slop each side of an Actions row inside its [`ROW_HIT`] target. The list
/// pads top and bottom by this much so the first and last rows keep their
/// whole 48 dp hit (and a11y node) inside the scroll clip.
pub fn action_slop(scale: f32) -> f32 {
    ((ROW_HIT - action_row_height(scale)) / 2.0).max(0.0)
}

/// The Permissions hint footer: [`PERM_FOOTER`], growing with its Details
/// line, and room for two lines once the hint wraps (large font scales).
pub fn perm_footer_height(scale: f32, card_w: f32) -> f32 {
    PERM_FOOTER.max(perm_footer_lines(scale, card_w) as f32 * PERM_SUB * scale * LINE + ROW_PAD)
}

/// Lines the Permissions hint may use: the footer reserves exactly this many,
/// so the hint never wraps into room the footer did not reserve. `card_w` is
/// the card's real width (narrow screens and side insets shrink it below
/// [`MAX_W`]).
pub fn perm_footer_lines(scale: f32, card_w: f32) -> usize {
    mono_wrap_lines(FOOTER_TEXT, card_w.min(MAX_W) - 2.0 * INSET, PERM_SUB * scale)
}

/// Greedy word-wrap line count of `text` in DM Mono at `size` dp across
/// `width` dp (fixed advance, so the estimate matches the renderer).
pub fn mono_wrap_lines(text: &str, width: f32, size: f32) -> usize {
    let per_line = ((width / (size * MONO_ADVANCE)).floor() as usize).max(1);
    let mut lines = 1;
    let mut used = 0usize;
    for word in text.split_whitespace() {
        let n = word.chars().count();
        let need = if used == 0 { n } else { used + 1 + n };
        if used > 0 && need > per_line {
            lines += 1;
            used = 0;
        }
        // A word longer than a line breaks across ceil(n / per_line) lines.
        if used == 0 && n > per_line {
            lines += (n - 1) / per_line;
            used = n % per_line;
            if used == 0 { used = per_line; }
        } else {
            used = if used == 0 { n } else { used + 1 + n };
        }
    }
    lines
}

/// Natural card height: pinned chrome plus the taller tab (list + footer),
/// so switching tabs never moves or resizes the card. The 2·BORDER term is
/// a code-side addition (build.py leaves it out): the border is drawn inside
/// the card's box here. `perm_rows_h` is the summed [`perm_row_height`]s.
pub fn natural_height(action_rows: usize, perm_rows_h: f32, tabs: bool, scale: f32, card_w: f32) -> f32 {
    let actions = action_rows as f32 * action_row_height(scale) + 2.0 * action_slop(scale) + ACT_FOOTER + DIVIDER;
    let perms = if tabs { perm_rows_h.max(ROW_H) + perm_footer_height(scale, card_w) } else { 0.0 };
    chrome(tabs, scale) + actions.max(perms)
}

/// Smallest card: chrome, one list row and the larger footer.
pub fn min_height(tabs: bool, scale: f32, card_w: f32) -> f32 {
    chrome(tabs, scale) + action_row_height(scale) + 2.0 * action_slop(scale) + (ACT_FOOTER + DIVIDER).max(if tabs { perm_footer_height(scale, card_w) } else { 0.0 })
}

/// Left edge of the notch whose tip points at `anchor_x`, kept
/// [`NOTCH_CLEAR`] from either edge of a card at `left` that is `width` wide.
pub fn notch_left(anchor_x: f32, left: f32, width: f32) -> f32 {
    let lo = left + NOTCH_CLEAR;
    let hi = (left + width - NOTCH_CLEAR).max(lo);
    anchor_x.clamp(lo, hi) - NOTCH
}

/// Bottom-fade alpha of a list scrolled `scroll` of `max_scroll`: [`FADE_MAX`]
/// while more is below, easing out over the last [`FADE`] dp; 0 when the
/// list does not overflow.
pub fn fade_alpha(scroll: f32, max_scroll: f32) -> f32 {
    if max_scroll <= 0.5 {
        return 0.0;
    }
    FADE_MAX * ((max_scroll - scroll) / FADE).clamp(0.0, 1.0)
}

/// Scroll thumb (length, top) for a list `view_h` tall showing `content_h`
/// of content scrolled by `scroll`; None when nothing overflows.
pub fn thumb(view_h: f32, content_h: f32, scroll: f32) -> Option<(f32, f32)> {
    if content_h <= view_h + 0.5 || view_h <= 2.0 * THUMB_TOP {
        return None;
    }
    let track = view_h - 2.0 * THUMB_TOP;
    let len = (view_h * view_h / content_h).max(THUMB_MIN).min(track);
    let frac = (scroll / (content_h - view_h)).clamp(0.0, 1.0);
    Some((len, THUMB_TOP + frac * (track - len)))
}

// ---------------------------------------------------------------- motion

/// Motion time scale with the reduce-motion floor: reduce shortens, never
/// cuts (motion-entrances §1.4). A legacy 0 plays at the fastest scale.
pub fn shorten(k: f32) -> f32 {
    if k > 0.0 { k } else { tang_motion::env::MIN_TIME_SCALE }
}

/// Reduce-motion entrance: α only on the FADE curve over 120 ms
/// (`RM_IN_MS`) from `at`: (opacity, moving).
pub fn rm_fade_in(at: Instant, now: Instant) -> (f32, bool) {
    if now < at {
        return (0.0, true);
    }
    let x = now.saturating_duration_since(at).as_secs_f32() / (tang_motion::tokens::RM_IN_MS as f32 / 1000.0);
    if x >= 1.0 { (1.0, false) } else { (tang_motion::sampled::cached(tang_motion::tokens::FADE).ease(x), true) }
}

/// Open spring (the icon's LIFT spring) progress `elapsed` seconds in.
fn open_at(elapsed: f32) -> f32 {
    let (dur, ease) = sampled_easing(spring(LIFT_SPRING), 0.001);
    let k = elapsed / dur.as_secs_f32();
    if k >= 1.0 {
        1.0
    } else if k <= 0.0 {
        0.0
    } else {
        ease(k)
    }
}

/// Open/close progress `p` (1 = open; the spring may overshoot a little)
/// and whether it is still moving. `k` is the animator duration scale:
/// durations stretch by `k`, and `k` = 0 (reduce motion) jumps to the end.
/// A close starts from wherever the open had got to.
pub fn open_progress(opened: Instant, closing: Option<Instant>, k: f32) -> (f32, bool) {
    open_progress_dur(opened, closing, k, CLOSE)
}

/// [`open_progress`] with the close's duration ([`CLOSE`] or [`CLOSE_TAP`]).
pub fn open_progress_dur(opened: Instant, closing: Option<Instant>, k: f32, close: Duration) -> (f32, bool) {
    let k = shorten(k);
    let now = Instant::now();
    let secs = |a: Instant, b: Instant| b.saturating_duration_since(a).as_secs_f32() / k;
    let settle = sampled_easing(spring(LIFT_SPRING), 0.001).0.as_secs_f32();
    match closing {
        Some(at) => {
            let from = open_at(secs(opened, at)).min(1.0);
            let t = (secs(at, now) / close.as_secs_f32()).min(1.0);
            (from * (1.0 - t * t), t < 1.0)
        }
        None => {
            let e = secs(opened, now);
            (open_at(e), e < settle)
        }
    }
}

/// How the card looks at open progress `p`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenStyle {
    pub opacity: f32,
    /// Width factor (0.92 → 1).
    pub width: f32,
    /// Slide toward the anchor (dp).
    pub slide: f32,
    /// Scrim alpha (0..=SCRIM).
    pub scrim: f32,
}

/// Opacity and scrim clamp; width and slide keep the spring's overshoot.
pub fn open_style(p: f32) -> OpenStyle {
    let q = p.clamp(0.0, 1.0);
    OpenStyle { opacity: q, width: 0.92 + 0.08 * p, slide: 12.0 * (1.0 - p), scrim: SCRIM * q }
}

/// Progress 0..1 (spring, may overshoot) of a one-shot started at `at` on
/// `cfg`, with the motion time scale `k` (from `MotionEnv::time_scale`, never 0;
/// a legacy 0 plays at the fastest scale) and
/// whether it is still moving.
pub fn spring_since(at: Instant, now: Instant, cfg: (f32, f32, f32), k: f32) -> (f32, bool) {
    let k = shorten(k);
    // tang-motion: exact spring response, settle time cached per config
    // (was searched on every call). `k` is never 0 (reduce shortens, never cuts).
    tang_motion::sampled::since(tang_motion::SpringCfg::from_tuple(cfg), now.saturating_duration_since(at).as_secs_f32(), k)
}

// ------------------------------------------------------------ tab switch (Q)

/// List slide distance on a tab switch (dp).
pub const TAB_SLIDE: f32 = 16.0;

/// Selected-segment pill on a tab switch from `from` to `to` (0 / 1) at
/// spring progress `e` (LIFT_SPRING, may overshoot): (position in tab slots,
/// width factor). The width stretches × (1 + 0.4·sin(π·p_travel)), p_travel
/// being the travel relative to the starting tab, so it is exactly 1 at rest.
pub fn tab_pill(from: usize, to: usize, e: f32) -> (f32, f32) {
    let (a, b) = (from as f32, to as f32);
    let pos = a + (b - a) * e;
    if from == to {
        return (pos, 1.0);
    }
    if e <= 0.0 || e >= 1.0 {
        return (pos, 1.0);
    }
    (pos, 1.0 + 0.4 * (std::f32::consts::PI * e).sin())
}

/// Tab-switch list slide at progress `q` (0..1, HOLD_SPRING duration),
/// moving toward tab `to` from `from`: ((outgoing dx, opacity), (incoming dx,
/// opacity)). The outgoing list slides 16 dp away from the new tab; the
/// incoming one arrives from 16 dp on the other side.
pub fn tab_slide(from: usize, to: usize, q: f32) -> ((f32, f32), (f32, f32)) {
    let q = q.clamp(0.0, 1.0);
    let dir = if to > from { 1.0 } else if to < from { -1.0 } else { 0.0 };
    // The outgoing list is gone by mid-slide and the incoming one only fades
    // in after it, so the two never overlap illegibly (3.7 Q).
    let out_a = (1.0 - 2.0 * q).max(0.0);
    let in_a = (2.0 * q - 0.5).clamp(0.0, 1.0);
    ((-dir * TAB_SLIDE * q, out_a), (dir * TAB_SLIDE * (1.0 - q), in_a))
}

/// Everything a tab switch draws at `now`, from `changed_at` (scale `k`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabMotion {
    /// Pill position (tab slots) and width factor.
    pub pill: (f32, f32),
    /// Outgoing (dx, opacity), None once it has gone.
    pub out: Option<(f32, f32)>,
    /// Incoming (dx, opacity).
    pub inc: (f32, f32),
    /// Glyph moment on the new tab's glyph: (bump, progress).
    pub glyph: (f32, f32),
    pub moving: bool,
}

/// Tab-switch motion: pill on LIFT_SPRING, list slide over the HOLD_SPRING
/// duration (linear progress), glyph moment 240 ms. Reduce motion (`k` 0)
/// or no switch yet: the end state.
pub fn tab_motion(from: usize, to: usize, changed_at: Option<Instant>, now: Instant, k: f32) -> TabMotion {
    tab_motion_from(from as f32, false, to, changed_at, now, k)
}

/// [`tab_motion`] starting from the pill's current position `from` (tab
/// slots, possibly mid-travel). `retap`: the switch interrupted one still
/// running, so there is no outgoing list layer (it would reappear at full
/// opacity); the incoming list fades in from where the slide is.
pub fn tab_motion_from(from: f32, retap: bool, to: usize, changed_at: Option<Instant>, now: Instant, k: f32) -> TabMotion {
    let rest = TabMotion { pill: (to as f32, 1.0), out: None, inc: (0.0, 1.0), glyph: (0.0, 1.0), moving: false };
    let Some(at) = changed_at else { return rest };
    let b = to as f32;
    let k = shorten(k);
    if (from - b).abs() < 1e-4 {
        return rest;
    }
    let (e, m1) = spring_since(at, now, LIFT_SPRING, k);
    let el = now.saturating_duration_since(at).as_secs_f32() / k;
    let hold = sampled_easing(spring(crate::icon::motion::HOLD_SPRING), 0.001).0.as_secs_f32();
    let q = (el / hold).clamp(0.0, 1.0);
    let src = if from < b { to.saturating_sub(1) } else { to + 1 };
    let (out, inc) = tab_slide(src, to, q);
    let (bump, gp) = glyph_bump(Duration::from_secs_f32(el));
    let pos = from + (b - from) * e;
    let w = if e <= 0.0 || e >= 1.0 { 1.0 } else { 1.0 + 0.4 * (b - from).abs().min(1.0) * (std::f32::consts::PI * e).sin() };
    let out = if retap { None } else { (q < 1.0).then_some(out) };
    TabMotion { pill: (pos, w), out, inc, glyph: (bump, gp), moving: m1 || q < 1.0 || gp < 1.0 }
}

// ------------------------------------------------------------ drag lift (Q)

/// Held shortcut row lift (dp, up-left) on LIFT_SPRING from `held_at`: the
/// row body rises 4 dp over a static 4 dp text shadow. Reduce motion: no
/// lift spring (the row is lifted at once).
pub fn drag_lift(held_at: Instant, now: Instant, k: f32) -> (f32, bool) {
    let (v, moving) = spring_since(held_at, now, LIFT_SPRING, k);
    (crate::icon::motion::LIFT * v, moving)
}

/// Dropped shortcut row: the lift settles from LIFT back to 0 on
/// SETTLE_SPRING from `dropped_at`. Reduce motion: at rest at once.
pub fn drop_settle(dropped_at: Instant, now: Instant, k: f32) -> (f32, bool) {
    let (v, moving) = spring_since(dropped_at, now, crate::icon::motion::SETTLE_SPRING, k);
    if !moving {
        return (0.0, false);
    }
    (crate::icon::motion::LIFT * (1.0 - v), true)
}

// ------------------------------------------------------------- overscroll (Q)

/// Overscroll rubber band: the list content offsets `8·tanh(o/8)` dp for a
/// finger `o` dp past either end (signed), never more than 8.
pub const OVERSCROLL: f32 = 8.0;

pub fn overscroll_offset(o: f32) -> f32 {
    OVERSCROLL * (o / OVERSCROLL).tanh()
}

/// After release: the offset springs from `from` back to 0 on SETTLE_SPRING.
pub fn overscroll_return(from: f32, released_at: Instant, now: Instant, k: f32) -> (f32, bool) {
    let (v, moving) = spring_since(released_at, now, crate::icon::motion::SETTLE_SPRING, k);
    if !moving {
        return (0.0, false);
    }
    (from * (1.0 - v), true)
}

// ------------------------------------------------------------ card shake (Q)

pub fn shake_dur() -> Duration {
    Duration::from_millis(crate::pill::motion::SHAKE_DELAY_MS + crate::pill::motion::WIGGLE_MS)
}

/// Disabled-action head shake of the whole card at half the pill's travel:
/// (dx dp, moving). Reduce motion: none.
pub fn card_shake(reject_at: Instant, now: Instant, k: f32) -> (f32, bool) {
    let k = shorten(k);
    let el = now.saturating_duration_since(reject_at).as_secs_f32() / k;
    let d = shake_dur().as_secs_f32();
    if el >= d {
        return (0.0, false);
    }
    (crate::pill::head_shake(crate::pill::shake_progress(el / d)) * 0.5, true)
}

// ---------------------------------------------------------------- pieces

pub fn muted(t: &Theme) -> Rgb {
    t.palette.muted.to_rgb_in(tang_theme::output_gamut())
}

/// Subtle text-coloured tint (~15%) laid over a muted fill.
pub fn tint(t: &Theme) -> Rgba {
    ca(t.text(), 0x26)
}

/// The card: `RADIUS`, surface fill, `BORDER` text outline, hard (no-blur)
/// accent shadow offset (`SHADOW`, `SHADOW`).
pub fn card(t: &Theme) -> Div {
    if crate::skin::on() {
        return div().relative().rounded(px(RADIUS)).child(crate::skin::float(RADIUS));
    }
    div()
        .rounded(px(RADIUS))
        .bg(c(t.surface()))
        .border(px(BORDER))
        .border_color(c(t.text()))
        .shadow(hard_shadow(t.accent(), SHADOW, SHADOW))
}

/// Header text: small caps look (uppercase, hair-spaced letters).
pub fn small_caps(s: &str) -> String {
    let up: Vec<String> = s.chars().map(|ch| ch.to_uppercase().to_string()).collect();
    up.join("\u{200A}")
}

/// Header band: the app name in caps, Details (rem 10) `text_dim`, ellipsized.
pub fn header(t: &Theme, label: &str, scale: f32) -> Div {
    div()
        .flex_none()
        .h(px(header_height(scale)))
        .px(px(INSET))
        .flex()
        .items_center()
        .ty(Type::Details)
        .text_color(c(t.text_dim()))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(small_caps(label))
}

/// Read-only state switch: `accent` track with a `surface` knob right when
/// on, `muted` track with a `text_dim` knob left when off.
pub fn switch(t: &Theme, on: bool) -> Div {
    if crate::skin::on() {
        return switch_at(t, if on { 1.0 } else { 0.0 });
    }
    let inset = (SWITCH_H - KNOB) / 2.0;
    let knob = div()
        .absolute()
        .top(px(inset))
        .left(px(if on { SWITCH_W - KNOB - inset } else { inset }))
        .size(px(KNOB))
        .rounded(px(KNOB))
        .bg(c(if on { t.surface() } else { t.text_dim() }));
    div()
        .relative()
        .flex_none()
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .rounded(px(SWITCH_H))
        .bg(c(if on { t.accent() } else { muted(t) }))
        .child(knob)
}

/// The v2 switch: a well pressed into what it lies on, with a knob that slides
/// from left (off, `text_dim`) to right (on, `accent`) as `l` goes 0..1.
pub fn switch_at(t: &Theme, l: f32) -> Div {
    let l = l.clamp(0.0, 1.0);
    let d = KNOB - 4.0;
    let inset = (SWITCH_H - d) / 2.0;
    let dot = |col: Rgba| div().absolute().inset_0().rounded(px(d / 2.0)).bg(col);
    div()
        .relative()
        .flex_none()
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .rounded(px(SWITCH_H / 2.0))
        .child(crate::skin::piece(SWITCH_H / 2.0, crate::skin::Kind::Well))
        .child(div().absolute().inset(px(2.0)).rounded(px(SWITCH_H / 2.0)).bg(ca(t.accent(), (0x50 as f32 * l).round() as u8)))
        .child(div().absolute().top(px(inset)).left(px(inset + l * (SWITCH_W - d - 2.0 * inset))).size(px(d))
            .child(dot(c(t.text_dim())).opacity(1.0 - l))
            .child(dot(c(t.accent())).opacity(l)))
}

/// Vertical slop each side of a row's [`ROW_H`] visual inside its [`ROW_HIT`] target.
pub const ROW_SLOP: f32 = (ROW_HIT - ROW_H) / 2.0;
/// Horizontal padding inside a row band, and the lead-to-label gap.
pub const ROW_PAD_X: f32 = 8.0;
pub const ROW_GAP: f32 = 12.0;

/// A menu row's (visual, hit) heights at font scale `scale`: the visual
/// band grows with its text ([`text_row_height`]), the hit area keeps
/// [`ROW_SLOP`] above and below it (40 / 48 dp at scale 1).
pub fn row_heights(scale: f32, sub: bool) -> (f32, f32) {
    let v = perm_row_height(scale, sub);
    (v, v + 2.0 * ROW_SLOP)
}

/// The row band (popup row geometry): `PAD` side margin, `h` tall, 8 dp
/// padding, 12 dp lead gap, P type, inner-radius corners. Styles only: the
/// caller adds children and its pressed fill (`muted`).
pub fn row_band(h: f32) -> Div {
    div()
        .mx(px(PAD))
        .h(px(h))
        .px(px(ROW_PAD_X))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(ROW_GAP))
        .ty(Type::P)
        .rounded(px(RADIUS - PAD))
}

/// A row's lead: `glyph` centred in a [`SHORTCUT_ICON`] box.
pub fn row_lead(g: Glyph, color: Rgba) -> Div {
    div().size(px(SHORTCUT_ICON)).flex().items_center().justify_center().child(glyph(g, color))
}

/// A row's label: fills the band, ellipsized.
pub fn row_label(color: Rgba, label: impl IntoElement) -> Div {
    div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(color).child(label)
}

/// What a [`row`] shows.
#[derive(Clone, Default)]
pub struct Row {
    pub glyph: Option<Glyph>,
    pub label: SharedString,
    /// Details line under the label, `text_dim`.
    pub sub: Option<SharedString>,
    /// Trailing read-only [`switch`].
    pub toggle: Option<bool>,
    /// Destructive: label and glyph in `accent`.
    pub danger: bool,
}

impl Row {
    pub fn new(glyph: Glyph, label: impl Into<SharedString>) -> Self {
        Row { glyph: Some(glyph), label: label.into(), ..Default::default() }
    }
    pub fn sub(mut self, s: impl Into<SharedString>) -> Self {
        self.sub = Some(s.into());
        self
    }
    pub fn toggle(mut self, on: bool) -> Self {
        self.toggle = Some(on);
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

/// A complete menu row: a [`ROW_HIT`] target (clickable, `id`) holding the
/// [`row_band`] visual, which takes the `muted` fill while pressed.
pub fn row(t: &Theme, id: impl Into<ElementId>, r: Row) -> Stateful<Div> {
    let (v, hit) = row_heights(crate::font_scale(), r.sub.is_some());
    let color = c(if r.danger { t.accent() } else { t.text() });
    let group: SharedString = "tang-menu-row".into();
    let text = match r.sub {
        None => row_label(color, r.label),
        Some(sub) => div().flex_1().min_w_0().flex().flex_col().line_height(gpui::relative(LINE))
            .child(row_label(color, r.label))
            .child(row_label(c(t.text_dim()), sub).ty(Type::Details)),
    };
    let band = row_band(v)
        .id("row-band")
        .group_active(group.clone(), |s| s.bg(c(muted(t))))
        .children(r.glyph.map(|g| row_lead(g, color)))
        .child(text)
        .children(r.toggle.map(|on| switch(t, on)));
    div().id(id).group(group).flex_none().h(px(hit)).py(px(ROW_SLOP)).flex().flex_col().child(band)
}

/// Small triangle pointing at the anchor: `down` when the card is above it.
/// Filled `fill`, stroked `outline` on the two slanted sides only.
pub fn notch(fill: Rgba, outline: Rgba, down: bool) -> impl IntoElement {
    // Glass has no outline to point with.
    let (fill, outline) = if crate::skin::on() { (Rgba { a: 0.0, ..fill }, Rgba { a: 0.0, ..outline }) } else { (fill, outline) };
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            // Cached sprites (crate::pen): no GPU path while a menu is open.
            let tri = |w: f32, h: f32, stroke: Option<f32>| {
                let p = |x: f32, y: f32| point(px(x), px(y));
                let (base, tip) = if down { (0.0, h) } else { (h, 0.0) };
                let mut pb = match stroke { Some(sw) => crate::pen::PathBuilder::stroke(px(sw)), None => crate::pen::PathBuilder::fill() };
                pb.move_to(p(0.0, base));
                pb.line_to(p(w / 2.0, tip));
                pb.line_to(p(w, base));
                if stroke.is_none() {
                    pb.close();
                }
                vec![pb]
            };
            let dir = if down { "down" } else { "up" };
            crate::pen::paint_cached(window, b, crate::pen::id(&format!("notch-fill-{dir}")), fill, |w, h, _| tri(w, h, None));
            crate::pen::paint_cached(window, b, crate::pen::id(&format!("notch-line-{dir}")), outline, |w, h, sf| tri(w, h, Some(BORDER * sf)));
        },
    )
    .w(px(NOTCH * 2.0))
    .h(px(NOTCH))
}

/// Overlays for an overflowing list (place inside a `relative` wrapper of
/// the list): the bottom fade in `surface` and the thumb in `text_dim` 70%.
/// Neither takes input.
pub fn scroll_cue(t: &Theme, view_h: f32, content_h: f32, scroll: f32) -> Vec<AnyElement> {
    let mut v = Vec::new();
    let a = fade_alpha(scroll, content_h - view_h);
    if a > 0.0 {
        let s = Hsla::from(c(t.surface()));
        v.push(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(FADE))
                .bg(linear_gradient(180.0, linear_color_stop(s.opacity(0.0), 0.0), linear_color_stop(s.opacity(a), 1.0)))
                .into_any_element(),
        );
    }
    if let Some((len, top)) = thumb(view_h, content_h, scroll) {
        v.push(
            div()
                .absolute()
                .right(px(THUMB_RIGHT))
                .top(px(top))
                .w(px(THUMB_W))
                .h(px(len))
                .rounded(px(THUMB_W / 2.0))
                .bg(ca(t.text_dim(), 0xb3))
                .into_any_element(),
        );
    }
    v
}

/// Full-screen scrim strip from `top` to `bottom` (None = viewport bottom):
/// the theme `bg` at `alpha`. The caller wires the dismiss handlers.
pub fn scrim(t: &Theme, alpha: f32) -> Div {
    div().absolute().left_0().right_0().bg(crate::scrim(t.bg(), (alpha.clamp(0.0, 1.0) * 255.0) as u8))
}

/// The clear band of a result-row anchor centred on `y`: [top, bottom),
/// `ROW_H` tall, clamped to the viewport `0..vh`.
pub fn clear_band(y: f32, vh: f32) -> (f32, f32) {
    let top = (y - ROW_H / 2.0).clamp(0.0, vh);
    let bottom = (y + ROW_H / 2.0).clamp(top, vh);
    (top, bottom)
}

// ---------------------------------------------------------------- round button

/// A round button's state. Static for now: the press / ripple / glyph
/// moment / pop-in motion (spec O) belongs to Phase 5 and slots in here.
#[derive(Clone, Copy, Debug, Default)]
pub struct ButtonState {
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
}

/// The round sticker button, [`BUTTON_HIT`] square: a 36 dp `muted` disc
/// with a `text` hard shadow and an 18 dp glyph, centred in the 48 dp
/// target. The caller gives it an id, a click handler and a TalkBack label.
pub fn round_button(t: &Theme, glyph: Glyph, s: ButtonState) -> AnyElement {
    let pressed = s.pressed && !s.disabled;
    let fill = if pressed { t.accent() } else { muted(t) };
    let ink = if s.disabled {
        t.text_dim()
    } else if pressed {
        t.bg()
    } else {
        t.text()
    };
    let g = (BUTTON - GLYPH) / 2.0;
    let d = px(if pressed { BUTTON_SHADOW } else { 0.0 });
    let face = div()
        .absolute()
        .top(d)
        .left(d)
        .size(px(BUTTON))
        .rounded(px(BUTTON))
        .bg(c(fill))
        .child(div().absolute().top(px(g)).left(px(g)).child(glyph_at(glyph, c(ink), GLYPH)));
    let shadow = div()
        .absolute()
        .top(px(BUTTON_SHADOW))
        .left(px(BUTTON_SHADOW))
        .size(px(BUTTON))
        .rounded(px(BUTTON))
        .bg(c(t.text()));
    let inset = (BUTTON_HIT - BUTTON) / 2.0;
    let sticker = div().absolute().top(px(inset)).left(px(inset)).size(px(BUTTON + BUTTON_SHADOW)).child(shadow).child(face);
    let ring_at = BUTTON_HIT / 2.0 - FOCUS_R;
    let mut el = div().relative().flex_none().size(px(BUTTON_HIT)).child(sticker);
    if s.focused {
        el = el.child(
            div()
                .absolute()
                .top(px(ring_at))
                .left(px(ring_at))
                .size(px(2.0 * FOCUS_R))
                .rounded(px(2.0 * FOCUS_R))
                .border(px(2.0))
                .border_color(c(t.accent())),
        );
    }
    el.into_any_element()
}

// ------------------------------------------------- round button motion (spec O)

/// What a round button is doing (spec O). Held states are booleans; one-shot
/// moments are timed from instants the caller keeps (GPUI forgets element
/// state when the menu closes, so counters would replay).
#[derive(Clone, Copy, Debug, Default)]
pub struct RoundButtonMotion {
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
    /// Released after a tap: ripple + glyph moment play once from here.
    pub released_at: Option<Instant>,
    /// Pop-in time (menu open stagger, spec Q index sequence).
    pub appear_at: Option<Instant>,
    /// Disabled tap: head shake at half travel.
    pub reject_at: Option<Instant>,
}

/// Ripple length and the glyph moment's fixed duration.
pub const RIPPLE: Duration = Duration::from_millis(360);
pub const GLYPH_MOMENT: Duration = Duration::from_millis(240);
const WAVE_N: f32 = 6.0;
const WAVE_A: f32 = 0.06;
const WAVE_SEGMENTS: usize = 72;

/// Ripple envelope: `exp(−t/0.110) · max(0, 1 − t/0.360)`, t in seconds.
pub fn ripple_env(t: f32) -> f32 {
    (-t / 0.110).exp() * (1.0 - t / 0.360).max(0.0)
}

/// Wave radius at angle θ, `t` seconds into the ripple: R·(1 + a·env·sin(nθ + φ)).
pub fn ripple_radius(r: f32, theta: f32, t: f32) -> f32 {
    let phi = std::f32::consts::TAU * 3.0 * t;
    r * (1.0 + WAVE_A * ripple_env(t) * (WAVE_N * theta + phi).sin())
}

/// Glyph moment: `bump = sin(π·p)` over a fixed 240 ms, and p itself.
pub fn glyph_bump(elapsed: Duration) -> (f32, f32) {
    let p = (elapsed.as_secs_f32() / GLYPH_MOMENT.as_secs_f32()).clamp(0.0, 1.0);
    ((std::f32::consts::PI * p).sin(), p)
}

/// The ripple's waving disc alone, `t` s in (welcome burst, motion-polish 2).
pub fn wave_burst(color: Rgba, t: f32) -> gpui::Canvas<()> {
    wave_disc(color, Some(t))
}

/// The ripple's waving outline as a ring of `width` (an outlined icon
/// button's ring waving in place of its plain border; same wave as
/// [`wave_burst`], so it settles onto the plain ring with no step).
pub fn wave_ring(color: Rgba, t: f32, width: f32) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let r = f32::from(b.size.width.min(b.size.height)) / 2.0;
            let (cx, cy) = (b.origin.x + px(r), b.origin.y + px(r));
            let mut pb = PathBuilder::stroke(px(width));
            for k in 0..=WAVE_SEGMENTS {
                let th = std::f32::consts::TAU * k as f32 / WAVE_SEGMENTS as f32;
                let rr = ripple_radius(r, th, t) - width / 2.0;
                let pt = point(cx + px(rr * th.cos()), cy + px(rr * th.sin()));
                if k == 0 { pb.move_to(pt) } else { pb.line_to(pt) }
            }
            pb.close();
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
}

/// A disc of radius `r` centred in its bounds, its outline waving `t` s into
/// the ripple (`None` = plain circle).
fn wave_disc(color: Rgba, t: Option<f32>) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            // A plain circle is a cached sprite; only the waving ripple draws a GPU path.
            if t.is_none() {
                crate::pen::paint_cached(window, b, crate::pen::id("disc"), color, |w, h, _| {
                    let r = w.min(h) / 2.0;
                    let mut pb = crate::pen::PathBuilder::fill();
                    for k in 0..=WAVE_SEGMENTS {
                        let th = std::f32::consts::TAU * k as f32 / WAVE_SEGMENTS as f32;
                        let pt = point(px(r + r * th.cos()), px(r + r * th.sin()));
                        if k == 0 { pb.move_to(pt) } else { pb.line_to(pt) }
                    }
                    pb.close();
                    vec![pb]
                });
                return;
            }
            let r = f32::from(b.size.width.min(b.size.height)) / 2.0;
            let (cx, cy) = (b.origin.x + px(r), b.origin.y + px(r));
            let mut pb = PathBuilder::fill();
            for k in 0..=WAVE_SEGMENTS {
                let th = std::f32::consts::TAU * k as f32 / WAVE_SEGMENTS as f32;
                let rr = t.map_or(r, |t| ripple_radius(r, th, t));
                let pt = point(cx + px(rr * th.cos()), cy + px(rr * th.sin()));
                if k == 0 { pb.move_to(pt) } else { pb.line_to(pt) }
            }
            pb.close();
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
}

/// The round button with motion (spec O + review corrections). Returns the
/// element and whether a timed moment is still running (request a frame).
pub fn round_button_ex(t: &Theme, id: impl Into<gpui::ElementId>, glyph: Glyph, m: RoundButtonMotion, reduce: bool) -> (AnyElement, bool) {
    use gpui::{prelude::FluentBuilder, AnimationExt, SharedString, SpringAnimation};
    let id: gpui::ElementId = id.into();
    let mut moving = false;
    let now = Instant::now();
    let since = |at: Option<Instant>| at.map(|a| now.saturating_duration_since(a));
    let pressed = m.pressed && !m.disabled;
    // Ripple and glyph moment, from the release.
    let rip_t = since(m.released_at).filter(|d| !reduce && !m.disabled && *d < RIPPLE).map(|d| d.as_secs_f32());
    let (bump, prog) = match since(m.released_at) {
        Some(d) if !reduce && !m.disabled && d < GLYPH_MOMENT => glyph_bump(d),
        _ => (0.0, 1.0),
    };
    if rip_t.is_some() || bump > 0.0 {
        moving = true;
    }
    let ink = if m.disabled { t.text_dim() } else if pressed { t.bg() } else { t.text() };
    let g = (BUTTON - GLYPH) / 2.0;
    let (fill_off, fill_on) = (muted(t), t.accent());
    let face_fill = if reduce { if pressed { fill_on } else { fill_off } } else { fill_off };
    let face = div()
        .absolute()
        .size(px(BUTTON))
        .when(!crate::skin::on(), |d| d.child(wave_disc(c(face_fill), rip_t).absolute().inset_0()))
        .child(div().absolute().top(px(g)).left(px(g)).child(glyph_moment(glyph, c(ink), GLYPH, bump, prog)));
    // Press: body onto its shadow and muted → accent, on HOLD_SPRING (reduce: jump).
    let face = if reduce {
        let d = px(if pressed { BUTTON_SHADOW } else { 0.0 });
        face.top(d).left(d).into_any_element()
    } else {
        let accent = div().absolute().inset_0().child(wave_disc(c(fill_on), rip_t).absolute().inset_0());
        div()
            .absolute()
            .size(px(BUTTON))
            .child(face)
            .with_spring(
                (SharedString::from(format!("rb-press-{id:?}")), 0usize),
                SpringAnimation::new(spring(crate::icon::motion::HOLD_SPRING)).to(if pressed { 1.0f32 } else { 0.0 }),
                |w, v: f32| {
                    let d = px(BUTTON_SHADOW * v.clamp(0.0, 1.2));
                    w.top(d).left(d)
                },
            )
            .child(accent.opacity(if pressed { 1.0 } else { 0.0 }))
            .into_any_element()
    };
    // v2: a glass key instead of a sticker with a hard shadow.
    let v2 = crate::skin::on();
    let shadow = if v2 { div().absolute().size(px(BUTTON)).child(crate::skin::piece(BUTTON / 2.0, crate::skin::Kind::Raised)) } else { div().absolute().top(px(BUTTON_SHADOW)).left(px(BUTTON_SHADOW)).size(px(BUTTON)).child(wave_disc(c(t.text()), rip_t).absolute().inset_0()) };
    let inset = (BUTTON_HIT - BUTTON) / 2.0;
    // Disabled tap: the pill's head shake at half travel.
    let shake_dur = Duration::from_millis(crate::pill::motion::SHAKE_DELAY_MS + crate::pill::motion::WIGGLE_MS);
    let shake = match since(m.reject_at) {
        Some(d) if !reduce && d < shake_dur => {
            moving = true;
            crate::pill::head_shake(crate::pill::shake_progress(d.as_secs_f32() / shake_dur.as_secs_f32())) * 0.5
        }
        _ => 0.0,
    };
    let sticker = div().absolute().top(px(inset)).left(px(inset + shake)).size(px(BUTTON + BUTTON_SHADOW)).child(shadow).child(face);
    let ring_at = BUTTON_HIT / 2.0 - FOCUS_R;
    let mut el = div().relative().flex_none().size(px(BUTTON_HIT)).child(sticker);
    // Focus ring fades in on the focus spring.
    let ring = div()
        .absolute()
        .top(px(ring_at))
        .left(px(ring_at))
        .size(px(2.0 * FOCUS_R))
        .rounded(px(2.0 * FOCUS_R))
        .border(px(2.0))
        .border_color(c(t.accent()));
    el = if reduce {
        if m.focused { el.child(ring) } else { el }
    } else {
        el.child(ring.with_spring(
            (SharedString::from(format!("rb-focus-{id:?}")), 0usize),
            SpringAnimation::new(spring(crate::icon::motion::LIFT_SPRING)).to(if m.focused { 1.0f32 } else { 0.0 }),
            |w, v: f32| w.opacity(v.clamp(0.0, 1.0)),
        ))
    };
    // Pop-in: rise 6 dp and fade in on HOLD_SPRING from appear_at.
    let (dur, ease) = sampled_easing(spring(crate::icon::motion::HOLD_SPRING), 0.001);
    let v = match m.appear_at {
        Some(at) if !reduce => {
            let k = now.saturating_duration_since(at).as_secs_f32() / dur.as_secs_f32();
            if now < at {
                moving = true;
                0.0
            } else if k < 1.0 {
                moving = true;
                ease(k)
            } else {
                1.0
            }
        }
        _ => 1.0,
    };
    let el = div().relative().top(px(crate::icon::motion::RISE * (1.0 - v))).opacity(v.clamp(0.0, 1.0)).child(el).into_any_element();
    (el, moving)
}

/// Spec Q pop-in: the element rises 6 dp and fades in on HOLD_SPRING from
/// `at` (from [`crate::icon::stagger`]). Returns the wrapper and whether it moves.
pub fn pop_in(el: impl IntoElement, at: Instant, reduce: bool) -> (Div, bool) {
    if reduce {
        let (a, moving) = rm_fade_in(at, Instant::now());
        return (div().opacity(a).child(el), moving);
    }
    let now = Instant::now();
    let (dur, ease) = sampled_easing(spring(crate::icon::motion::HOLD_SPRING), 0.001);
    let (v, moving) = if now < at {
        (0.0, true)
    } else {
        let k = now.saturating_duration_since(at).as_secs_f32() / dur.as_secs_f32();
        if k < 1.0 { (ease(k), true) } else { (1.0, false) }
    };
    (div().relative().top(px(crate::icon::motion::RISE * (1.0 - v))).opacity(v.clamp(0.0, 1.0)).child(el), moving)
}

/// [`pop_in`] as values for an element that is already `relative`:
/// (rise dp, opacity, moving).
pub fn pop_in_style(at: Instant, reduce: bool) -> (f32, f32, bool) {
    if reduce {
        let (a, moving) = rm_fade_in(at, Instant::now());
        return (0.0, a, moving);
    }
    let now = Instant::now();
    let (dur, ease) = sampled_easing(spring(crate::icon::motion::HOLD_SPRING), 0.001);
    if now < at {
        return (crate::icon::motion::RISE, 0.0, true);
    }
    let k = now.saturating_duration_since(at).as_secs_f32() / dur.as_secs_f32();
    if k >= 1.0 {
        return (0.0, 1.0, false);
    }
    let v = ease(k);
    (crate::icon::motion::RISE * (1.0 - v), v.clamp(0.0, 1.0), true)
}

/// Spec Q's one index sequence: header 0, tab bar 1, list rows 2…, footer buttons after.
pub fn pop_in_at(opened: Instant, idx: usize) -> Instant {
    crate::icon::stagger(opened + Duration::from_millis(60), idx.min(8))
}

// ------------------------------------------------------- toggle motion (spec P)

/// A toggle's state (spec P + review corrections), timed from instants the caller keeps.
#[derive(Clone, Copy, Debug, Default)]
pub struct ToggleMotion {
    pub on: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
    /// Knob position when the current flip began (0 / 1, the drag position, or 0.7 from Pending).
    pub from_p: f32,
    pub changed_at: Option<Instant>,
    /// Tapped, answer asynchronous (permission dialog …): Pending after 150 ms.
    pub pending_since: Option<Instant>,
    pub refused_at: Option<Instant>,
    pub disabled_tap_at: Option<Instant>,
    /// Finger travel in dp while dragging the knob.
    pub drag_x: Option<f32>,
}

const TRAVEL: f32 = SWITCH_W - KNOB - 2.0 * ((SWITCH_H - KNOB) / 2.0);
pub const WAIT_AFTER: Duration = Duration::from_millis(150);
pub const WAIT_P: f32 = 0.7;
const RUBBER: f32 = 2.0;

/// Knob width (dp) during a flip: widest mid-travel, exactly 16 outside it.
pub fn toggle_stretch(p: f32, from_p: f32, target: f32) -> f32 {
    if (target - from_p).abs() < 1e-6 {
        return KNOB;
    }
    let pt = ((p - from_p) / (target - from_p)).clamp(0.0, 1.0);
    KNOB * (1.0 + 0.4 * (std::f32::consts::PI * pt).sin())
}

/// Accent ink width (dp from the track's left edge) and alpha at knob position p.
pub fn toggle_ink(p: f32) -> (f32, f32) {
    let inset = (SWITCH_H - KNOB) / 2.0;
    let centre = inset + KNOB / 2.0 + p.clamp(0.0, 1.0) * TRAVEL;
    // Knob's trailing edge, plus the inset as it arrives, so p = 1 fills the track.
    ((centre + KNOB / 2.0 + inset * p.clamp(0.0, 1.0)).min(SWITCH_W), (p / 0.15).clamp(0.0, 1.0))
}

/// Drag: knob position from finger travel, rubber-banding ≤ 2 dp past the ends.
pub fn toggle_drag_p(from_p: f32, dx: f32) -> f32 {
    let raw = from_p * TRAVEL + dx;
    let x = if raw < 0.0 {
        -RUBBER * (-raw / RUBBER).tanh()
    } else if raw > TRAVEL {
        TRAVEL + RUBBER * ((raw - TRAVEL) / RUBBER).tanh()
    } else {
        raw
    };
    x / TRAVEL
}

/// Released drag → on?
pub fn toggle_drag_release(p: f32) -> bool {
    p >= 0.5
}

/// Toggle ripple envelope (on only): `exp(−t/0.09) · max(0, 1 − t/0.28)`.
pub fn toggle_ripple_env(t: f32) -> f32 {
    (-t / 0.09).exp() * (1.0 - t / 0.28).max(0.0)
}

/// The toggle with motion. Returns the element and whether it is moving.
///
/// `k` is the motion time scale ([`tang_motion::MotionEnv::time_scale`], never
/// 0): reduce motion plays every part of the toggle faster, it never cuts.
pub fn toggle_ex(t: &Theme, id: impl Into<gpui::ElementId>, m: ToggleMotion, k: f32) -> (AnyElement, bool) {
    use gpui::{AnimationExt, SharedString, SpringAnimation, prelude::FluentBuilder};
    let id: gpui::ElementId = id.into();
    let now = Instant::now();
    let mut moving = false;
    let k = k.max(tang_motion::env::MIN_TIME_SCALE);
    let target = if m.on { 1.0 } else { 0.0 };
    // LIFT flip, settle time cached once per process (was searched per render).
    let flip = tang_motion::sampled::cached(tang_motion::tokens::LIFT);
    let dur = Duration::from_secs_f32(flip.settle * k);
    let ease_from = |from: f32, to: f32, at: Instant, moving: &mut bool| -> f32 {
        let (e, m) = flip.since(now.saturating_duration_since(at).as_secs_f32(), k);
        *moving |= m;
        if m { from + (to - from) * e } else { to }
    };
    let mut breathe = 0.0;
    let mut flip_from = m.from_p;
    let (p, ripple_t) = if let Some(dx) = m.drag_x {
        (toggle_drag_p(m.from_p, dx), None)
    } else if let Some(r) = m.refused_at {
        flip_from = WAIT_P;
        (ease_from(WAIT_P, 0.0, r, &mut moving), None)
    } else if let (Some(s), None) = (m.pending_since, m.changed_at) {
        let el = now.saturating_duration_since(s);
        if el >= WAIT_AFTER {
            moving = true;
            breathe = (std::f32::consts::TAU * el.as_secs_f32() / 1.2).sin();
            (WAIT_P, None)
        } else {
            (m.from_p, None)
        }
    } else if let Some(at) = m.changed_at {
        let p = ease_from(m.from_p, target, at, &mut moving);
        // The knob's outline waves from the tap, both ways (sine ripple, 360 ms).
        let tt = now.saturating_duration_since(at).as_secs_f32() / k;
        let rip = if (m.from_p - target).abs() > 1e-3 && tt < RIPPLE.as_secs_f32() {
            moving = true;
            Some(tt)
        } else {
            None
        };
        (p, rip)
    } else {
        (target, None)
    };
    // Shake: refused (after its flip back) or a disabled tap.
    let shake_dur = Duration::from_millis(crate::pill::motion::SHAKE_DELAY_MS + crate::pill::motion::WIGGLE_MS).mul_f32(k);
    let shake_at = m.disabled_tap_at.or(m.refused_at.map(|r| r + dur));
    let shake = match shake_at.map(|a| now.checked_duration_since(a)) {
        Some(Some(d)) if d < shake_dur => {
            moving = true;
            crate::pill::head_shake(crate::pill::shake_progress(d.as_secs_f32() / shake_dur.as_secs_f32())) * 0.5
        }
        Some(None) => {
            moving = true;
            0.0
        }
        _ => 0.0,
    };
    if crate::skin::on() {
        let mut el = div().relative().left(px(shake)).child(switch_at(t, p + breathe / TRAVEL));
        if m.focused {
            el = el.child(div().absolute().inset(px(-4.0)).rounded(px(SWITCH_H)).border(px(2.0)).border_color(c(t.accent())));
        }
        if m.disabled {
            el = el.opacity(0.38);
        }
        return (div().flex_none().child(el).into_any_element(), moving);
    }
    let inset = (SWITCH_H - KNOB) / 2.0;
    let knob_w = if m.drag_x.is_some() { KNOB } else { toggle_stretch(p, flip_from, if m.refused_at.is_some() { 0.0 } else { target }) };
    let centre = inset + KNOB / 2.0 + p * TRAVEL + breathe;
    let (ink_w, ink_a) = toggle_ink(p);
    let knob_fill = if p >= 0.5 { t.surface() } else { t.text_dim() };
    let knob = div()
        .absolute()
        .top(px(inset))
        .left(px(centre - knob_w / 2.0))
        .w(px(knob_w))
        .h(px(KNOB))
        .rounded(px(KNOB))
        .bg(c(knob_fill));
    let knob = match ripple_t {
        Some(tt) => {
            let col = c(knob_fill);
            knob.bg(gpui::transparent_black()).child(
                canvas(|_, _, _| {}, move |b, _, window, _| {
                    let r = f32::from(b.size.height) / 2.0;
                    let (cx, cy) = (b.origin.x + b.size.width / 2.0, b.origin.y + px(r));
                    let mut pb = PathBuilder::fill();
                    for k in 0..=WAVE_SEGMENTS {
                        let th = std::f32::consts::TAU * k as f32 / WAVE_SEGMENTS as f32;
                        let rr = ripple_radius(r, th, tt);
                        let pt = point(cx + px(rr * th.cos()), cy + px(rr * th.sin()));
                        if k == 0 { pb.move_to(pt) } else { pb.line_to(pt) }
                    }
                    pb.close();
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, col);
                    }
                })
                .absolute()
                .inset_0(),
            )
        }
        None => knob,
    };
    let track = div()
        .absolute()
        .size_full()
        .rounded(px(SWITCH_H))
        .bg(c(muted(t)))
        .overflow_hidden()
        .when(ink_a > 0.0, |d| d.child(div().absolute().top_0().left_0().h_full().w(px(ink_w)).rounded(px(SWITCH_H)).bg(ca(t.accent(), (ink_a * 255.0) as u8))))
        .child(knob);
    let body = div().absolute().w(px(SWITCH_W)).h(px(SWITCH_H)).child(track);
    let body = body
        .with_spring(
            (SharedString::from(format!("tg-press-{id:?}")), 0usize),
            SpringAnimation::new(spring(tang_motion::tokens::HOLD.scaled(k).tuple())).to(if m.pressed { 1.0f32 } else { 0.0 }),
            |w, v: f32| {
                let d = px(2.0 * v);
                w.top(d).left(d)
            },
        )
        .into_any_element();
    let shadow = div().absolute().top(px(2.0)).left(px(2.0)).w(px(SWITCH_W)).h(px(SWITCH_H)).rounded(px(SWITCH_H)).bg(c(t.text()));
    let mut el = div().relative().flex_none().w(px(SWITCH_W + 2.0)).h(px(SWITCH_H + 2.0)).left(px(shake)).child(shadow).child(body);
    if m.focused {
        el = el.child(div().absolute().top(px(-4.0)).left(px(-4.0)).w(px(SWITCH_W + 8.0)).h(px(SWITCH_H + 8.0)).rounded(px(SWITCH_H)).border(px(2.0)).border_color(c(t.accent())));
    }
    if m.disabled {
        el = el.opacity(0.55);
    }
    (el.into_any_element(), moving)
}

/// Spec Q: a held shortcut row stays in the menu (lift in place, drop
/// settles back, nothing pinned) while the finger is over the card
/// `(x, y, w, h)`; only leaving it starts the pin-to-home drag. With no
/// measured card the caller keeps its plain touch-slop behaviour.
pub fn shortcut_drag_in_card(card: Option<(f32, f32, f32, f32)>, p: (f32, f32)) -> bool {
    card.is_some_and(|(x, y, w, h)| p.0 >= x && p.0 <= x + w && p.1 >= y && p.1 <= y + h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Step 1 parity (motion-entrances §7): the popup's Instant-based open
    /// curve and a tang-motion `Presence` on `Pattern::Popover` (LIFT) are the
    /// same spring, so porting a popover onto `Presence` changes nothing visible.
    #[test]
    fn open_curve_matches_presence_popover() {
        use tang_motion::{Animator, Corner, MotionEnv, Pattern, Presence};
        assert_eq!(tang_motion::SpringCfg::from_tuple(LIFT_SPRING), tang_motion::tokens::LIFT);
        let mut a = Animator::new();
        let mut p = Presence::new(&mut a, Pattern::Popover { anchor: Corner::TopLeft }, false);
        p.set(&mut a, true, false);
        let env = MotionEnv::default();
        let dt = 1.0 / 120.0;
        for f in 1..=40u64 {
            a.tick_dt(f, dt, &env);
            let curve = open_at(f as f32 * dt);
            assert!((a.get(p.p) - curve).abs() < 2e-3, "frame {f}: {} vs {curve}", a.get(p.p));
        }
    }

    #[test]
    fn row_geometry() {
        // 48 dp visual = 48 dp hit, no slop, at font scale 1.
        assert_eq!(row_heights(1.0, false), (ROW_H, ROW_HIT));
        assert_eq!(row_heights(1.0, true), (ROW_H, ROW_HIT));
        assert_eq!(ROW_SLOP, 0.0);
        // Bigger fonts grow the band; the slop stays.
        for (scale, sub) in [(4.0, false), (3.0, true)] {
            let (v, hit) = row_heights(scale, sub);
            assert!(v > ROW_H, "{scale} {sub}: {v}");
            assert_eq!(hit - v, 2.0 * ROW_SLOP);
        }
        assert!(row_heights(3.0, true).0 > row_heights(3.0, false).0);
        // Popup rows use the same band height.
        assert_eq!(row_heights(1.5, false).0, action_row_height(1.5));
        for s in [ROW_PAD_X, ROW_GAP] {
            assert!(s.is_finite() && s > 0.0);
        }
    }

    #[test]
    fn toggle_maths() {
        assert!((toggle_stretch(0.0, 0.0, 1.0) - KNOB).abs() < 1e-4);
        assert!((toggle_stretch(1.0, 0.0, 1.0) - KNOB).abs() < 1e-4);
        assert!((toggle_stretch(0.5, 0.0, 1.0) - KNOB * 1.4).abs() < 1e-4);
        let mut last = 0.0;
        for k in 0..=20 {
            let (w, _) = toggle_ink(k as f32 / 20.0);
            assert!(w >= last);
            last = w;
        }
        assert_eq!(toggle_ink(0.0).1, 0.0);
        assert_eq!(toggle_ink(1.0).0, SWITCH_W);
        assert!((toggle_ripple_env(0.0) - 1.0).abs() < 1e-6 && toggle_ripple_env(0.28) == 0.0);
        for dx in [-50.0, -5.0, 0.0, 30.0, 80.0] {
            let p = toggle_drag_p(0.0, dx);
            assert!(p * TRAVEL >= -RUBBER - 1e-4 && p * TRAVEL <= TRAVEL + RUBBER + 1e-4, "{dx} {p}");
        }
        assert!(!toggle_drag_release(0.49) && toggle_drag_release(0.51));
    }

    #[test]
    fn toggle_pending_and_reduce() {
        let t = tang_theme::builtin("wood-dark").unwrap();
        let fresh = ToggleMotion { pending_since: Some(Instant::now()), ..Default::default() };
        assert!(!toggle_ex(&t, "a", fresh, 1.0).1, "no Pending before 150 ms");
        let old = ToggleMotion { pending_since: Some(Instant::now() - Duration::from_millis(300)), ..Default::default() };
        assert!(toggle_ex(&t, "b", old, 1.0).1);
        let flip = ToggleMotion { on: true, from_p: 0.0, changed_at: Some(Instant::now()), ..Default::default() };
        assert!(toggle_ex(&t, "c", flip, 1.0).1);
        // Reduce motion shortens the flip, never cuts it.
        assert!(toggle_ex(&t, "d", flip, 0.25).1);
        assert!(!toggle_ex(&t, "f", ToggleMotion { changed_at: Some(Instant::now() - Duration::from_secs(2)), ..flip }, 0.25).1);
    }

    #[test]
    fn ripple_envelope_and_bounds() {
        assert!((ripple_env(0.0) - 1.0).abs() < 1e-6);
        assert_eq!(ripple_env(0.36), 0.0);
        for k in 0..100 {
            let t = k as f32 * 0.004;
            for j in 0..72 {
                let r = ripple_radius(18.0, j as f32 * 0.087, t);
                assert!(r <= 18.0 * 1.06 + 1e-4 && r >= 18.0 * 0.94 - 1e-4, "{r}");
            }
        }
    }

    #[test]
    fn glyph_moment_timing() {
        assert_eq!(glyph_bump(Duration::ZERO).0, 0.0);
        assert!((glyph_bump(Duration::from_millis(120)).0 - 1.0).abs() < 1e-3);
        assert!(glyph_bump(Duration::from_millis(240)).0.abs() < 1e-3);
        assert_eq!(glyph_bump(Duration::from_millis(500)).1, 1.0);
    }

    #[test]
    fn moving_ends_and_reduce_motion() {
        let t = tang_theme::builtin("wood-dark").unwrap();
        let old = Instant::now() - Duration::from_secs(2);
        let m = RoundButtonMotion { released_at: Some(old), appear_at: Some(old), reject_at: Some(old), ..Default::default() };
        assert!(!round_button_ex(&t, "a", Glyph::Info, m, false).1);
        let now = RoundButtonMotion { released_at: Some(Instant::now()), ..Default::default() };
        assert!(round_button_ex(&t, "b", Glyph::Info, now, false).1);
        assert!(!round_button_ex(&t, "c", Glyph::Info, now, true).1);
    }

    #[test]
    fn tab_pill_slides_and_stretches() {
        assert_eq!(tab_pill(0, 1, 0.0), (0.0, 1.0));
        let (pos, w) = tab_pill(0, 1, 1.0);
        assert_eq!(pos, 1.0);
        assert!((w - 1.0).abs() < 1e-5);
        let (pos, w) = tab_pill(0, 1, 0.5);
        assert_eq!(pos, 0.5);
        assert!((w - 1.4).abs() < 1e-5);
        assert_eq!(tab_pill(1, 0, 0.25).0, 0.75);
        // Overshoot moves the pill a little past but never widens it past rest.
        let (pos, w) = tab_pill(0, 1, 1.04);
        assert!(pos > 1.0 && (w - 1.0).abs() < 1e-5);
    }

    #[test]
    fn tab_slide_directions() {
        let (out, inc) = tab_slide(0, 1, 0.0);
        assert_eq!(out, (0.0, 1.0));
        assert_eq!(inc, (TAB_SLIDE, 0.0));
        let (out, inc) = tab_slide(0, 1, 1.0);
        assert_eq!(out, (-TAB_SLIDE, 0.0));
        assert_eq!(inc, (0.0, 1.0));
        let (out, inc) = tab_slide(1, 0, 0.5);
        assert_eq!(out, (TAB_SLIDE * 0.5, 0.0));
        assert_eq!(inc, (-TAB_SLIDE * 0.5, 0.5));
        // Never both lists substantially visible at once.
        for i in 0..=20 {
            let q = i as f32 / 20.0;
            let (o, n) = tab_slide(0, 1, q);
            assert!(o.1.min(n.1) <= 0.25, "q={q} out={} in={}", o.1, n.1);
        }
    }

    #[test]
    fn tab_motion_runs_then_rests() {
        let now = Instant::now();
        let m = tab_motion(0, 1, Some(now), now, 1.0);
        assert!(m.moving && m.out.is_some() && m.inc.1 == 0.0);
        let m = tab_motion(0, 1, Some(now - Duration::from_secs(2)), now, 1.0);
        assert!(!m.moving && m.out.is_none());
        assert_eq!(m.pill, (1.0, 1.0));
        // Reduce motion: end state at once.
        // Re-tap mid-switch: the pill starts where it is, no outgoing layer.
        let r = tab_motion_from(0.5, true, 0, Some(now), now, 1.0);
        assert_eq!(r.pill.0, 0.5);
        assert!(r.out.is_none());
        let r = tab_motion_from(0.5, true, 0, Some(now - Duration::from_secs(2)), now, 1.0);
        assert_eq!(r.pill, (0.0, 1.0));
        // Reduce motion shortens (0.25x floor), never cuts.
        assert!(tab_motion(0, 1, Some(now), now, 0.0).moving);
        let m = tab_motion(0, 1, Some(now - Duration::from_secs(1)), now, 0.0);
        assert!(!m.moving);
        assert_eq!((m.pill, m.out, m.inc, m.glyph.1), ((1.0, 1.0), None, (0.0, 1.0), 1.0));
        assert!(m.glyph.0.abs() < 1e-6);
    }

    #[test]
    fn glyph_moments_rest_at_zero() {
        use crate::glyph::{bolt_zap, shield_nod};
        assert_eq!(bolt_zap(0.0), (0.0, 0.0));
        assert_eq!(bolt_zap(1.0), (1.5, -1.5));
        assert_eq!(shield_nod(12.0, 22.0, 1.0), (12.0, 22.0));
        let (x, y) = shield_nod(12.0, 2.0, 0.0);
        assert!((x - 12.0).abs() < 1e-5 && (y - 2.0).abs() < 1e-5);
        let (x, _) = shield_nod(12.0, 2.0, 1.0);
        assert!((x - (12.0 + 20.0 * 8f32.to_radians().sin())).abs() < 1e-4);
    }

    #[test]
    fn drop_settle_returns_to_rest() {
        let now = Instant::now();
        let (l, moving) = drop_settle(now, now, 1.0);
        assert!(moving && (l - crate::icon::motion::LIFT).abs() < 1e-3);
        assert_eq!(drop_settle(now - Duration::from_secs(2), now, 1.0), (0.0, false));
        assert_eq!(drop_settle(now - Duration::from_secs(1), now, 0.0), (0.0, false));
    }

    #[test]
    fn overscroll_rubber_band() {
        assert_eq!(overscroll_offset(0.0), 0.0);
        for o in [-1000.0, -40.0, -3.0, 3.0, 40.0, 1000.0] {
            let v = overscroll_offset(o);
            assert!(v.abs() <= OVERSCROLL + 1e-5 && v.signum() == o.signum() && v.abs() < o.abs(), "{o} {v}");
        }
        assert!((overscroll_offset(0.01) - 0.01).abs() < 1e-4, "linear near 0");
        let now = Instant::now();
        assert!(overscroll_return(6.0, now, now, 1.0).1);
        assert_eq!(overscroll_return(6.0, now - Duration::from_secs(2), now, 1.0), (0.0, false));
        assert_eq!(overscroll_return(6.0, now - Duration::from_secs(1), now, 0.0), (0.0, false));
    }

    #[test]
    fn card_shake_curve() {
        let now = Instant::now();
        assert_eq!(card_shake(now, now, 1.0), (0.0, true));
        let mut peak: f32 = 0.0;
        for ms in (0..shake_dur().as_millis() as u64).step_by(4) {
            let (dx, moving) = card_shake(now - Duration::from_millis(ms), now, 1.0);
            assert!(moving);
            peak = peak.max(dx.abs());
        }
        assert!(peak > 2.0 && peak <= crate::pill::motion::WIGGLE * 0.5 + 1e-4, "{peak}");
        assert_eq!(card_shake(now - shake_dur(), now, 1.0), (0.0, false));
        assert_eq!(card_shake(now - shake_dur(), now, 0.0), (0.0, false));
    }

    #[test]
    fn drag_lift_and_reduce_motion_end_states() {
        let now = Instant::now();
        let (l, moving) = drag_lift(now, now, 1.0);
        assert!(moving && l.abs() < 1e-3);
        assert_eq!(drag_lift(now - Duration::from_secs(2), now, 1.0), (crate::icon::motion::LIFT, false));
        // Reduce motion shortens, never cuts: a legacy 0 plays at the 0.25x floor,
        // and the pop-in becomes a 120 ms α-only fade (no rise).
        assert!(drag_lift(now, now, 0.0).1);
        assert_eq!(drag_lift(now - Duration::from_secs(1), now, 0.0), (crate::icon::motion::LIFT, false));
        assert!(open_progress(now, None, 0.0).1);
        assert!(open_progress_dur(now, Some(now), 0.0, CLOSE_TAP).1);
        let (rise, a, moving) = pop_in_style(now, true);
        assert_eq!(rise, 0.0);
        assert!(moving && a < 0.05);
        let (_, a, moving) = pop_in_style(now - Duration::from_millis(60), true);
        assert!(moving && a > 0.0 && a < 1.0);
        assert_eq!(pop_in_style(now - Duration::from_millis(121), true), (0.0, 1.0, false));
        assert!(spring_since(now, now, LIFT_SPRING, 0.0).1);
    }

    fn pow2_sum(x: f32) -> bool {
        let n = x as u32;
        x.fract() == 0.0 && n > 0 && n.count_ones() <= 2
    }

    #[test]
    fn sizes_follow_the_rule() {
        for s in [RADIUS, HEADER_H, ROW_H, ROW_HIT, SHORTCUT_ICON, BUTTON, BUTTON_HIT, PAD, NOTCH, NOTCH_CLEAR, TABS, TABS_H, TAB_GLYPH, INSET, ACT_FOOTER, PERM_FOOTER, SWITCH_W, SWITCH_H, KNOB, MAX_W, FADE, THUMB_MIN, GAP] {
            assert!(pow2_sum(s), "{s}");
        }
    }

    #[test]
    fn heights() {
        // Open + 2 shortcuts, 3 perms: actions tab is taller.
        let h = natural_height(3, 3.0 * ROW_H, true, 1.0, MAX_W);
        assert_eq!(h, 2.0 * PAD + HEADER_H + TABS + 3.0 * ROW_H + 2.0 * ROW_SLOP + ACT_FOOTER + DIVIDER + 2.0 * BORDER);
        // 8 perms: the permissions tab sets the height for both.
        assert_eq!(natural_height(1, 8.0 * ROW_H, true, 1.0, MAX_W), 2.0 * PAD + HEADER_H + TABS + 8.0 * ROW_H + PERM_FOOTER + 2.0 * BORDER);
        assert_eq!(min_height(true, 1.0, MAX_W), 2.0 * PAD + HEADER_H + TABS + ROW_H + 2.0 * ROW_SLOP + ACT_FOOTER + DIVIDER + 2.0 * BORDER);
        // Header grows with the text so it never touches the tab pill.
        assert_eq!(header_height(1.0), HEADER_H);
        assert!(header_height(2.0) >= 2.0 * HEADER_TEXT * LINE + 2.0 * ROW_PAD);
        assert!(min_height(false, 1.0, MAX_W) < min_height(true, 1.0, MAX_W));
        assert!(natural_height(1, 0.0, false, 1.0, MAX_W) >= min_height(false, 1.0, MAX_W));
        // Edge rows keep a whole 48 dp hit: 4 dp slop at scale 1, none once rows reach 48.
        assert_eq!(action_slop(1.0), ROW_SLOP);
        assert_eq!(action_slop(4.0), 0.0);
    }

    #[test]
    fn rows_grow_with_the_font_scale() {
        // Font scale 1: every row is the 40 dp design row.
        assert_eq!(perm_row_height(1.0, true), ROW_H);
        assert_eq!(perm_row_height(1.0, false), ROW_H);
        assert_eq!(action_row_height(1.0), ROW_H);
        assert_eq!(perm_footer_height(1.0, MAX_W), PERM_FOOTER);
        assert_eq!(perm_footer_lines(1.0, MAX_W), 1);
        assert_eq!(perm_footer_lines(2.0, MAX_W), 2);
        // The footer reserves every wrapped line at any scale.
        for k in 5..=30 {
            let s = k as f32 / 10.0;
            assert!(perm_footer_height(s, MAX_W) >= perm_footer_lines(s, MAX_W) as f32 * PERM_SUB * s * LINE);
        }
        // Font scale 2: label + sub-line (2·12 + 2·10)·1.25 + 8 = 63 dp,
        // so the sub-line never draws over the next row.
        let h = perm_row_height(2.0, true);
        assert_eq!(h, (24.0 + 20.0) * LINE + 2.0 * ROW_PAD);
        assert!(h >= 2.0 * (PERM_LABEL + PERM_SUB) * LINE);
        assert!(perm_row_height(2.0, false) < h);
        // Monotonic, never below the 40 dp floor.
        let mut last = 0.0;
        for k in 5..=30 {
            let s = k as f32 / 10.0;
            let h = perm_row_height(s, true);
            assert!(h >= ROW_H && h >= last);
            last = h;
        }
        // The card holds the grown rows: 6 rows at 2.0 outgrow 6 at 1.0.
        assert!(natural_height(1, 6.0 * perm_row_height(2.0, true), true, 2.0, MAX_W) > natural_height(1, 6.0 * ROW_H, true, 1.0, MAX_W));
        // The hint footer grows with its line.
        assert!(perm_footer_height(2.0, MAX_W) >= 2.0 * PERM_SUB * LINE);
        // At 2.0 the hint wraps: the footer holds two Details lines.
        assert!(perm_footer_height(2.0, MAX_W) >= 2.0 * PERM_SUB * 2.0 * LINE);
        // A narrow card (small screen / side inset) wraps more; the footer follows.
        assert!(perm_footer_lines(2.0, 180.0) > perm_footer_lines(2.0, MAX_W));
        assert!(perm_footer_height(2.0, 180.0) > perm_footer_height(2.0, MAX_W));
        // Width never counts past MAX_W.
        assert_eq!(perm_footer_lines(1.0, 999.0), perm_footer_lines(1.0, MAX_W));
    }

    #[test]
    fn notch_clamps() {
        assert_eq!(notch_left(100.0, 16.0, 256.0), 92.0);
        assert_eq!(notch_left(0.0, 16.0, 256.0), 16.0 + NOTCH_CLEAR - NOTCH);
        assert_eq!(notch_left(1000.0, 16.0, 256.0), 16.0 + 256.0 - NOTCH_CLEAR - NOTCH);
    }

    #[test]
    fn scroll_cue_maths() {
        assert_eq!(fade_alpha(0.0, 0.0), 0.0);
        assert_eq!(fade_alpha(0.0, 100.0), FADE_MAX);
        assert_eq!(fade_alpha(100.0, 100.0), 0.0);
        assert!((fade_alpha(90.0, 100.0) - FADE_MAX * 0.5).abs() < 1e-5);
        assert_eq!(thumb(200.0, 200.0, 0.0), None);
        let (len, top) = thumb(200.0, 400.0, 0.0).unwrap();
        assert_eq!((len, top), (100.0, THUMB_TOP));
        let (len, top) = thumb(200.0, 400.0, 200.0).unwrap();
        assert_eq!(top + len, 200.0 - THUMB_TOP);
        assert_eq!(thumb(100.0, 10_000.0, 0.0).unwrap().0, THUMB_MIN);
    }

    #[test]
    fn open_motion() {
        let now = Instant::now();
        // Reduce motion shortens, never cuts: moving now, at rest within a second.
        assert!(open_progress(now, None, 0.0).1);
        assert_eq!(open_progress(now - Duration::from_secs(1), None, 0.0), (1.0, false));
        assert!(open_progress(now, Some(now), 0.0).1);
        // Long after: settled open; long-finished close.
        let past = now - Duration::from_secs(5);
        assert_eq!(open_progress(past, None, 1.0), (1.0, false));
        let (p, moving) = open_progress(past, Some(past + Duration::from_secs(1)), 1.0);
        assert_eq!((p, moving), (0.0, false));
        let s = open_style(1.04);
        assert_eq!(s.opacity, 1.0);
        assert!(s.width > 1.0 && s.slide < 0.0);
        assert_eq!(open_style(0.0).scrim, 0.0);
        assert!((open_style(1.0).scrim - SCRIM).abs() < 1e-6);
    }


    #[test]
    fn shortcut_drag_stays_while_in_card() {
        let card = Some((10.0, 100.0, 200.0, 300.0));
        assert!(shortcut_drag_in_card(card, (50.0, 150.0)));
        assert!(shortcut_drag_in_card(card, (210.0, 400.0)));
        assert!(!shortcut_drag_in_card(card, (5.0, 150.0)));
        assert!(!shortcut_drag_in_card(card, (50.0, 401.0)));
        // Unmeasured card: fall back to the slop rule.
        assert!(!shortcut_drag_in_card(None, (50.0, 150.0)));
    }
}
