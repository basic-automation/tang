//! Horizontal home pager: `[Feed] | Workspace(current) | [Recordings]`.
//!
//! Workspaces never swipe between each other (roadmap Phase 5): they switch
//! only via the workspace bar / `>ws` / HOME. A right swipe from any
//! workspace reaches the −1 Feed (Phase 7); Recordings sits only past the
//! LAST workspace in bar order (left swipe from it). Coming back lands on the
//! workspace you left.

/// One horizontal page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Feed,
    /// Index into `Layout::workspaces`.
    Workspace(usize),
    Recordings,
}

/// Horizontal swipe direction (finger movement).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swipe {
    /// Finger moves right: reveals the page on the left.
    Right,
    Left,
}

/// How a page change is animated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Drag-follow pager motion between a workspace and a side page.
    Pager,
    /// Bar-chip slide between workspaces (~250 ms); +1 = incoming from the right.
    WorkspaceSlide(i32),
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pager {
    pub page: Page,
    /// Workspace shown when returning from a side page.
    pub workspace: usize,
    pub feed_enabled: bool,
    /// Set from the app's `recordings_page_available()` (Phase 3): on for
    /// GrapheneOS, else only once readable call recordings are found.
    pub recordings_enabled: bool,
    /// Index of the last workspace in bar order (`Layout::workspace_order`);
    /// keep it current after add / reorder / delete.
    pub last_ws: usize,
}

impl Pager {
    pub fn new(default_ws: usize) -> Self {
        Pager { page: Page::Workspace(default_ws), workspace: default_ws, feed_enabled: false, recordings_enabled: false, last_ws: default_ws }
    }

    /// Pages in visual order left → right around the current workspace.
    pub fn strip(&self) -> Vec<Page> {
        let mut v = vec![];
        if self.feed_enabled {
            v.push(Page::Feed);
        }
        v.push(Page::Workspace(self.workspace));
        if self.recordings_enabled && self.workspace == self.last_ws {
            v.push(Page::Recordings);
        }
        v
    }

    /// Target of a completed swipe, if any (`None` = rubber-band).
    pub fn swipe_target(&self, s: Swipe) -> Option<Page> {
        let strip = self.strip();
        let i = strip.iter().position(|p| *p == self.page)?;
        match s {
            Swipe::Right => i.checked_sub(1).map(|j| strip[j]),
            Swipe::Left => strip.get(i + 1).copied(),
        }
    }

    pub fn swipe(&mut self, s: Swipe) -> Transition {
        match self.swipe_target(s) {
            Some(p) => {
                self.page = p;
                Transition::Pager
            }
            None => Transition::None,
        }
    }

    /// Workspace bar tap / `>ws`. `dir` from `Layout::slide_dir`. From a side
    /// page this jumps back with the pager motion.
    pub fn switch_workspace(&mut self, i: usize, dir: i32) -> Transition {
        let from_side = !matches!(self.page, Page::Workspace(_));
        let same = self.workspace == i;
        self.workspace = i;
        self.page = Page::Workspace(i);
        match (from_side, same) {
            (true, _) => Transition::Pager,
            (false, true) => Transition::None,
            (false, false) => Transition::WorkspaceSlide(dir),
        }
    }

    /// HOME: back to the default workspace from anywhere.
    pub fn home(&mut self, default_ws: usize, dir: i32) -> Transition {
        self.switch_workspace(default_ws, dir)
    }

    /// Workspace list changed (delete): keep a valid index.
    pub fn clamp(&mut self, n_workspaces: usize, default_ws: usize) {
        if self.workspace >= n_workspaces {
            self.workspace = default_ws;
            if matches!(self.page, Page::Workspace(_)) {
                self.page = Page::Workspace(default_ws);
            }
        }
        if (self.page == Page::Feed && !self.feed_enabled) || (self.page == Page::Recordings && !(self.recordings_enabled && self.workspace == self.last_ws)) {
            self.page = Page::Workspace(self.workspace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Pager {
        Pager { feed_enabled: true, recordings_enabled: true, last_ws: 2, ..Pager::new(0) }
    }

    #[test]
    fn side_pages_from_any_workspace() {
        let mut p = full();
        p.switch_workspace(2, 1);
        assert_eq!(p.strip(), [Page::Feed, Page::Workspace(2), Page::Recordings]);
        assert_eq!(p.swipe(Swipe::Left), Transition::Pager);
        assert_eq!(p.page, Page::Recordings);
        assert_eq!(p.swipe(Swipe::Left), Transition::None);
        p.swipe(Swipe::Right);
        assert_eq!(p.page, Page::Workspace(2));
        p.swipe(Swipe::Right);
        assert_eq!(p.page, Page::Feed);
    }

    #[test]
    fn recordings_only_past_last_workspace() {
        let mut p = full();
        assert_eq!(p.strip(), [Page::Feed, Page::Workspace(0)]);
        assert_eq!(p.swipe(Swipe::Left), Transition::None);
        p.switch_workspace(2, 1);
        assert_eq!(p.swipe(Swipe::Left), Transition::Pager);
        assert_eq!(p.page, Page::Recordings);
        // Reorder makes another workspace last: Recordings no longer valid here.
        p.last_ws = 1;
        p.clamp(3, 0);
        assert_eq!(p.page, Page::Workspace(2));
    }

    #[test]
    fn swipes_never_change_workspace() {
        let mut p = Pager::new(1);
        assert_eq!(p.swipe(Swipe::Left), Transition::None);
        assert_eq!(p.swipe(Swipe::Right), Transition::None);
        assert_eq!(p.page, Page::Workspace(1));
    }

    #[test]
    fn bar_switch_animations() {
        let mut p = full();
        assert_eq!(p.switch_workspace(0, 0), Transition::None);
        assert_eq!(p.switch_workspace(1, 1), Transition::WorkspaceSlide(1));
        p.swipe(Swipe::Right);
        assert_eq!(p.page, Page::Feed);
        assert_eq!(p.home(0, -1), Transition::Pager);
        assert_eq!(p.page, Page::Workspace(0));
    }

    #[test]
    fn clamp_after_delete_and_disable() {
        let mut p = full();
        p.switch_workspace(2, 1);
        p.swipe(Swipe::Left);
        p.recordings_enabled = false;
        p.clamp(2, 0);
        assert_eq!(p.page, Page::Workspace(0));
        assert_eq!(p.workspace, 0);
    }
}
