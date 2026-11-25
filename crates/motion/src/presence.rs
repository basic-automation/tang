//! Mount-until-exit: an element stays mounted while its exit plays.
//! Names follow docs/specs/motion-entrances.md (Phase, Pattern, interactive).

use crate::animator::{Animator, SpringRef};
use crate::spring::{SpringCfg, Unit};
use crate::stagger::Stagger;
use crate::tokens;
use crate::transition::{Look, Pattern};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Entering,
    Shown,
    Exiting,
    Gone,
}
/// Older name of [`Phase`].
pub type PresenceState = Phase;

/// FADE stretched so a 0 → 1 step settles in `ms` (the reduce-motion tween).
pub fn rm_spring(ms: u32) -> SpringCfg {
    let settle = crate::sampled::cached(tokens::FADE).settle;
    tokens::FADE.faster((ms as f32 / 1000.0) / settle)
}

#[derive(Clone, Copy, Debug)]
pub struct Presence {
    pub p: SpringRef<f32>,
    shown: bool,
    rm: bool,
    pub pattern: Pattern,
    /// Animator time of the last Gone -> Entering start (children stagger
    /// from it); NaN after a reversal or under reduce motion (no stagger).
    t_enter: f32,
    /// Children read [`child_progress`](Self::child_progress): keep frames
    /// coming until the stagger tail settles.
    staggered: bool,
}

impl Presence {
    /// `initially` true = mounted at rest (no entrance).
    pub fn new(a: &mut Animator, pattern: impl Into<Pattern>, initially: bool) -> Self {
        let pattern = pattern.into();
        let v = if initially { 1.0 } else { 0.0 };
        Presence { p: a.spring(v, pattern.enter_spring(), Unit::Progress), shown: initially, rm: false, pattern, t_enter: f32::NAN, staggered: false }
    }

    /// Opt in to the child stagger (24 ms, cap 8) read by `child_look`.
    pub fn staggered(mut self) -> Self {
        self.staggered = true;
        self
    }

    /// Enter (from Exiting it reverses with its velocity, no remount).
    pub fn show(&mut self, a: &mut Animator) {
        self.set(a, true, self.rm);
    }
    pub fn hide(&mut self, a: &mut Animator) {
        self.set(a, false, self.rm);
    }
    /// Target visibility; `rm` = reduce-motion path (`MotionEnv::reduced()`):
    /// α only, FADE curve, 120 ms in / 80 ms out. Never a cut.
    pub fn set(&mut self, a: &mut Animator, visible: bool, rm: bool) {
        let changed = visible != self.shown || rm != self.rm;
        self.rm = rm;
        self.shown = visible;
        if !changed && a.target(self.p) == if visible { 1.0 } else { 0.0 } {
            return;
        }
        // Stagger only on Gone -> Entering; a reversal retargets every child at once.
        let from_gone = a.get(self.p) <= 1e-3 && !a.is_moving(self.p);
        self.t_enter = if visible && !rm && from_gone {
            if self.staggered {
                a.keep_awake(Stagger::ENTER.delay(Stagger::ENTER.cap as usize) + crate::sampled::cached(self.pattern.enter_spring()).settle);
            }
            a.time()
        } else {
            f32::NAN
        };
        let cfg = match (rm, visible) {
            (true, true) => rm_spring(tokens::RM_IN_MS),
            (true, false) => rm_spring(tokens::RM_OUT_MS),
            (false, true) => self.pattern.enter_spring(),
            (false, false) => self.pattern.exit_spring(),
        };
        a.to(self.p, if visible { 1.0 } else { 0.0 }, cfg);
    }
    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn phase(&self, a: &Animator) -> Phase {
        let moving = a.is_moving(self.p);
        match (self.shown, moving) {
            (true, true) => Phase::Entering,
            (true, false) => Phase::Shown,
            (false, true) => Phase::Exiting,
            (false, false) => {
                if a.get(self.p) > 0.0 { Phase::Exiting } else { Phase::Gone }
            }
        }
    }
    /// Older name of [`phase`](Self::phase).
    pub fn state(&self, a: &Animator) -> Phase {
        self.phase(a)
    }
    /// False only once the exit has settled at 0.
    pub fn mounted(&self, a: &Animator) -> bool {
        self.phase(a) != Phase::Gone
    }
    /// Shown and at rest: callers may skip styling entirely.
    pub fn settled(&self, a: &Animator) -> bool {
        self.phase(a) == Phase::Shown
    }
    /// False from the first exit frame (taps reach what is below).
    pub fn interactive(&self, a: &Animator) -> bool {
        self.shown && self.mounted(a)
    }
    pub fn progress(&self, a: &Animator) -> f32 {
        a.get(self.p)
    }
    pub fn look(&self, a: &Animator, distance_scale: f32) -> Look {
        self.pattern.look(a.get(self.p), !self.shown, self.rm, distance_scale)
    }

    /// Progress of child `idx` under the entrance stagger (24 ms, cap 8),
    /// in closed form from the parent's start: no per-child state. Equals the
    /// parent's progress when exiting, reversed, settled or under reduce motion.
    pub fn child_progress(&self, a: &Animator, idx: usize) -> f32 {
        let p = a.get(self.p);
        if self.t_enter.is_nan() || !self.shown || idx == 0 {
            return p;
        }
        let elapsed = a.time() - self.t_enter - Stagger::ENTER.delay(idx);
        let s = crate::sampled::cached(self.pattern.enter_spring());
        let x = elapsed / s.settle;
        // Same spring, same start: the child's curve is the parent's, delayed.
        if x >= 1.0 { p } else { s.ease(x.max(0.0)) }
    }

    /// Look of child `idx` (rows of a sheet, cards of a page): the pattern's
    /// look at [`child_progress`](Self::child_progress).
    pub fn child_look(&self, a: &Animator, idx: usize, distance_scale: f32) -> Look {
        self.pattern.look(self.child_progress(a, idx), !self.shown, self.rm, distance_scale)
    }
}

/// Value crossfade (P5 / P9): at most 2 values drawn; a third retargets the
/// newest and drops the oldest.
#[derive(Clone, Debug)]
pub struct Swap<T: Clone + PartialEq> {
    cur: (T, Presence),
    old: Option<(T, Presence)>,
    /// Text: the incoming value starts only once the outgoing α < 0.05
    /// (corollary 7: text never overlaps text).
    seq: bool,
}

impl<T: Clone + PartialEq> Swap<T> {
    pub fn new(a: &mut Animator, value: T) -> Self {
        Swap { cur: (value, Presence::new(a, Pattern::Swap, true)), old: None, seq: false }
    }
    /// A sequenced swap for text (see [`sequenced`](Self::sequenced)).
    pub fn text(a: &mut Animator, value: T) -> Self {
        Swap { seq: true, ..Self::new(a, value) }
    }
    /// Call each render with the current value.
    pub fn set(&mut self, a: &mut Animator, value: T, rm: bool) {
        if value != self.cur.0 {
            // A third value while the outgoing one is still visible retargets
            // the newest in place: the visible one keeps fading (never freed
            // mid-α), the not-yet-shown / just-entering value is replaced.
            if let Some((_, op)) = self.old.as_ref() {
                if a.get(op.p) > 0.05 && (self.seq && !self.cur.1.is_shown() || a.get(self.cur.1.p) < a.get(op.p)) {
                    self.cur.0 = value;
                    return;
                }
            }
            if let Some((_, p)) = self.old.take() {
                a.free(p.p);
            }
            let mut p = Presence::new(a, Pattern::Swap, false);
            if !self.seq {
                p.set(a, true, rm);
            }
            let mut out = std::mem::replace(&mut self.cur, (value, p));
            out.1.set(a, false, rm);
            self.old = Some(out);
        }
        if let Some((_, p)) = self.old.as_ref().map(|(v, p)| (v, *p)) {
            if self.seq && !self.cur.1.is_shown() && a.get(p.p) < 0.05 {
                self.cur.1.set(a, true, rm);
            }
            if !p.mounted(a) {
                a.free(p.p);
                self.old = None;
                if !self.cur.1.is_shown() {
                    self.cur.1.set(a, true, rm);
                }
            }
        }
    }
    /// (value, look) for each drawn value, oldest first.
    pub fn items<'s>(&'s self, a: &'s Animator, distance_scale: f32) -> impl Iterator<Item = (T, Look)> + 's {
        let ds = distance_scale;
        self.old.iter().chain(core::iter::once(&self.cur)).map(move |(v, p)| (v.clone(), p.look(a, ds)))
    }

    /// Corollary 7 (text never overlaps text): the one value to draw now —
    /// the outgoing until its α reaches 0, then the incoming — with its look.
    pub fn sequenced(&self, a: &Animator, distance_scale: f32) -> (&T, Look) {
        if let Some((v, p)) = &self.old {
            let l = p.look(a, distance_scale);
            if l.alpha > 0.02 {
                return (v, l);
            }
        }
        (&self.cur.0, self.cur.1.look(a, distance_scale))
    }
    pub fn moving(&self, a: &Animator) -> bool {
        self.old.is_some() || !self.cur.1.settled(a)
    }
    pub fn value(&self) -> &T {
        &self.cur.0
    }
}
