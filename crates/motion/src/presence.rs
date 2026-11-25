//! Mount-until-exit: an element stays mounted while its exit plays.

use crate::animator::{Animator, SpringRef};
use crate::spring::Unit;
use crate::transition::{Look, Transition};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceState {
    Entering,
    Present,
    Exiting,
    Gone,
}

#[derive(Clone, Copy, Debug)]
pub struct Presence {
    pub p: SpringRef<f32>,
    shown: bool,
    pub transition: Transition,
}

impl Presence {
    /// `initially` true = mounted at rest (no entrance).
    pub fn new(a: &mut Animator, t: Transition, initially: bool) -> Self {
        let v = if initially { 1.0 } else { 0.0 };
        Presence { p: a.spring(v, t.spring(), Unit::Progress), shown: initially, transition: t }
    }

    /// Enter (from Exiting it reverses with its velocity, no remount).
    pub fn show(&mut self, a: &mut Animator) {
        self.shown = true;
        a.to(self.p, 1.0, self.transition.spring());
    }
    pub fn hide(&mut self, a: &mut Animator) {
        self.shown = false;
        a.to(self.p, 0.0, self.transition.exit_spring());
    }
    pub fn set(&mut self, a: &mut Animator, on: bool) {
        if on != self.shown {
            if on { self.show(a) } else { self.hide(a) }
        }
    }
    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn state(&self, a: &Animator) -> PresenceState {
        let moving = a.is_moving(self.p);
        match (self.shown, moving) {
            (true, true) => PresenceState::Entering,
            (true, false) => PresenceState::Present,
            (false, true) => PresenceState::Exiting,
            (false, false) => {
                if a.get(self.p) > 0.0 { PresenceState::Exiting } else { PresenceState::Gone }
            }
        }
    }
    /// False only once the exit has settled at 0.
    pub fn mounted(&self, a: &Animator) -> bool {
        self.state(a) != PresenceState::Gone
    }
    pub fn progress(&self, a: &Animator) -> f32 {
        a.get(self.p)
    }
    pub fn look(&self, a: &Animator, distance_scale: f32) -> Look {
        self.transition.look(a.get(self.p), distance_scale)
    }
}
