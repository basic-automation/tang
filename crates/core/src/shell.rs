//! Home-screen overlay state and the HOME press contract (roadmap Phase 4):
//! on a new HOME intent, in order: (1) close popup, folder card, drawer, feed;
//! (2) clear the query; (3) switch to the default workspace; (4) hide the
//! keyboard, unless Search-first is on, then show it with the Frequent row.
//! HOME while already in that state is a no-op.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shell {
    pub popup_open: bool,
    pub folder_open: bool,
    pub drawer_open: bool,
    pub feed_open: bool,
    pub query: String,
    pub workspace: usize,
    pub keyboard_shown: bool,
    /// Search-first (Phase 5): Back hid the keyboard; stays hidden until the
    /// next visit (resume), HOME presses don't bring it back.
    pub search_first_dismissed: bool,
}

/// What a HOME press changed, for animation / logging. Empty = no-op.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HomeEffects {
    pub closed_overlays: bool,
    pub cleared_query: bool,
    /// `Some(from)` when the workspace switched (animate from `from`).
    pub switched_from: Option<usize>,
    pub keyboard: Option<bool>,
}

impl HomeEffects {
    pub fn is_noop(&self) -> bool {
        *self == HomeEffects::default()
    }
}

impl Shell {
    pub fn on_home(&mut self, default_workspace: usize, search_first: bool) -> HomeEffects {
        let mut fx = HomeEffects::default();
        if self.popup_open || self.folder_open || self.drawer_open || self.feed_open {
            self.popup_open = false;
            self.folder_open = false;
            self.drawer_open = false;
            self.feed_open = false;
            fx.closed_overlays = true;
        }
        if !self.query.is_empty() {
            self.query.clear();
            fx.cleared_query = true;
        }
        if self.workspace != default_workspace {
            fx.switched_from = Some(self.workspace);
            self.workspace = default_workspace;
        }
        let want = search_first && !self.search_first_dismissed;
        if self.keyboard_shown != want {
            self.keyboard_shown = want;
            fx.keyboard = Some(want);
        }
        fx
    }

    /// A new visit (Activity resumed from another app / screen on): with
    /// Search-first on, open the keyboard and Frequent row again.
    pub fn on_resume(&mut self, search_first: bool) -> Option<bool> {
        self.search_first_dismissed = false;
        (search_first && !self.keyboard_shown).then(|| {
            self.keyboard_shown = true;
            true
        })
    }

    /// Back with the keyboard up and nothing else open: hide it. Under
    /// Search-first this lasts for the rest of the visit.
    pub fn on_back_keyboard(&mut self, search_first: bool) {
        self.keyboard_shown = false;
        if search_first {
            self.search_first_dismissed = true;
        }
    }

    /// Search-first hides the dock while its keyboard + Frequent row show.
    pub fn dock_hidden(&self, search_first: bool) -> bool {
        search_first && self.keyboard_shown && self.query.is_empty()
    }
}

/// What the welcome-back gate sees on resume (motion-polish item 2).
#[derive(Debug, Clone, Copy, Default)]
pub struct WelcomeFacts {
    /// Time since the launch, if Tang launched an app (CLOCK_MONOTONIC).
    pub since_launch: Option<std::time::Duration>,
    pub screen_off_since_launch: bool,
    pub touch_down: bool,
    pub drawer_open: bool,
    pub query_empty: bool,
    pub popup_open: bool,
    pub folder_open: bool,
    pub edit_mode: bool,
    /// Search-first keyboard: explicitly allowed (the pill rides its row).
    pub keyboard_shown: bool,
}

/// Welcome back plays only after a real visit (1 s – 10 min) to an app Tang
/// launched, with home quiet: no touch, overlay, query or edit mode.
pub fn welcome_ok(f: &WelcomeFacts) -> bool {
    use std::time::Duration;
    let Some(t) = f.since_launch else { return false };
    (Duration::from_secs(1)..=Duration::from_secs(600)).contains(&t)
        && !f.screen_off_since_launch
        && !f.touch_down
        && !f.drawer_open
        && f.query_empty
        && !f.popup_open
        && !f.folder_open
        && !f.edit_mode
}

/// Launcher3 snackbar timeout before a removal is committed.
pub const UNDO_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(4000);

/// Whether the Undo window of a removal shown at `shown` has run out:
/// [`UNDO_TIMEOUT`] after the later of `shown` and the last touch, and
/// never while a finger is down (a tap on Undo can't lose to the timer).
pub fn undo_expired(shown: std::time::Instant, touched: Option<std::time::Instant>, touching: bool, now: std::time::Instant) -> bool {
    let from = touched.map_or(shown, |t| t.max(shown));
    !touching && now.saturating_duration_since(from) >= UNDO_TIMEOUT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step1_closes_every_overlay() {
        let mut s = Shell { popup_open: true, folder_open: true, drawer_open: true, feed_open: true, ..Default::default() };
        assert!(s.on_home(0, false).closed_overlays);
        assert!(!s.popup_open && !s.folder_open && !s.drawer_open && !s.feed_open);
    }

    #[test]
    fn step2_clears_query() {
        let mut s = Shell { query: "sig".into(), ..Default::default() };
        assert!(s.on_home(0, false).cleared_query);
        assert!(s.query.is_empty());
    }

    #[test]
    fn step3_switches_to_default_workspace() {
        let mut s = Shell { workspace: 2, ..Default::default() };
        assert_eq!(s.on_home(0, false).switched_from, Some(2));
        assert_eq!(s.workspace, 0);
    }

    #[test]
    fn step4_keyboard_follows_search_first() {
        let mut s = Shell { keyboard_shown: true, ..Default::default() };
        assert_eq!(s.on_home(0, false).keyboard, Some(false));
        assert_eq!(s.on_home(0, true).keyboard, Some(true));
        assert!(s.keyboard_shown);
    }

    #[test]
    fn search_first_back_lasts_for_the_visit() {
        let mut s = Shell::default();
        assert_eq!(s.on_resume(true), Some(true));
        assert!(s.dock_hidden(true));
        s.on_back_keyboard(true);
        assert!(!s.keyboard_shown && !s.dock_hidden(true));
        // HOME during the same visit does not reopen it.
        assert_eq!(s.on_home(0, true).keyboard, None);
        assert!(!s.keyboard_shown);
        // Next visit does.
        assert_eq!(s.on_resume(true), Some(true));
        assert_eq!(s.on_resume(false), None);
    }

    #[test]
    fn home_in_home_state_is_noop() {
        let mut s = Shell::default();
        assert!(s.on_home(0, false).is_noop());
        let mut s = Shell { keyboard_shown: true, ..Default::default() };
        assert!(s.on_home(0, true).is_noop());
    }

    #[test]
    fn welcome_gate() {
        use std::time::Duration;
        let ok = WelcomeFacts { since_launch: Some(Duration::from_millis(1100)), query_empty: true, ..Default::default() };
        assert!(welcome_ok(&ok));
        assert!(!welcome_ok(&WelcomeFacts { since_launch: Some(Duration::from_millis(900)), ..ok }));
        assert!(!welcome_ok(&WelcomeFacts { since_launch: Some(Duration::from_secs(601)), ..ok }));
        assert!(!welcome_ok(&WelcomeFacts { screen_off_since_launch: true, ..ok }));
        assert!(!welcome_ok(&WelcomeFacts { touch_down: true, ..ok }));
        assert!(!welcome_ok(&WelcomeFacts { drawer_open: true, ..ok }));
        assert!(!welcome_ok(&WelcomeFacts { query_empty: false, ..ok }));
        assert!(!welcome_ok(&WelcomeFacts { since_launch: None, ..ok }));
        assert!(welcome_ok(&WelcomeFacts { keyboard_shown: true, ..ok }));
    }

    #[test]
    fn undo_window_runs_from_the_last_touch_and_never_under_a_finger() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        // Untouched: Launcher3's 4 s from shown.
        assert!(!undo_expired(t0, None, false, t0 + UNDO_TIMEOUT - ms(1)));
        assert!(undo_expired(t0, None, false, t0 + UNDO_TIMEOUT));
        // A touch at 3.5 s restarts the countdown from it.
        let touched = Some(t0 + ms(3500));
        assert!(!undo_expired(t0, touched, false, t0 + UNDO_TIMEOUT + ms(100)));
        assert!(undo_expired(t0, touched, false, t0 + ms(3500) + UNDO_TIMEOUT));
        // A finger down holds it open however long.
        assert!(!undo_expired(t0, None, true, t0 + UNDO_TIMEOUT * 10));
        // A touch older than the removal doesn't shorten its window.
        assert!(!undo_expired(t0 + ms(1000), Some(t0), false, t0 + UNDO_TIMEOUT));
    }
}
