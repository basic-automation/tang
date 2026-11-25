//! Results motion (Phase 3.7 N): card rise / sink, row pop-in, re-rank slide
//! and best-hit settle, as plain state over [`Instant`]s (no elements, no
//! window), so it is unit-tested with scripted key lists and fake instants.
//!
//! Every moment reuses an existing spring as a timed curve
//! (`sampled_easing(spring, 0.001)`, like [`crate::icon`]'s appear), so the
//! results move with the same personality as the pill and the icons.
//! Durations stretch by Android's animator duration scale; scale 0 (or reduce
//! motion) puts everything at rest at once.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{sampled_easing, SpringConfig};

use crate::icon::motion::{HOLD_SPRING, RISE, STAGGER_MS};
use crate::pill::motion::FOCUS_SPRING;

/// Card offset below its rest place when hidden (it rises from behind the pill).
pub const CARD_DROP: f32 = 8.0;
/// Pop-in stagger is capped at this many rows.
pub const STAGGER_CAP: usize = 8;
/// Re-rank slide spring (ζ ≈ 0.63, ~250 ms, a little overshoot).
pub const SLIDE_SPRING: (f32, f32, f32) = (500.0, 28.0, 1.0);
/// Key changes closer than this never slide (fast typing).
pub const FAST_EDIT: Duration = Duration::from_millis(100);
/// Moves farther than this many rows just appear.
pub const MAX_SLIDE_ROWS: usize = 6;
/// The card sinks this long after a launch (once the icon's press landed).
pub const LAUNCH_SINK_DELAY: Duration = Duration::from_millis(120);

fn curve(cfg: (f32, f32, f32)) -> (Duration, impl Fn(f32) -> f32) {
    sampled_easing(SpringConfig::new(cfg.0, cfg.1, cfg.2), 0.001)
}

/// A row's stable identity (app id or setting id).
pub type RowKey = String;

#[derive(Clone, Debug)]
struct RowState {
    first_seen: Instant,
    /// Stagger slot (0 = best hit), capped.
    slot: usize,
    /// Drawn position, top to bottom.
    index: usize,
    slide: Option<(f32, Instant)>,
    settle: Option<Instant>,
}

/// How to draw one row right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowMotion {
    /// Downward offset of the pop-in rise (dp).
    pub rise: f32,
    pub opacity: f32,
    /// Re-rank slide offset (dp, positive = below its place).
    pub dy: f32,
    /// Pass to the row icon's `IconMotion::settle_at`.
    pub settle_at: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct ResultsMotion {
    rows: HashMap<RowKey, RowState>,
    card_target: bool,
    card_since: Instant,
    card_from: f32,
    last_edit: Option<Instant>,
    prev_best: Option<RowKey>,
    keys: Vec<RowKey>,
    /// The last non-empty list, drawn while the card sinks.
    kept: Vec<RowKey>,
    sink_at: Option<Instant>,
    /// Sunk after a launch while the list stayed; cleared by the next list.
    sunk: bool,
    scale: f32,
}

impl Default for ResultsMotion {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl ResultsMotion {
    pub fn new(now: Instant) -> Self {
        Self {
            rows: HashMap::new(),
            card_target: false,
            card_since: now,
            card_from: 0.0,
            last_edit: None,
            prev_best: None,
            keys: vec![],
            kept: vec![],
            sink_at: None,
            sunk: false,
            scale: 1.0,
        }
    }

    fn k(&self, since: Instant, dur: Duration, now: Instant) -> f32 {
        if self.scale <= 0.0 {
            return 1.0;
        }
        let d = dur.as_secs_f32() * self.scale;
        if now < since {
            return -(since - now).as_secs_f32() / d;
        }
        (now - since).as_secs_f32() / d
    }

    /// Card value 0 (hidden) … 1 (shown) at `now`.
    fn card_v(&self, now: Instant) -> f32 {
        let target = if self.card_target { 1.0 } else { 0.0 };
        let (dur, ease) = curve(FOCUS_SPRING);
        let k = self.k(self.card_since, dur, now);
        if k >= 1.0 {
            return target;
        }
        let e = if k <= 0.0 { 0.0 } else { ease(k) };
        self.card_from + (target - self.card_from) * e
    }

    /// A launch at `at`: the card sinks [`LAUNCH_SINK_DELAY`] later.
    pub fn launched(&mut self, at: Instant) {
        self.sink_at = Some(at + LAUNCH_SINK_DELAY);
    }

    fn slide_offset(&self, slide: Option<(f32, Instant)>, now: Instant) -> f32 {
        let Some((dy, at)) = slide else { return 0.0 };
        let (dur, ease) = curve(SLIDE_SPRING);
        let k = self.k(at, dur, now);
        if k >= 1.0 {
            0.0
        } else if k <= 0.0 {
            dy
        } else {
            dy * (1.0 - ease(k))
        }
    }

    /// Update from the current hit keys (best hit last, as drawn), once per render.
    pub fn update(&mut self, keys: &[RowKey], row_h: f32, now: Instant, scale: f32) {
        self.scale = if scale.is_finite() { scale.max(0.0) } else { 1.0 };
        let reduce = self.scale == 0.0;

        // Card target: shown while there are hits, hidden when empty or once
        // a launch's sink time arrives (one-shot; a new list shows it again).
        let changed = keys != self.keys.as_slice();
        if changed {
            self.sunk = false;
        }
        if self.sink_at.is_some_and(|at| now >= at) {
            self.sink_at = None;
            self.sunk = !keys.is_empty() && !changed;
        }
        let target = !keys.is_empty() && !self.sunk;
        if target != self.card_target {
            self.card_from = self.card_v(now);
            self.card_target = target;
            self.card_since = match self.sink_at {
                Some(at) if !target && at > now => at,
                _ => now,
            };
        }

        if keys == self.keys.as_slice() {
            return;
        }
        let fast = self.last_edit.is_some_and(|at| now.saturating_duration_since(at) < FAST_EDIT);
        self.last_edit = Some(now);
        let was_empty = self.keys.is_empty();
        let n = keys.len();
        let mut rows = HashMap::with_capacity(n);
        for (pos, key) in keys.iter().enumerate() {
            let slot = (n - 1 - pos).min(STAGGER_CAP);
            let st = match self.rows.remove(key) {
                Some(mut st) => {
                    if st.index != pos && !reduce {
                        let jump = st.index.abs_diff(pos);
                        if fast || jump > MAX_SLIDE_ROWS {
                            st.slide = None;
                        } else {
                            // Restart from where it is drawn now (no snap).
                            let from = self.slide_offset(st.slide, now) + (st.index as f32 - pos as f32) * row_h;
                            st.slide = Some((from, now));
                        }
                    }
                    st.index = pos;
                    st
                }
                None => RowState { first_seen: now, slot, index: pos, slide: None, settle: None },
            };
            rows.insert(key.clone(), st);
        }
        // Best-hit settle (not on the very first list: the card rise says "here").
        let best = keys.last().cloned();
        if !was_empty && !reduce && best.is_some() && best != self.prev_best {
            if let Some(st) = best.as_ref().and_then(|b| rows.get_mut(b)) {
                st.settle = Some(now);
            }
        }
        self.prev_best = best;
        self.rows = rows;
        self.keys = keys.to_vec();
        if !keys.is_empty() {
            self.kept = keys.to_vec();
        }
    }

    /// The keys to draw: the current list, or the last non-empty one while
    /// the card is still sinking (opacity ≥ 0.01).
    pub fn drawn_keys(&self, now: Instant) -> &[RowKey] {
        if self.keys.is_empty() && self.card(now).1 >= 0.01 {
            &self.kept
        } else {
            &self.keys
        }
    }

    /// Card `(offset dp downward, opacity)`.
    pub fn card(&self, now: Instant) -> (f32, f32) {
        let v = self.card_v(now);
        (CARD_DROP * (1.0 - v), v.clamp(0.0, 1.0))
    }

    /// A row's motion; rows no longer listed (drawn while sinking) are at rest.
    pub fn row(&self, key: &str, now: Instant) -> RowMotion {
        let Some(st) = self.rows.get(key) else { return RowMotion { opacity: 1.0, ..Default::default() } };
        let (dur, ease) = curve(HOLD_SPRING);
        let appear_at = st.first_seen + Duration::from_millis(STAGGER_MS * st.slot as u64).mul_f32(self.scale.max(0.0));
        let k = self.k(appear_at, dur, now);
        let e = if k >= 1.0 { 1.0 } else if k <= 0.0 { 0.0 } else { ease(k) };
        RowMotion {
            rise: RISE * (1.0 - e),
            opacity: e.clamp(0.0, 1.0),
            dy: self.slide_offset(st.slide, now),
            settle_at: if self.scale == 0.0 { None } else { st.settle },
        }
    }

    /// Whether anything is mid-motion (request the next frame).
    pub fn moving(&self, now: Instant) -> bool {
        if self.scale == 0.0 {
            return false;
        }
        let (cd, _) = curve(FOCUS_SPRING);
        if self.k(self.card_since, cd, now) < 1.0 {
            return true;
        }
        let (rd, _) = curve(HOLD_SPRING);
        let (sd, _) = curve(SLIDE_SPRING);
        self.rows.values().any(|st| {
            let appear_at = st.first_seen + Duration::from_millis(STAGGER_MS * st.slot as u64).mul_f32(self.scale);
            self.k(appear_at, rd, now) < 1.0 || st.slide.is_some_and(|(_, at)| self.k(at, sd, now) < 1.0)
        }) || self.sink_at.is_some_and(|at| at > now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(v: &[&str]) -> Vec<RowKey> {
        v.iter().map(|s| s.to_string()).collect()
    }
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    const H: f32 = 40.0;

    #[test]
    fn pop_in_staggers_from_the_best_hit() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["c", "b", "a"]), H, t0, 1.0);
        // Best hit (last) starts first; others wait 24 ms per slot.
        assert_eq!(m.row("a", t0).opacity, 0.0);
        assert!(m.row("a", t0 + ms(10)).opacity > 0.0);
        assert_eq!(m.row("b", t0 + ms(10)).opacity, 0.0);
        assert!(m.row("b", t0 + ms(30)).opacity > 0.0);
        assert_eq!(m.row("c", t0 + ms(40)).opacity, 0.0);
        let rest = m.row("c", t0 + ms(2000));
        assert_eq!((rest.rise, rest.opacity), (0.0, 1.0));
    }

    #[test]
    fn stagger_is_capped() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        let ks: Vec<RowKey> = (0..12).map(|i| format!("k{i}")).collect();
        m.update(&ks, H, t0, 1.0);
        // k0 is 11 slots from the best, capped at 8 → starts at 192 ms.
        assert_eq!(m.row("k0", t0 + ms(190)).opacity, 0.0);
        assert!(m.row("k0", t0 + ms(200)).opacity > 0.0);
    }

    #[test]
    fn staying_rows_never_replay() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["b", "a"]), H, t0, 1.0);
        let t1 = t0 + ms(2000);
        m.update(&keys(&["c", "b", "a"]), H, t1, 1.0);
        assert_eq!(m.row("a", t1).opacity, 1.0);
        assert_eq!(m.row("b", t1).opacity, 1.0);
        assert_eq!(m.row("c", t1).opacity, 0.0);
        // Leave and come back: new again.
        m.update(&keys(&["a"]), H, t1 + ms(500), 1.0);
        let t2 = t1 + ms(1000);
        m.update(&keys(&["b", "a"]), H, t2, 1.0);
        assert_eq!(m.row("b", t2).opacity, 0.0);
    }

    #[test]
    fn swap_slides_by_the_row_distance() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["b", "a"]), H, t0, 1.0);
        let t1 = t0 + ms(1000);
        m.update(&keys(&["a", "b"]), H, t1, 1.0);
        // a was at 1 (lower), now 0: starts 40 dp below its place.
        assert_eq!(m.row("a", t1).dy, H);
        assert_eq!(m.row("b", t1).dy, -H);
        assert_eq!(m.row("a", t1 + ms(2000)).dy, 0.0);
        assert!(m.moving(t1 + ms(50)));
    }

    #[test]
    fn fast_typing_does_not_slide() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["b", "a"]), H, t0, 1.0);
        m.update(&keys(&["a", "b"]), H, t0 + ms(50), 1.0);
        assert_eq!(m.row("a", t0 + ms(50)).dy, 0.0);
    }

    #[test]
    fn far_moves_do_not_slide() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        let a: Vec<RowKey> = (0..9).map(|i| format!("k{i}")).collect();
        m.update(&a, H, t0, 1.0);
        let mut b = a.clone();
        let k0 = b.remove(0);
        b.push(k0);
        let t1 = t0 + ms(1000);
        m.update(&b, H, t1, 1.0);
        assert_eq!(m.row("k0", t1).dy, 0.0); // moved 8 rows
        assert_eq!(m.row("k1", t1).dy, H); // moved 1 row up
    }

    #[test]
    fn best_hit_change_settles_but_not_the_first_list() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["b", "a"]), H, t0, 1.0);
        assert_eq!(m.row("a", t0).settle_at, None);
        let t1 = t0 + ms(1000);
        m.update(&keys(&["a", "b"]), H, t1, 1.0);
        assert_eq!(m.row("b", t1).settle_at, Some(t1));
        assert_eq!(m.row("a", t1).settle_at, None);
    }

    #[test]
    fn card_rises_and_sinks_from_its_current_value() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        assert_eq!(m.card(t0), (CARD_DROP, 0.0));
        m.update(&keys(&["a"]), H, t0, 1.0);
        assert_eq!(m.card(t0 + ms(2000)), (0.0, 1.0));
        let (_, mid) = m.card(t0 + ms(30));
        assert!(mid > 0.0 && mid < 1.0);
        // Sink mid-rise: starts from the drawn value, not from 1.
        m.update(&keys(&[]), H, t0 + ms(30), 1.0);
        let (_, v) = m.card(t0 + ms(30));
        assert!((v - mid).abs() < 1e-4);
        // Last rows kept while it fades.
        assert_eq!(m.drawn_keys(t0 + ms(30)), keys(&["a"]).as_slice());
        assert!(m.drawn_keys(t0 + ms(3000)).is_empty());
    }

    #[test]
    fn launch_sinks_after_120_ms() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["a"]), H, t0, 1.0);
        let t1 = t0 + ms(2000);
        m.launched(t1);
        m.update(&keys(&[]), H, t1, 1.0);
        assert_eq!(m.card(t1 + ms(100)).1, 1.0);
        assert!(m.card(t1 + ms(200)).1 < 1.0);
        assert_eq!(m.card(t1 + ms(3000)).1, 0.0);
        // The next list shows the card again.
        let t2 = t1 + ms(4000);
        m.update(&keys(&["b"]), H, t2, 1.0);
        assert_eq!(m.card(t2 + ms(2000)).1, 1.0);
    }

    #[test]
    fn launch_sinks_even_if_the_list_stays_until_it_changes() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["a"]), H, t0, 1.0);
        m.launched(t0 + ms(1000));
        m.update(&keys(&["a"]), H, t0 + ms(1200), 1.0);
        assert_eq!(m.card(t0 + ms(4000)).1, 0.0);
        m.update(&keys(&["a"]), H, t0 + ms(4000), 1.0);
        assert_eq!(m.card(t0 + ms(6000)).1, 0.0);
        m.update(&keys(&["b", "a"]), H, t0 + ms(6000), 1.0);
        assert_eq!(m.card(t0 + ms(9000)).1, 1.0);
    }

    #[test]
    fn scale_zero_is_at_rest() {
        let t0 = Instant::now();
        let mut m = ResultsMotion::new(t0);
        m.update(&keys(&["b", "a"]), H, t0, 0.0);
        assert_eq!(m.card(t0), (0.0, 1.0));
        assert_eq!(m.row("b", t0), RowMotion { rise: 0.0, opacity: 1.0, dy: 0.0, settle_at: None });
        m.update(&keys(&["a", "b"]), H, t0 + ms(1000), 0.0);
        assert_eq!(m.row("a", t0 + ms(1000)).dy, 0.0);
        assert!(!m.moving(t0));
        m.update(&keys(&[]), H, t0 + ms(2000), 0.0);
        assert_eq!(m.card(t0 + ms(2000)).1, 0.0);
    }

    #[test]
    fn scale_two_takes_twice_as_long() {
        let (dur, _) = curve(HOLD_SPRING);
        let t0 = Instant::now();
        let mut a = ResultsMotion::new(t0);
        let mut b = ResultsMotion::new(t0);
        a.update(&keys(&["x"]), H, t0, 1.0);
        b.update(&keys(&["x"]), H, t0, 2.0);
        let half = t0 + dur / 2;
        assert!((a.row("x", half).opacity - b.row("x", t0 + dur).opacity).abs() < 1e-4);
        assert_eq!(a.row("x", t0 + dur).opacity, 1.0);
        assert_ne!(b.row("x", t0 + dur).rise, 0.0);
    }
}
