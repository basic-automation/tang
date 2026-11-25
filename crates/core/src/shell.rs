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
}
