//! Home pager, Pixel-style: each workspace is a PAGE SET, an ordered list of
//! pages swiped horizontally. Pages are icon grids or special pre-made pages
//! (Feed, Recordings, Radar) that can sit in any slot, any number of times.
//! Workspaces switch only via the workspace bar / `>ws` / HOME; swipes move
//! between pages of the current workspace.

/// Page kind as stored in `layout.toml` (`kind = "grid" | "feed" | "recordings" | "radar" | "models"`).
/// Unknown kinds from newer Tang versions are kept and skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageKind {
    Grid,
    Feed,
    Recordings,
    /// Live weather radar (Phase 16): merged sources, themed, animated.
    Radar,
    /// The AI models running on the phone: live, models, history.
    Models,
    Unknown(String),
}

impl PageKind {
    pub fn parse(s: &str) -> Self {
        match s {
            "grid" => Self::Grid,
            "feed" => Self::Feed,
            "recordings" => Self::Recordings,
            "radar" => Self::Radar,
            "models" => Self::Models,
            o => Self::Unknown(o.into()),
        }
    }
    pub fn as_str(&self) -> &str {
        match self {
            Self::Grid => "grid",
            Self::Feed => "feed",
            Self::Recordings => "recordings",
            Self::Radar => "radar",
            Self::Models => "models",
            Self::Unknown(s) => s,
        }
    }
}

/// Which special pages can be shown on this device right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Availability {
    pub feed: bool,
    /// App's `recordings_page_available()` (Phase 3): GrapheneOS, or readable
    /// call recordings found.
    pub recordings: bool,
}

impl Availability {
    pub fn shows(&self, k: &PageKind) -> bool {
        match k {
            PageKind::Grid => true,
            PageKind::Feed => self.feed,
            PageKind::Recordings => self.recordings,
            PageKind::Radar => true,
            PageKind::Models => true,
            PageKind::Unknown(_) => false,
        }
    }
}

/// Pages of a new workspace (user decision): Feed | Grid, landing on the grid.
pub const NEW_WORKSPACE_PAGES: [PageKind; 2] = [PageKind::Feed, PageKind::Grid];

/// Horizontal swipe direction (finger movement).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swipe {
    /// Finger moves right: reveals the page on the left.
    Right,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Drag-follow pager motion to a neighbouring page.
    Pager,
    /// Bar-chip slide between workspaces (~250 ms); +1 = incoming from the right.
    WorkspaceSlide(i32),
    None,
}

/// Pager state: current workspace and page id within it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pager {
    pub workspace: usize,
    /// Page id in the current workspace.
    pub page: String,
}

/// Visible pages (ids) of a page list, in order, after availability gating.
/// Hidden pages keep their slot in config; they're just skipped.
pub fn visible(pages: &[(String, PageKind)], av: Availability) -> Vec<&str> {
    pages.iter().filter(|(_, k)| av.shows(k)).map(|(id, _)| id.as_str()).collect()
}

/// The page HOME lands on: `home_page` if it is visible, else the first
/// grid, else the first visible page.
pub fn landing(pages: &[(String, PageKind)], home_page: usize, av: Availability) -> Option<&str> {
    pages
        .get(home_page)
        .filter(|(_, k)| av.shows(k))
        .or_else(|| pages.iter().find(|(_, k)| *k == PageKind::Grid))
        .or_else(|| pages.iter().find(|(_, k)| av.shows(k)))
        .map(|(id, _)| id.as_str())
}

impl Pager {
    pub fn new(workspace: usize, page: impl Into<String>) -> Self {
        Pager { workspace, page: page.into() }
    }

    /// Target page of a completed swipe in the current workspace
    /// (`None` = rubber-band at either end).
    pub fn swipe_target<'a>(&self, pages: &'a [(String, PageKind)], av: Availability, s: Swipe) -> Option<&'a str> {
        let vis = visible(pages, av);
        let i = vis.iter().position(|p| *p == self.page)?;
        match s {
            Swipe::Right => i.checked_sub(1).map(|j| vis[j]),
            Swipe::Left => vis.get(i + 1).copied(),
        }
    }

    pub fn swipe(&mut self, pages: &[(String, PageKind)], av: Availability, s: Swipe) -> Transition {
        match self.swipe_target(pages, av, s) {
            Some(p) => {
                self.page = p.to_string();
                Transition::Pager
            }
            None => Transition::None,
        }
    }

    /// Bar tap / `>ws` / HOME: go to workspace `ws`, landing on its home page.
    /// `dir` from `Layout::slide_dir`. Same workspace → back to its home page
    /// with the pager motion (Pixel's HOME on another page).
    pub fn switch_workspace(&mut self, ws: usize, pages: &[(String, PageKind)], home_page: usize, av: Availability, dir: i32) -> Transition {
        let Some(land) = landing(pages, home_page, av) else { return Transition::None };
        let same_ws = ws == self.workspace;
        let same_page = self.page == land;
        self.workspace = ws;
        self.page = land.to_string();
        match (same_ws, same_page) {
            (true, true) => Transition::None,
            (true, false) => Transition::Pager,
            (false, _) => Transition::WorkspaceSlide(dir),
        }
    }

    /// Page list or availability changed: stay on the page if still visible,
    /// else go to the nearest visible page before it, else the landing page.
    pub fn clamp(&mut self, pages: &[(String, PageKind)], home_page: usize, av: Availability) {
        let vis = visible(pages, av);
        if vis.contains(&self.page.as_str()) {
            return;
        }
        let before = pages.iter().position(|(id, _)| *id == self.page).and_then(|i| pages[..i].iter().rev().find(|(_, k)| av.shows(k)));
        if let Some(id) = before.map(|(id, _)| id.as_str()).or_else(|| landing(pages, home_page, av)) {
            self.page = id.to_string();
        }
    }

    /// Indicator: (index of current page, number of visible pages).
    pub fn dots(&self, pages: &[(String, PageKind)], av: Availability) -> (usize, usize) {
        let vis = visible(pages, av);
        (vis.iter().position(|p| *p == self.page).unwrap_or(0), vis.len())
    }
}

/// Hold a dragged icon over a workspace chip this long to switch to it.
pub const CHIP_HOVER_MS: u64 = 400;

/// Drag across workspaces: tracks which bar chip the dragged icon is over.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChipHover {
    chip: Option<usize>,
    since: u64,
    fired: bool,
}

impl ChipHover {
    /// Feed every drag move. `chip` = workspace index under the finger
    /// (`None` off the bar), `current` = workspace shown. Returns
    /// `Some(ws)` once per hover when the switch should happen (play
    /// `CLOCK_TICK`, slide to `ws`, then the drop lands on that page).
    pub fn update(&mut self, chip: Option<usize>, current: usize, now_ms: u64) -> Option<usize> {
        if chip != self.chip {
            *self = ChipHover { chip, since: now_ms, fired: false };
        }
        let c = self.chip?;
        if c == current || self.fired || now_ms.saturating_sub(self.since) < CHIP_HOVER_MS {
            return None;
        }
        self.fired = true;
        Some(c)
    }

    /// Chip to draw highlighted (the one being hovered, not the current one).
    pub fn highlighted(&self, current: usize) -> Option<usize> {
        self.chip.filter(|&c| c != current)
    }
}

/// What a released page pan does (motion-polish item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Settle onto the neighbour.
    Commit,
    /// Slide back to the page it started on.
    Cancel,
    /// No page that way: rubber-band back.
    Edge,
}

/// Release decision, in this order: no neighbour → Edge; a fling past
/// `fling` (px/s) commits when it points toward the neighbour; else commit
/// past 40 %. `progress` is the un-rubber-banded fraction of a page dragged;
/// `v_toward` the release velocity in px/s, positive toward the neighbour.
pub fn decide(progress: f32, v_toward: f32, fling: f32, has_target: bool) -> Outcome {
    if !has_target {
        return Outcome::Edge;
    }
    if v_toward.abs() > fling {
        return if v_toward > 0.0 { Outcome::Commit } else { Outcome::Cancel };
    }
    if progress > 0.4 { Outcome::Commit } else { Outcome::Cancel }
}

/// Longest a released pan's fling momentum is swallowed without its Ended.
pub const MOMENTUM_CAP: std::time::Duration = std::time::Duration::from_secs(3);

/// Whether a scroll event is fling momentum of a horizontal pan that ended
/// `since_end` ago, and so must not move the page. Momentum carries no
/// `Started` and runs until its own Ended (a new touch stops it with a
/// `Started`). It is swallowed for its whole run, not only until the page
/// settles: the platform fling coasts for seconds, far longer than a
/// landing, and a tail let through starts a fresh pan that drags the page
/// (a late rubber-band pull at an edge page such as the feed).
pub fn swallow_momentum(started: bool, pan_live: bool, since_end: Option<std::time::Duration>) -> bool {
    !started && !pan_live && since_end.is_some_and(|t| t < MOMENTUM_CAP)
}

/// Wallpaper parallax (Launcher3): the `(x, step)` for
/// `WallpaperManager.setWallpaperOffsets` / `setWallpaperOffsetSteps`.
/// `pos` is the scroll position in pages (0 = first visible page; may be
/// fractional mid-swipe and overshoot at the edges, which is clamped). One
/// page centres (0.5, step 0). RTL mirrors: the first page is the right edge.
/// Every page, Feed included, is a slot: Tang has no −1 overlay, so the
/// wallpaper keeps moving into a Feed page (which paints a solid background).
pub fn wallpaper_offset(pos: f32, pages: usize, rtl: bool) -> (f32, f32) {
    if pages <= 1 {
        return (0.5, 0.0);
    }
    let last = (pages - 1) as f32;
    let x = (pos / last).clamp(0.0, 1.0);
    (if rtl { 1.0 - x } else { x }, 1.0 / last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn momentum_swallowed_after_settle() {
        use std::time::Duration;
        // Landed long ago (well past 300 ms): the fling tail still never moves the page.
        assert!(swallow_momentum(false, false, Some(Duration::from_millis(900))));
        assert!(swallow_momentum(false, false, Some(Duration::from_millis(2900))));
        // A new touch, a live pan, no ended pan, or past the cap: not momentum.
        assert!(!swallow_momentum(true, false, Some(Duration::from_millis(900))));
        assert!(!swallow_momentum(false, true, Some(Duration::from_millis(900))));
        assert!(!swallow_momentum(false, false, None));
        assert!(!swallow_momentum(false, false, Some(MOMENTUM_CAP)));
    }

    const ALL: Availability = Availability { feed: true, recordings: true };

    fn set(kinds: &[&str]) -> Vec<(String, PageKind)> {
        kinds.iter().enumerate().map(|(i, k)| (format!("{k}-{i}"), PageKind::parse(k))).collect()
    }

    #[test]
    fn swipe_within_workspace() {
        let pages = set(&["feed", "grid", "grid", "recordings"]);
        let mut p = Pager::new(0, "grid-1");
        assert_eq!(p.swipe(&pages, ALL, Swipe::Left), Transition::Pager);
        assert_eq!(p.page, "grid-2");
        p.swipe(&pages, ALL, Swipe::Left);
        assert_eq!(p.page, "recordings-3");
        assert_eq!(p.swipe(&pages, ALL, Swipe::Left), Transition::None);
        assert_eq!(p.dots(&pages, ALL), (3, 4));
    }

    #[test]
    fn special_pages_anywhere_and_repeated() {
        let pages = set(&["grid", "feed", "grid", "feed", "recordings", "recordings"]);
        let mut p = Pager::new(0, "grid-0");
        for want in ["feed-1", "grid-2", "feed-3", "recordings-4", "recordings-5"] {
            p.swipe(&pages, ALL, Swipe::Left);
            assert_eq!(p.page, want);
        }
    }

    #[test]
    fn unavailable_pages_are_skipped_not_removed() {
        let pages = set(&["recordings", "grid", "future-thing", "feed"]);
        let av = Availability { feed: true, recordings: false };
        assert_eq!(visible(&pages, av), ["grid-1", "feed-3"]);
        let mut p = Pager::new(0, "grid-1");
        assert_eq!(p.swipe(&pages, av, Swipe::Right), Transition::None);
        p.swipe(&pages, av, Swipe::Left);
        assert_eq!(p.page, "feed-3");
        assert_eq!(pages.len(), 4);
    }

    #[test]
    fn workspace_switch_lands_on_home_page() {
        let a = set(&["feed", "grid"]);
        let mut p = Pager::new(0, "feed-0");
        assert_eq!(p.switch_workspace(0, &a, 1, ALL, 0), Transition::Pager);
        assert_eq!(p.page, "grid-1");
        assert_eq!(p.switch_workspace(0, &a, 1, ALL, 0), Transition::None);
        let b = set(&["grid", "recordings"]);
        assert_eq!(p.switch_workspace(1, &b, 0, ALL, 1), Transition::WorkspaceSlide(1));
        assert_eq!((p.workspace, p.page.as_str()), (1, "grid-0"));
    }

    #[test]
    fn landing_falls_back_when_home_page_hidden() {
        let pages = set(&["recordings", "grid"]);
        let av = Availability { feed: true, recordings: false };
        assert_eq!(landing(&pages, 0, av), Some("grid-1"));
    }

    #[test]
    fn clamp_moves_to_previous_visible() {
        let pages = set(&["grid", "feed", "recordings"]);
        let mut p = Pager::new(0, "recordings-2");
        p.clamp(&pages, 0, Availability { feed: true, recordings: false });
        assert_eq!(p.page, "feed-1");
        let fewer = set(&["grid"]);
        p.clamp(&fewer, 0, ALL);
        assert_eq!(p.page, "grid-0");
    }

    #[test]
    fn chip_hover_switches_once_after_400ms() {
        let mut h = ChipHover::default();
        assert_eq!(h.update(Some(2), 0, 1000), None);
        assert_eq!(h.highlighted(0), Some(2));
        assert_eq!(h.update(Some(2), 0, 1399), None);
        assert_eq!(h.update(Some(2), 0, 1400), Some(2));
        assert_eq!(h.update(Some(2), 2, 2000), None);
        // Leaving resets; the current workspace's chip never fires.
        h.update(None, 2, 2100);
        assert_eq!(h.update(Some(2), 2, 2100), None);
        assert_eq!(h.update(Some(2), 2, 3000), None);
        assert_eq!(h.update(Some(1), 2, 3000), None);
        assert_eq!(h.update(Some(1), 2, 3400), Some(1));
    }

    #[test]
    fn kind_round_trips() {
        for k in ["grid", "feed", "recordings", "widgets"] {
            assert_eq!(PageKind::parse(k).as_str(), k);
        }
        assert_eq!(NEW_WORKSPACE_PAGES, [PageKind::Feed, PageKind::Grid]);
    }

    #[test]
    fn release_decision_order() {
        assert_eq!(decide(0.39, 0.0, 50.0, true), Outcome::Cancel);
        assert_eq!(decide(0.41, 0.0, 50.0, true), Outcome::Commit);
        assert_eq!(decide(0.05, 60.0, 50.0, true), Outcome::Commit);
        assert_eq!(decide(0.6, -60.0, 50.0, true), Outcome::Cancel);
        for (p, v) in [(0.0, 0.0), (0.9, 900.0), (0.2, -900.0)] {
            assert_eq!(decide(p, v, 50.0, false), Outcome::Edge);
        }
    }

    #[test]
    fn wallpaper_offset_spans_the_pages() {
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        // 1 page: centred, no steps.
        assert_eq!(wallpaper_offset(0.0, 1, false), (0.5, 0.0));
        assert_eq!(wallpaper_offset(0.0, 0, false), (0.5, 0.0));
        // 2 pages: ends, mid-swipe halfway.
        assert!(near(wallpaper_offset(0.0, 2, false), (0.0, 1.0)));
        assert!(near(wallpaper_offset(1.0, 2, false), (1.0, 1.0)));
        assert!(near(wallpaper_offset(0.5, 2, false), (0.5, 1.0)));
        // 3 pages: home in the middle is the centre.
        assert!(near(wallpaper_offset(1.0, 3, false), (0.5, 0.5)));
        assert!(near(wallpaper_offset(1.25, 3, false), (0.625, 0.5)));
        // 5 pages: quarter steps; edge overshoot (rubber band) clamps.
        assert!(near(wallpaper_offset(3.0, 5, false), (0.75, 0.25)));
        assert!(near(wallpaper_offset(-0.3, 5, false), (0.0, 0.25)));
        assert!(near(wallpaper_offset(4.4, 5, false), (1.0, 0.25)));
        // RTL mirrors.
        assert!(near(wallpaper_offset(0.0, 3, true), (1.0, 0.5)));
        assert!(near(wallpaper_offset(2.0, 3, true), (0.0, 0.5)));
        assert!(near(wallpaper_offset(1.0, 5, true), (0.75, 0.25)));
    }

    /// How far a curated wallpaper can travel: scaled to fill the screen's
    /// height, the overflow past the screen width (what the offsets move).
    #[test]
    fn every_curated_wallpaper_overflows_a_10a() {
        let travel = |iw: f32, ih: f32, sw: f32, sh: f32| (iw * sh / ih - sw).max(0.0);
        // Pixel 10a 1080×2424. The shipped assets (android/assets/bundles):
        // Tang plate 1440×2160 → ~1616 px wide, ~536 px to glide.
        let plate = travel(1440.0, 2160.0, 1080.0, 2424.0);
        assert!((plate - 536.0).abs() < 2.0, "{plate}");
        // Stone / Wood / Steel 950×1266, Craft 965×1287 (≈0.75) → ~738 px.
        for (w, h) in [(950.0, 1266.0), (965.0, 1287.0)] {
            assert!(travel(w, h, 1080.0, 2424.0) > 700.0);
        }
        // An exact screen-shaped image does not move.
        assert_eq!(travel(1080.0, 2424.0, 1080.0, 2424.0), 0.0);
    }
}
