//! Phase 4 home layout: `layout.toml`, grid / dock density math, reflow and
//! drop rules. Pure data, no Android: every rule in the roadmap's "Pixel shell"
//! section that can be decided without a screen lives (and is tested) here.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{self, Error};
use crate::{AppId, Config};

/// Current `layout.toml` schema. A file with a higher number loads read-only.
/// 3 = the dock keeps positions (`[[dock.cell]]`, Launcher3 hotseat cellX);
/// 2 = workspaces hold ordered pages (grid / feed / recordings); 1 had one grid.
pub const SCHEMA: u32 = 3;

pub const MIN_COLUMNS: u32 = 4;
pub const MIN_DOCK_ICONS: u32 = 3;
pub const DOCK_ROWS: std::ops::RangeInclusive<u32> = 1..=3;
pub const DEFAULT_DOCK_ICONS: u32 = 5;
pub const DEFAULT_COLUMNS: u32 = 5;

/// Something that occupies a home cell or dock slot.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Item {
    App(AppId),
    /// Folder id (see [`Folder`]).
    Folder(String),
    /// A pinned app shortcut (LauncherApps), launched by id.
    Shortcut(PinnedShortcut),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PinnedShortcut {
    pub app: AppId,
    pub id: String,
    pub label: String,
}

impl From<&str> for Item {
    fn from(s: &str) -> Self {
        Item::App(s.into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pos {
    pub row: u32,
    pub col: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub row: u32,
    pub col: u32,
    #[serde(flatten)]
    pub item: Item,
}

impl Cell {
    pub fn pos(&self) -> Pos {
        Pos { row: self.row, col: self.col }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceLayout {
    pub id: String,
    pub name: String,
    pub order: u32,
    #[serde(default)]
    pub default: bool,
    /// Theme bundle name, or `"default"`.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Schema 1 kept the one grid's pins here; loading moves them into the
    /// grid page "home". Never written (schema 2 keeps cells on pages).
    #[serde(default, skip_serializing)]
    pub cells: Vec<Cell>,
    /// Ordered pages (swipeable). Ids are unique per workspace; kinds repeat.
    #[serde(default, rename = "page")]
    pub pages: Vec<Page>,
    /// Index into `pages` HOME lands on.
    #[serde(default)]
    pub home_page: u32,
    /// This workspace's dock (a grid row on every page of it, Launcher3).
    /// Each workspace has its own; a new one starts empty.
    #[serde(default)]
    pub dock: Dock,
}

/// Page kinds. Stored as text so a kind from a newer Tang round-trips.
pub const PAGE_GRID: &str = "grid";
pub const PAGE_FEED: &str = "feed";
pub const PAGE_RECORDINGS: &str = "recordings";

/// One swipeable page of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Unique within its workspace ("home", "feed-1", "grid-2"…).
    pub id: String,
    /// `grid`, `feed`, `recordings`, or a kind this version doesn't know
    /// (kept, and skipped by the pager).
    pub kind: String,
    /// Pins of a grid page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<Cell>,
    /// Added by the user (Edit pages) and never held anything yet: the
    /// after-drag empty-page cleanup leaves it alone. Cleared once a pin
    /// lands on it (then Launcher3's rule applies).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
}

impl Page {
    pub fn grid(id: &str) -> Self {
        Page { id: id.into(), kind: PAGE_GRID.into(), cells: vec![], fresh: false }
    }
    pub fn is_grid(&self) -> bool {
        self.kind == PAGE_GRID
    }
}

impl WorkspaceLayout {
    /// A new workspace: [feed, grid], landing on the grid.
    pub fn new(id: &str, name: &str, order: u32) -> Self {
        WorkspaceLayout {
            id: id.into(),
            name: name.into(),
            order,
            default: false,
            theme: default_theme(),
            cells: vec![],
            pages: vec![Page { id: "feed-1".into(), kind: PAGE_FEED.into(), cells: vec![], fresh: false }, Page::grid("grid-1")],
            home_page: 1,
            dock: Dock::default(),
        }
    }

    /// Schema 1 → 2: the one grid becomes page "home".
    fn upgrade(&mut self) {
        if self.pages.is_empty() {
            self.pages.push(Page { id: "home".into(), kind: PAGE_GRID.into(), cells: std::mem::take(&mut self.cells), fresh: false });
            self.home_page = 0;
        }
    }

    /// Index of the grid page HOME shows (the home page if it is a grid, else the first grid).
    pub fn home_grid(&self) -> Option<usize> {
        let h = self.home_page as usize;
        if self.pages.get(h).is_some_and(Page::is_grid) {
            return Some(h);
        }
        self.pages.iter().position(Page::is_grid)
    }

    /// Next grid page index from `from` in direction `dir` (±1), skipping
    /// other kinds. None at the end.
    pub fn next_grid(&self, from: usize, dir: i32) -> Option<usize> {
        let mut i = from as i32 + dir;
        while i >= 0 && (i as usize) < self.pages.len() {
            if self.pages[i as usize].is_grid() {
                return Some(i as usize);
            }
            i += dir;
        }
        None
    }

    /// Append an empty grid page after `after`; returns its index.
    pub fn insert_grid_after(&mut self, after: usize) -> usize {
        let id = self.new_page_id("grid");
        let at = (after + 1).min(self.pages.len());
        self.pages.insert(at, Page::grid(&id));
        if self.home_page as usize >= at {
            self.home_page += 1;
        }
        at
    }

    /// Drop the listed grid pages (ones a drag opened) if they ended up
    /// empty — never the home page, `keep`, or a page holding widgets; pages
    /// the user added (e.g. in edit mode) are never listed, so never pruned.
    /// Returns `keep`'s new index.
    pub fn prune_pages(&mut self, candidates: &[String], keep: usize, has_widgets: impl Fn(&str) -> bool) -> usize {
        let home_id = self.pages.get(self.home_page as usize).map(|p| p.id.clone());
        let keep_id = self.pages.get(keep).map(|p| p.id.clone());
        for p in &mut self.pages {
            if !p.cells.is_empty() {
                p.fresh = false;
            }
        }
        self.pages.retain(|p| {
            !(candidates.contains(&p.id)
                && p.is_grid()
                && p.cells.is_empty()
                && !p.fresh
                && Some(&p.id) != home_id.as_ref()
                && Some(&p.id) != keep_id.as_ref()
                && !has_widgets(&p.id))
        });
        if let Some(h) = home_id.and_then(|h| self.pages.iter().position(|p| p.id == h)) {
            self.home_page = h as u32;
        }
        keep_id.and_then(|k| self.pages.iter().position(|p| p.id == k)).unwrap_or(0)
    }

    /// Launcher3 `stripEmptyScreens` after a drag: every grid page holding no
    /// pins and no widgets goes, except the first grid page, the home page
    /// and `keep` (the page on screen). Returns `keep`'s new index.
    pub fn strip_empty_pages(&mut self, keep: usize, has_widgets: impl Fn(&str) -> bool) -> usize {
        let first = self.pages.iter().position(Page::is_grid).map(|i| self.pages[i].id.clone());
        let candidates: Vec<String> = self.pages.iter().filter(|p| Some(&p.id) != first.as_ref()).map(|p| p.id.clone()).collect();
        self.prune_pages(&candidates, keep, has_widgets)
    }

    /// A fresh page id with this prefix ("grid-3").
    pub fn new_page_id(&self, prefix: &str) -> String {
        (1..).map(|n| format!("{prefix}-{n}")).find(|id| !self.pages.iter().any(|p| &p.id == id)).unwrap()
    }
}

fn default_theme() -> String {
    "default".into()
}

/// The dock is just a small app grid (Launcher3 `Hotseat` is a one-row
/// `CellLayout`): every item keeps its slot, removing one leaves a hole,
/// and a drop lands in the exact slot under the finger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "DockFile", into = "DockFile")]
pub struct Dock {
    pub icons_per_row: u32,
    pub rows: u32,
    /// Slot `i` (reading order: row 0 = bottom, next to the pill, left→right,
    /// then row 1…); `None` = empty. Never longer than the items need: the
    /// capacity is `icons_per_row × rows`.
    pub slots: Vec<Option<Item>>,
}

/// One occupied dock slot on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockCell {
    pub slot: u32,
    #[serde(flatten)]
    pub item: Item,
}

/// `[dock]` on disk: schema 3 writes `cell`s; schema ≤ 2 had a packed
/// `slots` list, read as slots 0..n.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct DockFile {
    icons_per_row: u32,
    rows: u32,
    #[serde(default, skip_serializing)]
    slots: Vec<Item>,
    #[serde(default, rename = "cell", skip_serializing_if = "Vec::is_empty")]
    cells: Vec<DockCell>,
}

impl From<DockFile> for Dock {
    fn from(f: DockFile) -> Self {
        let mut d = Dock { icons_per_row: f.icons_per_row, rows: f.rows, slots: f.slots.into_iter().map(Some).collect() };
        for c in f.cells {
            d.put(c.slot as usize, c.item);
        }
        d
    }
}

impl From<Dock> for DockFile {
    fn from(d: Dock) -> Self {
        let cells = d.slots.into_iter().enumerate().filter_map(|(i, s)| s.map(|item| DockCell { slot: i as u32, item })).collect();
        DockFile { icons_per_row: d.icons_per_row, rows: d.rows, slots: vec![], cells }
    }
}

impl Default for Dock {
    fn default() -> Self {
        Dock { icons_per_row: DEFAULT_DOCK_ICONS, rows: 1, slots: vec![] }
    }
}

impl Dock {
    pub fn capacity(&self) -> usize {
        (self.icons_per_row * self.rows) as usize
    }
    /// Occupied slots.
    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn has_room(&self) -> bool {
        self.first_free().is_some()
    }
    /// First empty slot in reading order.
    pub fn first_free(&self) -> Option<usize> {
        (0..self.capacity()).find(|&i| self.get(i).is_none())
    }
    pub fn get(&self, i: usize) -> Option<&Item> {
        self.slots.get(i).and_then(Option::as_ref)
    }
    /// Every item, in slot order.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.slots.iter().flatten()
    }
    pub fn items_mut(&mut self) -> impl Iterator<Item = &mut Item> {
        self.slots.iter_mut().flatten()
    }
    pub fn contains(&self, it: &Item) -> bool {
        self.items().any(|x| x == it)
    }
    pub fn position(&self, it: &Item) -> Option<usize> {
        self.slots.iter().position(|s| s.as_ref() == Some(it))
    }
    /// Put `item` in slot `i` (growing the list), returning what was there.
    pub fn put(&mut self, i: usize, item: Item) -> Option<Item> {
        if self.slots.len() <= i {
            self.slots.resize(i + 1, None);
        }
        self.slots[i].replace(item)
    }
    /// Empty slot `i`; the others keep their places (Launcher3: a gap stays).
    pub fn take(&mut self, i: usize) -> Option<Item> {
        let it = self.slots.get_mut(i).and_then(Option::take);
        self.trim();
        it
    }
    /// Empty every slot holding `it`.
    pub fn remove_item(&mut self, it: &Item) {
        for s in self.slots.iter_mut().filter(|s| s.as_ref() == Some(it)) {
            *s = None;
        }
        self.trim();
    }
    /// Drop trailing empty slots (storage only; positions are unchanged).
    fn trim(&mut self) {
        while self.slots.last().is_some_and(Option::is_none) {
            self.slots.pop();
        }
    }
    /// Occupied slots as 1×1 grid cells (`cols` = icons per row).
    pub fn as_cells(&self) -> Vec<Cell> {
        let cols = self.icons_per_row.max(1);
        self.slots.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|it| Cell { row: i as u32 / cols, col: i as u32 % cols, item: it.clone() })).collect()
    }
    /// Replace the contents from grid cells (inverse of [`Dock::as_cells`]).
    pub fn set_cells(&mut self, cells: Vec<Cell>) {
        let cols = self.icons_per_row.max(1);
        self.slots.clear();
        for c in cells {
            self.put((c.row * cols + c.col) as usize, c.item);
        }
        self.trim();
    }
    /// Slot index ↔ grid position.
    pub fn pos_of(&self, i: usize) -> Pos {
        let cols = self.icons_per_row.max(1);
        Pos { row: i as u32 / cols, col: i as u32 % cols }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub apps: Vec<AppId>,
}

impl Folder {
    /// Add `app` at ring index `at` (clamped; the end when `None`), as
    /// Launcher3 does for an app dropped into an open folder: it lands in
    /// the slot under the finger and later apps shift one along. An app
    /// already inside just moves there.
    pub fn insert_app(&mut self, app: AppId, at: Option<usize>) {
        self.apps.retain(|a| *a != app);
        let i = at.unwrap_or(self.apps.len()).min(self.apps.len());
        self.apps.insert(i, app);
    }
}

/// An Android app widget hosted on home (AppWidgetHost id), stacked in the
/// top region under the wordmark, full grid width, `rows` grid rows tall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedWidget {
    pub id: i32,
    /// Flattened ComponentName of the provider.
    pub provider: String,
    pub rows: u8,
    /// Smallest height the provider asks for, in rows (its minHeight).
    #[serde(default = "one")]
    pub min_rows: u8,
    /// Placed in the home grid at this cell (data coordinates, like pins);
    /// `None` = stacked full width in the top region (older layouts).
    #[serde(default)]
    pub at: Option<Pos>,
    /// Column span when placed (0 = all columns).
    #[serde(default)]
    pub cols: u8,
    /// Grid page it lives on (id in the default workspace); "home" for older files.
    #[serde(default = "home_page_id")]
    pub page: String,
    /// Workspace id it lives in; `None` = the default workspace (older files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ws: Option<String>,
    /// Provider limits in cells (Launcher3 `initSpans`); 0 = unknown (older
    /// files: min 1, max the grid).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_cols: u8,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_cols: u8,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_rows: u8,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// Provider size data as Android reports it (dp; 0 = unset).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProviderSize {
    pub min_w: u32,
    pub min_h: u32,
    pub min_resize_w: u32,
    pub min_resize_h: u32,
    pub max_resize_w: u32,
    pub max_resize_h: u32,
    pub target_cols: u32,
    pub target_rows: u32,
    /// `AppWidgetProviderInfo.resizeMode` (1 = horizontal, 2 = vertical).
    pub resize_mode: u32,
}

/// A widget's spans in cells: (cols, rows) each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spans {
    pub min: (u32, u32),
    pub def: (u32, u32),
    pub max: (u32, u32),
    /// Resize handles per axis (horizontal, vertical).
    pub handles: (bool, bool),
}

/// Launcher3 `LauncherAppWidgetProviderInfo#initSpans` for one grid:
/// default from minWidth/Height (or the target cells when within
/// [min, max]), minimum from minResize, maximum from maxResize, all capped
/// to the grid; handles per `AppWidgetResizeFrame` (mode allows the axis,
/// min < grid, max > 1, min < max).
pub fn spans(p: &ProviderSize, cols: u32, rows: u32, cell_w: f32, cell_h: f32) -> Spans {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let n = |dp: u32, cell: f32| ((dp as f32 / cell.max(1.0)).ceil() as u32).max(1);
    let axis = |min: u32, min_r: u32, max_r: u32, target: u32, cell: f32, count: u32, flag: bool| {
        let span = n(min, cell);
        let min_span = if min_r > 0 { n(min_r, cell) } else { span };
        let max_span = if max_r > 0 && max_r >= min { n(max_r, cell).min(count) } else { count };
        let mut def = span;
        if target > 0 && target >= min_span && target <= max_span {
            def = target;
        }
        let def = def.min(count);
        // An axis the provider won't resize is locked at its default
        // (stored min = max, so `limits()` keeps it handle-less too).
        let (min, max) = if flag { (min_span.min(def).max(1), max_span.max(def)) } else { (def, def) };
        (min, def, max, flag && min < count && max > 1 && min < max)
    };
    let h = axis(p.min_w, p.min_resize_w, p.max_resize_w, p.target_cols, cell_w, cols, p.resize_mode & 1 != 0);
    let v = axis(p.min_h, p.min_resize_h, p.max_resize_h, p.target_rows, cell_h, rows, p.resize_mode & 2 != 0);
    Spans { min: (h.0, v.0), def: (h.1, v.1), max: (h.2, v.2), handles: (h.3, v.3) }
}

/// Spans for a Tang-drawn widget (`TANG_WIDGETS` limits), same shape.
pub fn tang_spans(provider: &str, cols: u32) -> Option<Spans> {
    let t = TANG_WIDGETS.iter().find(|t| t.0 == provider)?;
    let cols = cols.max(1);
    let def = ((t.2 as u32).min(cols), t.3 as u32);
    let min = ((t.4 as u32).min(def.0).max(1), 1);
    let max = (cols, (t.5 as u32).max(def.1));
    Some(Spans { min, def, max, handles: (min.0 < max.0, min.1 < max.1) })
}

impl HostedWidget {
    /// Resize / drop limits in cells: stored provider limits, else the old
    /// defaults (min 1 col / `min_rows`, max the grid).
    pub fn limits(&self, cols: u32, rows: u32) -> Spans {
        if let Some(s) = tang_spans(&self.provider, cols) {
            return s;
        }
        let def = self.span(cols);
        let min = ((self.min_cols as u32).max(1).min(def.0), (self.min_rows as u32).max(1).min(def.1));
        let max = (
            if self.max_cols == 0 { cols } else { (self.max_cols as u32).min(cols) }.max(def.0),
            if self.max_rows == 0 { rows } else { (self.max_rows as u32).min(rows) }.max(def.1),
        );
        Spans { min, def, max, handles: (min.0 < max.0, min.1 < max.1) }
    }
}

/// Tang-drawn widgets (Phase 5): provider ids. They live in `Layout.widgets`
/// like Android widgets, with a negative id (no AppWidgetHost behind them).
pub const TANG_WORDMARK: &str = "tang:wordmark";
pub const TANG_WORKSPACES: &str = "tang:workspaces";
pub const TANG_LOWDOWN: &str = "tang:lowdown";
/// Pre-rename provider id of [`TANG_LOWDOWN`] (migration alias: saved
/// layouts still carry it; [`Layout::load`] rewrites it).
const TANG_LOWDOWN_OLD: &str = "tang:glance";

/// (provider, label, default cols, default rows, min cols, max rows).
pub const TANG_WIDGETS: [(&str, &str, u8, u8, u8, u8); 3] = [
    (TANG_WORDMARK, "Tang wordmark", 4, 1, 2, 3),
    (TANG_WORKSPACES, "Workspaces", 4, 1, 2, 1),
    (TANG_LOWDOWN, "The Lowdown", 4, 1, 2, 2),
];

impl HostedWidget {
    /// Drawn by Tang itself (not an AppWidgetHost view).
    pub fn is_tang(&self) -> bool {
        self.id < 0 || self.provider.starts_with("tang:")
    }
}

impl Layout {
    /// Android widget ids bound to Tang's host that this layout no longer
    /// references (restored backup, removal saved while the app was dead):
    /// they'd stay bound forever. Never `pending` (mid-bind / configure),
    /// never anything for a read-only layout (it may come from a newer Tang).
    pub fn leaked_widget_ids(&self, bound: &[i32], pending: Option<i32>) -> Vec<i32> {
        if self.read_only {
            return vec![];
        }
        bound.iter().copied().filter(|&id| id >= 0 && Some(id) != pending && !self.widgets.iter().any(|w| w.id == id)).collect()
    }

    /// Next free id for a Tang-drawn widget (-1, -2, …).
    pub fn next_tang_id(&self) -> i32 {
        self.widgets.iter().map(|w| w.id).filter(|&i| i < 0).min().unwrap_or(0) - 1
    }
}

fn home_page_id() -> String {
    "home".into()
}

/// Default folder name: the category every app shares, else "The Gang".
pub fn default_folder_name(categories: &[Option<String>]) -> String {
    let first = categories.first().cloned().flatten();
    match first {
        Some(c) if !c.is_empty() && categories.iter().all(|x| x.as_deref() == Some(c.as_str())) => {
            let mut ch = c.chars();
            ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
        }
        _ => "The Gang".into(),
    }
}

/// Marker item for grid cells covered by a placed widget (never saved).
pub const WIDGET_BLOCK: &str = "\u{0}widget";

impl HostedWidget {
    /// Cells this widget covers in a `grid_cols`-wide grid (placed only).
    pub fn covered(&self, grid_cols: u32) -> Vec<Pos> {
        let Some(at) = self.at else { return vec![] };
        let w = if self.cols == 0 { grid_cols } else { (self.cols as u32).min(grid_cols) };
        (at.row..at.row + self.rows as u32)
            .flat_map(|r| (at.col..(at.col + w).min(grid_cols)).map(move |c| Pos { row: r, col: c }))
            .collect()
    }

    pub fn span(&self, grid_cols: u32) -> (u32, u32) {
        let w = if self.cols == 0 { grid_cols } else { (self.cols as u32).min(grid_cols) };
        (w, self.rows as u32)
    }
}

/// Home cells plus marker cells for placed widgets, for the placement
/// helpers (`first_free`, `nearest_free`, `drop_item`, `fill_shift`).
pub fn with_widget_blocks(cells: &[Cell], widgets: &[HostedWidget], cols: u32, skip: Option<i32>) -> Vec<Cell> {
    let mut v = cells.to_vec();
    for w in widgets.iter().filter(|w| Some(w.id) != skip) {
        for p in w.covered(cols) {
            v.push(Cell { row: p.row, col: p.col, item: Item::Folder(WIDGET_BLOCK.into()) });
        }
    }
    v
}

/// Drop the widget marker cells again.
pub fn strip_widget_blocks(cells: &mut Vec<Cell>) {
    cells.retain(|c| c.item != Item::Folder(WIDGET_BLOCK.into()));
}

/// Top-left of the first `w`×`h` free area in reading order (data rows < `rows`).
pub fn find_span(occupied: &[Cell], cols: u32, rows: u32, w: u32, h: u32) -> Option<Pos> {
    let used: BTreeSet<Pos> = occupied.iter().map(Cell::pos).collect();
    if w > cols || h > rows {
        return None;
    }
    (0..=rows - h).flat_map(|r| (0..=cols - w).map(move |c| Pos { row: r, col: c })).find(|p| {
        (p.row..p.row + h).all(|r| (p.col..p.col + w).all(|c| !used.contains(&Pos { row: r, col: c })))
    })
}

/// Is a `w`×`h` area at `at` free (bounds included)?
pub fn span_free(occupied: &[Cell], cols: u32, rows: u32, at: Pos, w: u32, h: u32) -> bool {
    if at.col + w > cols || at.row + h > rows {
        return false;
    }
    let used: BTreeSet<Pos> = occupied.iter().map(Cell::pos).collect();
    (at.row..at.row + h).all(|r| (at.col..at.col + w).all(|c| !used.contains(&Pos { row: r, col: c })))
}

/// Seat a `w`×`h` widget at `at`, pushing the icons under its footprint
/// aside (Pixel-style): each displaced icon, in reading order, moves to the
/// free cell nearest where it was, outside the footprint. `blocks` are the
/// cells other widgets cover (they never move). Returns the new icon cells,
/// or `None` when the footprint is out of bounds, overlaps a widget, or the
/// page can't fit the displaced icons.
pub fn push_aside(cells: &[Cell], blocks: &[Pos], cols: u32, rows: u32, at: Pos, w: u32, h: u32) -> Option<Vec<Cell>> {
    if w == 0 || h == 0 || at.col + w > cols || at.row + h > rows {
        return None;
    }
    let inside = |p: Pos| p.row >= at.row && p.row < at.row + h && p.col >= at.col && p.col < at.col + w;
    if blocks.iter().any(|p| inside(*p)) {
        return None;
    }
    let (mut moved, mut kept): (Vec<Cell>, Vec<Cell>) = cells.iter().cloned().partition(|c| inside(c.pos()));
    if moved.is_empty() {
        return Some(kept);
    }
    moved.sort_by_key(|c| (c.row, c.col));
    // Occupancy for the search: kept icons, widget blocks and the footprint.
    let mut occ: Vec<Cell> = kept.clone();
    let mark = |p: Pos| Cell { row: p.row, col: p.col, item: Item::Folder(WIDGET_BLOCK.into()) };
    occ.extend(blocks.iter().copied().map(mark));
    for r in at.row..at.row + h {
        for c in at.col..at.col + w {
            occ.push(mark(Pos { row: r, col: c }));
        }
    }
    for c in moved {
        let p = nearest_free(&occ, cols, rows, c.pos())?;
        occ.push(mark(p));
        kept.push(Cell { row: p.row, col: p.col, item: c.item });
    }
    Some(kept)
}

/// Top-left of the `w`×`h` free area (in bounds) nearest `to` (squared
/// distance, reading order breaks ties).
pub fn nearest_span(occupied: &[Cell], cols: u32, rows: u32, w: u32, h: u32, to: Pos) -> Option<Pos> {
    if w == 0 || h == 0 || w > cols || h > rows {
        return None;
    }
    let used: BTreeSet<Pos> = occupied.iter().map(Cell::pos).collect();
    (0..=rows - h)
        .flat_map(|r| (0..=cols - w).map(move |c| Pos { row: r, col: c }))
        .filter(|p| (p.row..p.row + h).all(|r| (p.col..p.col + w).all(|c| !used.contains(&Pos { row: r, col: c }))))
        .min_by_key(|p| {
            let dr = p.row as i64 - to.row as i64;
            let dc = p.col as i64 - to.col as i64;
            (dr * dr + dc * dc, p.row, p.col)
        })
}

/// Cost of one icon pushed aside, in squared cells of distance.
const PUSH_COST: i64 = 2;

/// Top-left of the `w`×`h` span free of `widgets` nearest `to`, where each
/// icon under it adds [`PUSH_COST`] (Launcher3 prefers staying near the old
/// spot and reordering a few icons over jumping far to an empty area). A
/// span is only taken when the page keeps a free cell for every icon it
/// pushes. Reading order breaks ties.
pub fn reorder_span(widgets: &[Cell], icons: &[Cell], cols: u32, rows: u32, w: u32, h: u32, to: Pos) -> Option<Pos> {
    if w == 0 || h == 0 || w > cols || h > rows {
        return None;
    }
    // Only cells inside the grid count (out-of-bounds pins and blocks
    // neither take nor free a cell here).
    let inside = |p: &Pos| p.row < rows && p.col < cols;
    let used: BTreeSet<Pos> = widgets.iter().map(Cell::pos).filter(inside).collect();
    let icon_at: BTreeSet<Pos> = icons.iter().map(Cell::pos).filter(|p| inside(p) && !used.contains(p)).collect();
    let free_total = (cols * rows) as i64 - used.len() as i64 - icon_at.len() as i64;
    (0..=rows - h)
        .flat_map(|r| (0..=cols - w).map(move |c| Pos { row: r, col: c }))
        .filter_map(|p| {
            let span = (p.row..p.row + h).flat_map(|r| (p.col..p.col + w).map(move |c| Pos { row: r, col: c }));
            let mut pushed = 0i64;
            for q in span {
                if used.contains(&q) {
                    return None;
                }
                pushed += icon_at.contains(&q) as i64;
            }
            // Free cells left after the span: the empty cells it doesn't take.
            let empty_taken = (w * h) as i64 - pushed;
            (free_total - empty_taken >= pushed).then(|| {
                let dr = p.row as i64 - to.row as i64;
                let dc = p.col as i64 - to.col as i64;
                ((dr * dr + dc * dc + PUSH_COST * pushed, p.row, p.col), p)
            })
        })
        .min_by_key(|(k, _)| *k)
        .map(|(_, p)| p)
}

/// Re-seat the placed widgets of ONE grid page for a `cols × rows` grid
/// (column count or rows changed), like Launcher3's grid migration: each
/// widget, in reading order, keeps as much width as fits (never under its
/// minimum) and is pulled in from the right and bottom edges so it stays
/// fully on the grid. If that spot overlaps a widget already seated, it
/// takes the widget-free span nearest its old spot, each icon it would push
/// costing a little distance ([`reorder_span`]; pushed icons then move via
/// [`fit_around`]). Widgets never overlap each other and
/// never run past the bottom row. `icons` are the page's pins.
/// Returns the ids that found no room on this page (left untouched: the
/// caller moves them to a new page).
pub fn reseat_page(widgets: &mut [HostedWidget], icons: &[Cell], cols: u32, rows: u32) -> Vec<i32> {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let mut order: Vec<usize> = (0..widgets.len()).filter(|&i| widgets[i].at.is_some()).collect();
    order.sort_by_key(|&i| {
        let a = widgets[i].at.unwrap();
        (a.row, a.col)
    });
    let mark = |p: Pos| Cell { row: p.row, col: p.col, item: Item::Folder(WIDGET_BLOCK.into()) };
    let icon_cells: Vec<Cell> = icons.iter().filter(|c| c.row < rows && c.col < cols).map(|c| mark(c.pos())).collect();
    let mut occ: Vec<Cell> = Vec::new();
    let mut unfit = Vec::new();
    for i in order {
        let w = &widgets[i];
        let min_w = (w.min_cols as u32).clamp(1, cols);
        let want = if w.cols == 0 { cols } else { (w.cols as u32).min(cols) }.max(min_w);
        let h = (w.rows as u32).clamp(1, rows);
        let at = w.at.unwrap();
        let clamped = Pos { row: at.row.min(rows - h), col: at.col.min(cols - want) };
        let spot = if span_free(&occ, cols, rows, clamped, want, h) {
            Some((clamped, want))
        } else {
            // Launcher3 reorder: the spot nearest the old one wins, a pushed
            // icon costing a little distance, as long as the page still has
            // free cells for every icon pushed aside.
            [want, min_w].into_iter().find_map(|cw| reorder_span(&occ, &icon_cells, cols, rows, cw, h, clamped).map(|p| (p, cw)))
        };
        let Some((p, cw)) = spot else {
            unfit.push(w.id);
            continue;
        };
        let w = &mut widgets[i];
        w.at = Some(p);
        // `cols = 0` (full width, e.g. Tang widgets) keeps its meaning while it still spans the grid.
        if !(w.cols == 0 && cw == cols) {
            w.cols = cw.min(u8::MAX as u32) as u8;
        }
        w.rows = h.min(u8::MAX as u32) as u8;
        occ.extend(w.covered(cols).into_iter().map(mark));
    }
    unfit
}

/// Result of [`Layout::regrid`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Regrid {
    /// Widgets that fit nowhere on their page and moved to the page on the
    /// right (an existing one or a new one).
    pub moved_to_new_page: Vec<i32>,
    /// (workspace index, page id) of the pages added for them.
    pub new_pages: Vec<(usize, String)>,
    /// Widgets whose page or workspace was gone, moved to a grid page.
    pub adopted: Vec<i32>,
    /// Widgets whose page is gone and whose workspace has no grid page to
    /// adopt them (left as they are; the caller logs them).
    pub orphaned: Vec<i32>,
}

/// Seat icons around a page's (re-seated) widgets on a `cols × rows` grid,
/// cell by cell: icons in bounds and off every widget stay put; an icon a
/// widget now covers moves to the free cell nearest where it was; icons out
/// of bounds take the first free cells in reading order (like [`fit_into`]).
/// `Err(Overflow)` lists those that don't fit (`kept` = the grid if confirmed).
pub fn fit_around(cells: &[Cell], widgets: &[HostedWidget], cols: u32, rows: u32) -> Result<Vec<Cell>, Overflow> {
    let blocks: BTreeSet<Pos> = widgets.iter().flat_map(|w| w.covered(cols)).collect();
    let mark = |p: Pos| Cell { row: p.row, col: p.col, item: Item::Folder(WIDGET_BLOCK.into()) };
    let mut occ: Vec<Cell> = blocks.iter().copied().map(mark).collect();
    let (stay, rest): (Vec<Cell>, Vec<Cell>) =
        reading_order(cells).into_iter().partition(|c| c.row < rows && c.col < cols && !blocks.contains(&c.pos()));
    occ.extend(stay.iter().cloned());
    let mut kept = stay;
    let mut dropped = Vec::new();
    // Covered (in bounds) first, nearest to where they were; then the rest.
    let (covered, out): (Vec<Cell>, Vec<Cell>) = rest.into_iter().partition(|c| c.row < rows && c.col < cols);
    for c in covered {
        match nearest_free(&occ, cols, rows, c.pos()) {
            Some(p) => {
                occ.push(mark(p));
                kept.push(Cell { row: p.row, col: p.col, item: c.item });
            }
            None => dropped.push(c.item),
        }
    }
    for c in out {
        match first_free(&occ, cols, rows) {
            Some(p) => {
                occ.push(mark(p));
                kept.push(Cell { row: p.row, col: p.col, item: c.item });
            }
            None => dropped.push(c.item),
        }
    }
    if dropped.is_empty() {
        Ok(kept)
    } else {
        Err(Overflow { kept, dropped })
    }
}

/// Undo a push-aside against a page that may have changed since: icons
/// still on the page go back to where `before` had them; icons added since
/// keep their cell (or the nearest free one); icons removed since stay
/// gone. `blocks` are widget cells (never taken).
pub fn restore_pushed(before: &[Cell], now: &[Cell], blocks: &[Pos], cols: u32, rows: u32) -> Vec<Cell> {
    let mark = |p: Pos| Cell { row: p.row, col: p.col, item: Item::Folder(WIDGET_BLOCK.into()) };
    let mut out: Vec<Cell> = before.iter().filter(|b| now.iter().any(|n| n.item == b.item)).cloned().collect();
    let mut occ: Vec<Cell> = out.clone();
    occ.extend(blocks.iter().copied().map(mark));
    for n in now.iter().filter(|n| !before.iter().any(|b| b.item == n.item)) {
        let taken = occ.iter().any(|o| o.pos() == n.pos());
        let p = if taken { nearest_free(&occ, cols, rows, n.pos()) } else { Some(n.pos()) };
        if let Some(p) = p {
            occ.push(mark(p));
            out.push(Cell { row: p.row, col: p.col, item: n.item.clone() });
        } else {
            // Nowhere free: keep it where it is rather than lose the pin.
            out.push(n.clone());
        }
    }
    out
}

impl Layout {
    /// Where a new `w`×`h` widget goes in workspace `ws` (Launcher3
    /// `findSpaceOnWorkspace`): the first free span on grid page `from`,
    /// else on every grid page from the first, else on a new grid page
    /// after the last one (created here; the bool says so). Full size only:
    /// nothing shrinks or moves.
    /// `None` only when the widget can't fit even an empty page.
    pub fn find_widget_home(&mut self, ws: usize, from: usize, w: u32, h: u32, cols: u32, rows: u32) -> Option<(usize, Pos, bool)> {
        if w == 0 || h == 0 || w > cols || h > rows || ws >= self.workspaces.len() {
            return None;
        }
        let grids: Vec<usize> = (0..self.workspaces[ws].pages.len()).filter(|&i| self.workspaces[ws].pages[i].is_grid()).collect();
        let order = grids.iter().copied().filter(|&i| i == from).chain(grids.iter().copied().filter(|&i| i != from));
        for i in order {
            let page = &self.workspaces[ws].pages[i];
            let mine: Vec<HostedWidget> = self.widgets.iter().filter(|x| self.widget_on(x, ws, &page.id)).cloned().collect();
            let occ = with_widget_blocks(&page.cells, &mine, cols, None);
            if let Some(p) = find_span(&occ, cols, rows, w, h) {
                return Some((i, p, false));
            }
        }
        let last = grids.last().copied().unwrap_or(from);
        let at = self.workspaces[ws].insert_grid_after(last);
        Some((at, Pos { row: 0, col: 0 }, true))
    }
}

fn one() -> u8 {
    1
}

pub const WIDGET_ROWS: std::ops::RangeInclusive<u8> = 1..=4;

/// Home settings that aren't layout but are machine-written with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomePrefs {
    pub haptics: bool,
    pub swipe_drawer: bool,
    pub rail: bool,
    /// 0 system default, 1 circle, 2 squircle, 3 rounded square, 4 square, 5 teardrop.
    pub icon_shape: u8,
    /// Pin newly installed apps to the first free home cell (Pixel's
    /// "Add app icons to Home screen").
    pub add_new_apps: bool,
    /// Swipe down on home pulls down the notification shade.
    pub swipe_down_notifications: bool,
    /// Tang wordmark widget height in grid rows at the top of home; 0 = removed.
    pub wordmark_rows: u8,
    /// Pixel "Allow Home screen rotation" (off = portrait only).
    pub allow_rotation: bool,
    /// The Lowdown under the wordmark (Phase 6); `lowdown = false` hides it.
    #[serde(alias = "glance")] // migration alias: pre-rename layout.toml key
    pub lowdown: bool,
    /// −1 feed pages (Phase 7); `feed = false` skips every Feed slot, schedules
    /// no background work and leaves the feed store untouched.
    pub feed: bool,
    /// App names under home-grid icons (and home folders/shortcuts). Off by
    /// default; the drawer and folder interiors always label, the dock never.
    pub labels: bool,
    /// App names in the drawer and inside open folders. On by default (Pixel).
    pub drawer_labels: bool,
}

pub const WORDMARK_ROWS: std::ops::RangeInclusive<u8> = 1..=3;

impl Default for HomePrefs {
    fn default() -> Self {
        HomePrefs { haptics: true, swipe_drawer: true, rail: true, icon_shape: 0, add_new_apps: true, swipe_down_notifications: true, wordmark_rows: 2, allow_rotation: false, lowdown: true, feed: true, labels: false, drawer_labels: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub schema: u32,
    /// Grid columns for home and drawer (`4 … Fit`).
    #[serde(default = "default_columns")]
    pub columns: u32,
    /// Apps per row in the drawer; 0 = the same as home.
    #[serde(default, skip_serializing_if = "cols_unset")]
    pub drawer_columns: u32,
    #[serde(default, rename = "workspace")]
    pub workspaces: Vec<WorkspaceLayout>,
    /// Before docks moved into workspaces there was one global `[dock]`.
    /// Loading copies it into every workspace (each showed it), then drops
    /// it. Never written.
    #[serde(default, rename = "dock", skip_serializing)]
    pub legacy_dock: Option<Dock>,
    /// Stand-in dock while there is no workspace at all (not saved).
    #[serde(skip)]
    pub spare_dock: Dock,
    #[serde(default, rename = "folder")]
    pub folders: Vec<Folder>,
    /// Set when the file came from a newer Tang: never written back.
    #[serde(skip)]
    pub read_only: bool,
    /// Page shown in the default workspace (pager state, not saved).
    #[serde(skip)]
    pub current_page: Option<usize>,
    /// Home/dock were filled from usage once; never re-seed after that.
    #[serde(default)]
    pub seeded: bool,
    #[serde(default)]
    pub home: HomePrefs,
    /// Text of the wordmark widget; empty = "Tang".
    #[serde(default)]
    pub wordmark_text: String,
    /// Android app widgets in the top region, in stack order.
    #[serde(default, rename = "widget")]
    pub widgets: Vec<HostedWidget>,
    /// Icon style: "original" | "tinted" | "pack:‹id›" (Phase 6). Moves onto
    /// the theme bundle once Phase 5 bundles land; empty = original.
    #[serde(default)]
    pub icon_style: String,
    /// Lowdown weather (Phase 6): opt-in, off by default.
    #[serde(default)]
    pub weather: crate::weather::WeatherPrefs,
    /// The Lowdown's Phase 9 settings (your day, briefs, leave-by buffer, smart picks).
    #[serde(default)]
    pub lowdown: crate::lowdown::LowdownPrefs,
    /// The one-time move of stacked (`at: None`) widgets onto the grid ran.
    #[serde(default)]
    pub stack_placed: bool,
    /// The one-time fit of widgets past the portrait grid's bottom row ran.
    #[serde(default)]
    pub bottom_fitted: bool,
    /// The one-time move from "fills upward" (rows drawn shifted down onto
    /// the dock) to absolute rows from the top (Launcher3 `cellY`) ran.
    #[serde(default)]
    pub top_anchored: bool,
    /// A column change made where the portrait grid was unknown (launched
    /// sideways): `columns` already holds the new value (settings shows it),
    /// this is the old one, and the regrid runs on the first settled
    /// portrait frame, also after an app kill.
    #[serde(default)]
    pub regrid_from: Option<u32>,
    /// The orphaned-folder rescue ran this session (not saved).
    #[serde(skip)]
    pub orphans_checked: bool,
}

fn cols_unset(v: &u32) -> bool { *v == 0 }

impl Layout {
    /// The drawer's apps per row (its own setting, else home's).
    pub fn drawer_cols(&self) -> u32 { if self.drawer_columns == 0 { self.columns } else { self.drawer_columns } }
}

fn default_columns() -> u32 {
    DEFAULT_COLUMNS
}

impl Default for Layout {
    fn default() -> Self {
        Self::migrate(&Config::default())
    }
}

impl Layout {
    /// No `layout.toml` yet: one workspace "Home" holding today's pins in
    /// reading order, and today's dock.
    pub fn migrate(cfg: &Config) -> Self {
        let columns = DEFAULT_COLUMNS;
        let pins = cfg.workspaces.first().map(|w| w.apps.as_slice()).unwrap_or(&[]);
        let cells = pins
            .iter()
            .enumerate()
            .map(|(i, a)| Cell { row: i as u32 / columns, col: i as u32 % columns, item: Item::App(a.clone()) })
            .collect();
        let dock_slots: Vec<Item> = cfg.dock.iter().cloned().map(Item::App).collect();
        let icons = (dock_slots.len() as u32).max(DEFAULT_DOCK_ICONS);
        Layout {
            schema: SCHEMA,
            columns,
            drawer_columns: 0,
            workspaces: vec![WorkspaceLayout {
                id: "home".into(),
                name: "Home".into(),
                order: 0,
                default: true,
                theme: default_theme(),
                cells: vec![],
                pages: vec![Page { id: "home".into(), kind: PAGE_GRID.into(), cells, fresh: false }],
                home_page: 0,
                dock: Dock { icons_per_row: icons, rows: 1, slots: dock_slots.into_iter().map(Some).collect() },
            }],
            legacy_dock: None,
            spare_dock: Dock::default(),
            folders: vec![],
            read_only: false,
            current_page: None,
            seeded: false,
            home: HomePrefs::default(),
            wordmark_text: String::new(),
            widgets: vec![],
            icon_style: String::new(),
            weather: Default::default(),
            lowdown: Default::default(),
            stack_placed: false,
            bottom_fitted: false,
            top_anchored: true,
            regrid_from: None,
            orphans_checked: false,
        }
    }

    /// Load `path`; a missing file migrates from `cfg`. An unknown future
    /// schema loads read-only so an older Tang never clobbers it.
    pub fn load(path: &Path, cfg: &Config) -> Result<Self, Error> {
        if !path.exists() {
            return Ok(Self::migrate(cfg));
        }
        let mut l: Layout = config::load(path)?;
        l.read_only = l.schema > SCHEMA;
        l.alias_old_ids();
        l.split_legacy_dock();
        if !l.read_only {
            l.wordmark_text = l.wordmark_text.trim().to_string();
        }
        if !l.read_only && l.schema < SCHEMA {
            for w in &mut l.workspaces {
                w.upgrade();
            }
            for w in &mut l.widgets {
                if w.page.is_empty() {
                    w.page = "home".into();
                }
            }
            l.schema = SCHEMA;
        }
        if !l.read_only {
            l.pin_widget_cols();
        }
        Ok(l)
    }

    /// The old global dock goes into every workspace: each of them showed
    /// it, so nothing changes on screen after the upgrade; from then on the
    /// copies are independent. A workspace that already has its own dock
    /// (file written by this version) keeps it.
    fn split_legacy_dock(&mut self) {
        let Some(d) = self.legacy_dock.take() else { return };
        for w in &mut self.workspaces {
            if w.dock.is_empty() {
                w.dock = d.clone();
            }
        }
        if self.workspaces.is_empty() {
            self.spare_dock = d;
        }
    }

    /// Dock of workspace `ws` (empty stand-in when it doesn't exist).
    pub fn ws_dock(&self, ws: usize) -> &Dock {
        self.workspaces.get(ws).map_or(&self.spare_dock, |w| &w.dock)
    }

    pub fn ws_dock_mut(&mut self, ws: usize) -> &mut Dock {
        match self.workspaces.get_mut(ws) {
            Some(w) => &mut w.dock,
            None => &mut self.spare_dock,
        }
    }

    /// Dock of the workspace home shows (the default one).
    pub fn dock(&self) -> &Dock {
        self.ws_dock(self.default_workspace())
    }

    pub fn dock_mut(&mut self) -> &mut Dock {
        let ws = self.default_workspace();
        self.ws_dock_mut(ws)
    }

    /// Every dock, for "is this folder placed anywhere" checks.
    pub fn all_dock_items(&self) -> impl Iterator<Item = &Item> {
        self.workspaces.iter().flat_map(|w| w.dock.items()).chain(self.spare_dock.items())
    }

    /// Map pre-rename ids to their current names (in memory; a read-only
    /// layout is never written back).
    fn alias_old_ids(&mut self) {
        for w in &mut self.widgets {
            if w.provider == TANG_LOWDOWN_OLD {
                w.provider = TANG_LOWDOWN.into();
            }
        }
    }

    /// Atomic write. A read-only layout is silently kept as it is on disk.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        if self.read_only {
            return Ok(());
        }
        config::save(path, self)
    }

    /// Fill an empty, never-seeded layout: dock = first `dock` of `ranked`,
    /// home = the next ones in reading order. Returns whether it changed.
    pub fn seed(&mut self, ranked: &[AppId], cols: u32, rows: u32) -> bool {
        if self.seeded || self.read_only {
            return false;
        }
        self.seeded = true;
        let ws = self.default_workspace();
        if !self.ws_dock(ws).is_empty() || self.workspaces.get(ws).is_none() || self.all_cells(ws).next().is_some() {
            return true;
        }
        let n = self.ws_dock(ws).capacity();
        self.ws_dock_mut(ws).slots = ranked.iter().take(n).cloned().map(|a| Some(Item::App(a))).collect();
        // Placed widgets (the wordmark, the lowdown) own their cells: seed around them.
        let page = self.grid_page_id(ws);
        let widgets: Vec<HostedWidget> = self.widgets.iter().filter(|w| w.at.is_some() && self.widget_on(w, ws, &page)).cloned().collect();
        let cells = self.cells_mut(ws);
        for id in ranked.iter().skip(n).take((cols * rows.min(2)) as usize) {
            let Some(p) = first_free(&with_widget_blocks(cells, &widgets, cols, None), cols, rows) else { break };
            cells.push(Cell { row: p.row, col: p.col, item: Item::App(id.clone()) });
        }
        true
    }

    /// Pins of the grid page being shown in workspace `ws` (see `current_page`).
    pub fn cells(&self, ws: usize) -> &Vec<Cell> {
        static EMPTY: Vec<Cell> = Vec::new();
        self.workspaces.get(ws).and_then(|w| w.pages.get(self.grid_index(ws)?)).map_or(&EMPTY, |p| &p.cells)
    }

    pub fn cells_mut(&mut self, ws: usize) -> &mut Vec<Cell> {
        let i = self.grid_index(ws).unwrap_or(0);
        let w = &mut self.workspaces[ws];
        if w.pages.is_empty() {
            w.pages.push(Page::grid("home"));
        }
        let last = w.pages.len() - 1;
        &mut w.pages[i.min(last)].cells
    }

    /// Page index shown in `ws`: `current_page` when it is a grid, else the home grid.
    pub fn grid_index(&self, ws: usize) -> Option<usize> {
        let w = self.workspaces.get(ws)?;
        match self.current_page {
            Some(i) if w.pages.get(i).is_some_and(Page::is_grid) => Some(i),
            _ => w.home_grid(),
        }
    }

    /// Id of the grid page being shown (widgets are matched by it).
    pub fn grid_page_id(&self, ws: usize) -> String {
        self.grid_index(ws).and_then(|i| self.workspaces.get(ws)?.pages.get(i)).map_or_else(|| "home".into(), |p| p.id.clone())
    }

    /// Every pin in a workspace, all grid pages.
    pub fn all_cells(&self, ws: usize) -> impl Iterator<Item = &Cell> {
        self.workspaces.get(ws).into_iter().flat_map(|w| w.pages.iter().flat_map(|p| p.cells.iter()))
    }

    /// Placed widgets on the grid page shown in `ws`.
    pub fn page_widgets(&self, ws: usize) -> Vec<HostedWidget> {
        let page = self.grid_page_id(ws);
        self.widgets.iter().filter(|w| self.widget_on(w, ws, &page)).cloned().collect()
    }

    /// Widget `w` lives on grid page `page` of workspace `ws` (page ids are
    /// per workspace; `w.ws == None` means the default workspace).
    pub fn widget_on(&self, w: &HostedWidget, ws: usize, page: &str) -> bool {
        let in_ws = match &w.ws {
            Some(id) => self.workspaces.get(ws).is_some_and(|x| &x.id == id),
            None => ws == self.default_workspace(),
        };
        in_ws && w.page == page
    }

    /// Older layouts kept some widgets unplaced (`at: None`): a full-width
    /// stack above the grid of each workspace's shown grid page. Give each a
    /// real grid slot so it moves and resizes like any other widget, keeping
    /// the look: the stack takes the top data rows in stored order (clamped
    /// like the old renderer: at least one grid row stays free, widgets that
    /// didn't fit stay stacked) and the page's pins and placed widgets move to
    /// the visual rows they were drawn at (`rows` = portrait grid rows with no
    /// stack, so the fill shift that put them above the dock is baked in).
    /// Runs once per layout (`stack_placed`); returns true when the layout
    /// changed (the flag included), so the caller saves it.
    pub fn place_stacked_widgets(&mut self, cols: u32, rows: u32) -> bool {
        if self.stack_placed || rows == 0 {
            return false;
        }
        self.stack_placed = true;
        let cols = cols.max(1);
        for ws in 0..self.workspaces.len() {
            // Only the page the old renderer stacked on; widgets elsewhere
            // were never drawn and stay as they were.
            let Some(pi) = self.grid_index(ws) else { continue };
            if !self.workspaces[ws].pages.get(pi).is_some_and(Page::is_grid) {
                continue;
            }
            let page = self.workspaces[ws].pages[pi].id.clone();
            let on: Vec<usize> = (0..self.widgets.len()).filter(|&i| self.widget_on(&self.widgets[i], ws, &page)).collect();
            // Old renderer: each stacked widget gets min(rows, room left with
            // one grid row kept), zero-row ones are skipped.
            let mut stack = 0u32;
            let mut fit: Vec<(usize, u8)> = Vec::new();
            for &i in on.iter().filter(|&&i| self.widgets[i].at.is_none()) {
                let w = &self.widgets[i];
                let cap = TANG_WIDGETS.iter().find(|t| t.0 == w.provider).map_or(u8::MAX, |t| t.5).max(1);
                let r = (w.rows.min(cap) as u32).min(rows.saturating_sub(1 + stack));
                if r == 0 {
                    continue;
                }
                fit.push((i, r as u8));
                stack += r;
            }
            if fit.is_empty() {
                continue;
            }
            let placed: Vec<HostedWidget> = on.iter().filter(|&&i| self.widgets[i].at.is_some()).map(|&i| self.widgets[i].clone()).collect();
            let cells = &mut self.workspaces[ws].pages[pi].cells;
            let blocked = with_widget_blocks(cells, &placed, cols, None);
            let down = stack + fill_shift(&blocked, rows - stack);
            for c in cells.iter_mut() {
                c.row += down;
            }
            for &i in &on {
                if let Some(p) = &mut self.widgets[i].at {
                    p.row += down;
                }
            }
            let mut top = 0;
            for (i, r) in fit {
                let w = &mut self.widgets[i];
                w.rows = r;
                w.min_rows = w.min_rows.clamp(1, r);
                w.at = Some(Pos { row: top, col: 0 });
                w.cols = cols.min(u8::MAX as u32) as u8;
                top += r as u32;
            }
        }
        true
    }

    /// Placed Android widgets stored with `cols = 0` ("all columns", older
    /// files) get a concrete width, so a later column change never grows them
    /// over icons beside them. True when anything changed.
    pub fn pin_widget_cols(&mut self) -> bool {
        let cols = self.columns.clamp(1, u8::MAX as u32) as u8;
        let mut changed = self.follow_grid_tang_widgets(self.regrid_from.unwrap_or(self.columns));
        // Tang widgets keep 0: they follow the grid width (full width).
        for w in self.widgets.iter_mut().filter(|w| w.at.is_some() && w.cols == 0 && !w.is_tang()) {
            w.cols = cols;
            changed = true;
        }
        changed
    }

    /// Tang widgets stored at the full width of a `grid_cols` grid (older
    /// files, or a resize/drop to full width) become `cols = 0`: they follow
    /// the grid width from then on, so a narrower grid never freezes them
    /// narrow and widening back fills the row again. Android widgets keep
    /// their stored width (Launcher3). True when anything changed.
    pub fn follow_grid_tang_widgets(&mut self, grid_cols: u32) -> bool {
        let mut changed = false;
        for w in self.widgets.iter_mut().filter(|w| w.is_tang() && w.cols != 0 && w.cols as u32 >= grid_cols.max(1)) {
            w.cols = 0;
            changed = true;
        }
        changed
    }

    /// Re-fit EVERY grid page of EVERY workspace for a `cols × rows` grid
    /// (Launcher3 grid migration): widgets are re-seated per page
    /// ([`reseat_page`]), then that page's icons are fitted around them
    /// ([`fit_around`]). Nothing is ever unpinned: what doesn't fit on a page
    /// (icons and widgets) overflows to the page immediately to its right in
    /// the same workspace, into its first free cells in reading order; when
    /// that page is not a grid page (or there is none) a new grid page is
    /// inserted right there. Sets `columns = cols`.
    pub fn regrid(&mut self, cols: u32, rows: u32) -> Regrid {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let reflow_cols = cols != self.regrid_from.unwrap_or(self.columns);
        let mut out = Regrid::default();
        // Full width in the old grid means "follow the grid" (a narrower
        // Tang widget keeps the width it was given).
        self.follow_grid_tang_widgets(self.regrid_from.unwrap_or(self.columns));
        self.adopt_orphan_widgets(&mut out);
        for ws in 0..self.workspaces.len() {
            let mut carry_icons: Vec<Item> = Vec::new();
            let mut carry_w: Vec<usize> = Vec::new();
            let mut pi = 0;
            while pi < self.workspaces[ws].pages.len() {
                if !self.workspaces[ws].pages[pi].is_grid() {
                    pi += 1;
                    continue;
                }
                let pid = self.workspaces[ws].pages[pi].id.clone();
                let idx: Vec<usize> = (0..self.widgets.len()).filter(|&i| self.widgets[i].at.is_some() && self.widget_on(&self.widgets[i], ws, &pid) && !carry_w.contains(&i)).collect();
                let mut ws_w: Vec<HostedWidget> = idx.iter().map(|&i| self.widgets[i].clone()).collect();
                let unfit = reseat_page(&mut ws_w, &self.workspaces[ws].pages[pi].cells, cols, rows);
                let mut own_w: Vec<usize> = Vec::new();
                for (k, &i) in idx.iter().enumerate() {
                    if unfit.contains(&ws_w[k].id) {
                        own_w.push(i);
                    } else {
                        self.widgets[i] = ws_w[k].clone();
                    }
                }
                let mut seated: Vec<HostedWidget> = ws_w.into_iter().filter(|w| !unfit.contains(&w.id)).collect();
                let cells = &self.workspaces[ws].pages[pi].cells;
                // A page with no widgets reflows in reading order on a column
                // change (as before); otherwise pins stay put where they can.
                let fitted = if seated.is_empty() && reflow_cols { reflow(cells, cols, rows) } else { fit_around(cells, &seated, cols, rows) };
                let (mut cells, own_icons) = match fitted {
                    Ok(c) => (c, vec![]),
                    Err(o) => (o.kept, o.dropped),
                };
                // Overflow from the page on the left lands here first.
                let mut next_w: Vec<usize> = Vec::new();
                for i in std::mem::take(&mut carry_w) {
                    let mut w = self.widgets[i].clone();
                    let min_w = (w.min_cols as u32).clamp(1, cols);
                    let want = if w.cols == 0 { cols } else { (w.cols as u32).clamp(min_w, cols) };
                    let h = (w.rows as u32).clamp(1, rows);
                    match find_span(&with_widget_blocks(&cells, &seated, cols, None), cols, rows, want, h) {
                        Some(at) => {
                            w.at = Some(at);
                            if !(w.cols == 0 && want == cols) {
                                w.cols = want.min(u8::MAX as u32) as u8;
                            }
                            w.rows = h.min(u8::MAX as u32) as u8;
                            w.page = pid.clone();
                            w.ws = self.widget_ws_tag(ws);
                            out.moved_to_new_page.push(w.id);
                            seated.push(w.clone());
                            self.widgets[i] = w;
                        }
                        None => next_w.push(i),
                    }
                }
                let mut next_icons: Vec<Item> = Vec::new();
                for item in std::mem::take(&mut carry_icons) {
                    match first_free(&with_widget_blocks(&cells, &seated, cols, None), cols, rows) {
                        Some(p) => cells.push(Cell { row: p.row, col: p.col, item }),
                        None => next_icons.push(item),
                    }
                }
                self.workspaces[ws].pages[pi].cells = cells;
                next_w.extend(own_w);
                next_icons.extend(own_icons);
                carry_w = next_w;
                carry_icons = next_icons;
                let more = !carry_w.is_empty() || !carry_icons.is_empty();
                let right_is_grid = self.workspaces[ws].pages.get(pi + 1).is_some_and(Page::is_grid);
                if more && !right_is_grid {
                    let at = self.workspaces[ws].insert_grid_after(pi);
                    out.new_pages.push((ws, self.workspaces[ws].pages[at].id.clone()));
                }
                pi += 1;
            }
        }
        self.columns = cols;
        self.regrid_from = None;
        out
    }

    /// Change dock density (the dock is just an app grid, so this is a grid
    /// size change): apps keep their (row, col); nothing is unpinned. Apps
    /// whose cell is gone go to the shown grid page of `ws`, then each page
    /// immediately to its right, and a new grid page is inserted there when
    /// none has room. Returns the new pages.
    pub fn set_dock_density(&mut self, ws: usize, cols: u32, rows: u32, icons_per_row: u32, dock_rows: u32) -> Vec<(usize, String)> {
        // Density is one setting: every workspace's dock takes it, and each
        // workspace's overflow goes to its own grid pages.
        remap_dock(&mut self.spare_dock, icons_per_row, dock_rows);
        let mut out = vec![];
        for w in 0..self.workspaces.len() {
            let moved = remap_dock(&mut self.workspaces[w].dock, icons_per_row, dock_rows);
            if moved.is_empty() {
                continue;
            }
            let start = self.grid_index(w).unwrap_or(0);
            let pages = self.overflow_right(w, start, moved, cols.max(1), rows.max(1));
            if w == ws {
                out = pages;
            }
        }
        out
    }

    /// Seat `items` in the first free cells of grid page `pi` of `ws` (its
    /// widgets block their cells), carrying what doesn't fit to the page on
    /// the right, inserting a new grid page there when needed.
    pub fn overflow_right(&mut self, ws: usize, mut pi: usize, mut items: Vec<Item>, cols: u32, rows: u32) -> Vec<(usize, String)> {
        let mut new_pages = Vec::new();
        if self.workspaces[ws].pages.is_empty() {
            let at = self.workspaces[ws].insert_grid_after(0);
            new_pages.push((ws, self.workspaces[ws].pages[at].id.clone()));
            pi = at;
        }
        loop {
            if !self.workspaces[ws].pages.get(pi).is_some_and(Page::is_grid) {
                let at = self.workspaces[ws].insert_grid_after(pi);
                new_pages.push((ws, self.workspaces[ws].pages[at].id.clone()));
                pi = at;
            }
            let pid = self.workspaces[ws].pages[pi].id.clone();
            let ws_w: Vec<HostedWidget> = self.widgets.iter().filter(|w| w.at.is_some() && self.widget_on(w, ws, &pid)).cloned().collect();
            let mut rest = Vec::new();
            for item in items {
                let cells = &self.workspaces[ws].pages[pi].cells;
                match first_free(&with_widget_blocks(cells, &ws_w, cols, None), cols, rows) {
                    Some(p) => self.workspaces[ws].pages[pi].cells.push(Cell { row: p.row, col: p.col, item }),
                    None => rest.push(item),
                }
            }
            if rest.is_empty() {
                return new_pages;
            }
            items = rest;
            if self.workspaces[ws].pages.get(pi + 1).is_some_and(Page::is_grid) {
                pi += 1;
            } else {
                let at = self.workspaces[ws].insert_grid_after(pi);
                new_pages.push((ws, self.workspaces[ws].pages[at].id.clone()));
                pi = at;
            }
        }
    }

    /// Record a column change whose regrid must wait for a portrait frame:
    /// `columns` takes `cols` now (and is saved), the old count is kept in
    /// `regrid_from` until [`Layout::regrid`] runs.
    pub fn defer_columns(&mut self, cols: u32) {
        if cols == self.columns {
            return;
        }
        self.regrid_from = Some(self.regrid_from.unwrap_or(self.columns));
        self.columns = cols;
        if self.regrid_from == Some(cols) {
            self.regrid_from = None;
        }
    }

    /// Back out a deferred column change (its regrid was declined).
    pub fn cancel_deferred_columns(&mut self) -> bool {
        match self.regrid_from.take() {
            Some(c) => {
                self.columns = c;
                true
            }
            None => false,
        }
    }

    /// Placed widgets on no grid page (their page or workspace is gone, e.g.
    /// an older `remove_page`) are adopted, never left behind: they move to
    /// the shown grid page of their workspace (the default one if theirs is
    /// gone), keeping their cell so [`reseat_page`] pulls them in or sends
    /// them to a new page. Listed in `out.adopted`.
    fn adopt_orphan_widgets(&mut self, out: &mut Regrid) {
        for i in 0..self.widgets.len() {
            let w = &self.widgets[i];
            if w.at.is_none() {
                continue;
            }
            let on_grid = (0..self.workspaces.len()).any(|ws| self.workspaces[ws].pages.iter().any(|p| p.is_grid() && self.widget_on(w, ws, &p.id)));
            if on_grid {
                continue;
            }
            let ws = match &w.ws {
                Some(id) => self.workspaces.iter().position(|x| &x.id == id).unwrap_or_else(|| self.default_workspace()),
                None => self.default_workspace(),
            };
            let page = self.grid_index(ws).and_then(|pi| self.workspaces.get(ws).and_then(|x| x.pages.get(pi))).filter(|p| p.is_grid()).map(|p| p.id.clone());
            let Some(page) = page else {
                out.orphaned.push(w.id);
                continue;
            };
            let tag = self.widget_ws_tag(ws);
            let w = &mut self.widgets[i];
            w.page = page;
            w.ws = tag;
            out.adopted.push(w.id);
        }
    }

    /// One-time load fix (`bottom_fitted`): a layout from an earlier version
    /// can hold widgets running past the bottom row of the portrait grid
    /// (`rows`, from [`PortraitGrid::rows`]). Regrids once without unpinning
    /// anything; if that would unpin icons, only the widgets past the bottom
    /// move to new grid pages instead (Launcher3: no room → its own page), so
    /// no widget is ever left out of view. `Some(report)` when the layout
    /// changed (the caller saves and logs it), `None` when nothing moved.
    pub fn fit_widgets_past_bottom(&mut self, rows: u32) -> Option<Regrid> {
        if self.bottom_fitted || rows == 0 {
            return None;
        }
        self.bottom_fitted = true;
        let past = |w: &HostedWidget| w.at.is_some_and(|a| a.row + (w.rows as u32).max(1) > rows);
        if !self.widgets.iter().any(past) {
            return None;
        }
        let cols = self.columns.max(1);
        Some(self.regrid(cols, rows))
    }

    /// One-time move to absolute rows (`top_anchored`). Older versions drew
    /// each grid page shifted down so its last used row sat on the dock and
    /// stored rows compacted to the top. Bake that shift into every grid
    /// page of every workspace (pins and placed widgets) so nothing moves on
    /// screen; from then on rows are absolute from the top, like Launcher3.
    /// `rows` = portrait grid rows ([`PortraitGrid::rows`]). True when the
    /// layout changed (flag included), so the caller saves once.
    pub fn anchor_top(&mut self, rows: u32) -> bool {
        if self.top_anchored || rows == 0 {
            return false;
        }
        self.top_anchored = true;
        let cols = self.columns.max(1);
        for ws in 0..self.workspaces.len() {
            for pi in 0..self.workspaces[ws].pages.len() {
                let page = &self.workspaces[ws].pages[pi];
                if !page.is_grid() {
                    continue;
                }
                let pid = page.id.clone();
                let on: Vec<usize> = (0..self.widgets.len()).filter(|&i| self.widgets[i].at.is_some() && self.widget_on(&self.widgets[i], ws, &pid)).collect();
                let placed: Vec<HostedWidget> = on.iter().map(|&i| self.widgets[i].clone()).collect();
                let cells = &mut self.workspaces[ws].pages[pi].cells;
                let down = fill_shift(&with_widget_blocks(cells, &placed, cols, None), rows);
                if down == 0 || (cells.is_empty() && on.is_empty()) {
                    continue;
                }
                for c in cells.iter_mut() {
                    c.row += down;
                }
                for &i in &on {
                    if let Some(p) = &mut self.widgets[i].at {
                        p.row += down;
                    }
                }
            }
        }
        true
    }

    /// Workspace id to record on a widget placed in `ws` (`None` for the default).
    pub fn widget_ws_tag(&self, ws: usize) -> Option<String> {
        (ws != self.default_workspace()).then(|| self.workspaces.get(ws).map(|w| w.id.clone())).flatten()
    }

    // ── folders (Phase 4.5) ──

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn folder_mut(&mut self, id: &str) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|f| f.id == id)
    }

    /// Folder holding `app`, if any.
    pub fn folder_of(&self, app: &AppId) -> Option<&Folder> {
        self.folders.iter().find(|f| f.apps.contains(app))
    }

    /// Create a folder holding `apps`; returns its id ("f1", "f2"…).
    pub fn make_folder(&mut self, name: &str, apps: Vec<AppId>) -> String {
        let id = (1..).map(|n| format!("f{n}")).find(|id| self.folder(id).is_none()).unwrap();
        self.folders.push(Folder { id: id.clone(), name: name.into(), apps });
        id
    }

    /// Every pinned app: grid pages of every workspace, the dock and folder
    /// contents (the invariant density / column changes must keep).
    pub fn pinned_apps(&self) -> BTreeSet<AppId> {
        let mut set = BTreeSet::new();
        let take = |it: &Item, set: &mut BTreeSet<AppId>| match it {
            Item::App(a) => {
                set.insert(a.clone());
            }
            Item::Folder(f) => {
                if let Some(f) = self.folder(f) {
                    set.extend(f.apps.iter().cloned());
                }
            }
            Item::Shortcut(_) => {}
        };
        for w in &self.workspaces {
            for p in &w.pages {
                for c in &p.cells {
                    take(&c.item, &mut set);
                }
            }
        }
        for it in self.all_dock_items() {
            take(it, &mut set);
        }
        set
    }

    /// Apps whose icons show without typing on workspace `ws`: its grid
    /// pages, the dock, shortcut owners and folder members (previews and the
    /// open sheet). Order follows the layout, duplicates dropped.
    pub fn home_icon_apps(&self, ws: usize) -> Vec<AppId> {
        let mut out: Vec<AppId> = Vec::new();
        let push = |a: &AppId, out: &mut Vec<AppId>| {
            if !out.contains(a) {
                out.push(a.clone());
            }
        };
        let items = self.workspaces.get(ws).into_iter().flat_map(|w| w.pages.iter().flat_map(|p| p.cells.iter()).map(|c| &c.item)).chain(self.ws_dock(ws).items());
        for it in items {
            match it {
                Item::App(a) => push(a, &mut out),
                Item::Shortcut(sc) => push(&sc.app, &mut out),
                Item::Folder(f) => {
                    for a in self.folder(f).map(|f| f.apps.as_slice()).unwrap_or(&[]) {
                        push(a, &mut out);
                    }
                }
            }
        }
        out
    }

    /// Replace every reference to folder `id` (cells on all pages, dock).
    fn replace_folder_item(&mut self, id: &str, with: Option<Item>) {
        let f = Item::Folder(id.into());
        for w in &mut self.workspaces {
            for p in &mut w.pages {
                match &with {
                    Some(it) => p.cells.iter_mut().filter(|c| c.item == f).for_each(|c| c.item = it.clone()),
                    None => p.cells.retain(|c| c.item != f),
                }
            }
        }
        match &with {
            Some(it) => {
                for w in &mut self.workspaces {
                    w.dock.items_mut().filter(|s| **s == f).for_each(|s| *s = it.clone());
                }
            }
            None => self.workspaces.iter_mut().for_each(|w| w.dock.remove_item(&f)),
        }
    }

    /// Folders no grid cell or dock slot places (left by an old page-removal
    /// bug, or a hand-edited / restored layout.toml): invisible forever.
    pub fn orphan_folders(&self) -> Vec<String> {
        let placed: BTreeSet<&str> = self
            .all_dock_items()
            .chain(self.workspaces.iter().flat_map(|w| w.pages.iter().flat_map(|p| p.cells.iter().map(|c| &c.item))))
            .filter_map(|it| match it {
                Item::Folder(f) => Some(f.as_str()),
                _ => None,
            })
            .collect();
        self.folders.iter().filter(|f| !placed.contains(f.id.as_str())).map(|f| f.id.clone()).collect()
    }

    /// Put every orphaned folder back on screen instead of deleting it: the
    /// first free cell (around widgets) of the default workspace's home grid,
    /// else of its other grid pages, else of any workspace's grid. A folder
    /// with no room anywhere stays in the data (logged by the caller via the
    /// returned leftovers). Returns (rescued, still orphaned).
    pub fn rescue_orphan_folders(&mut self, cols: u32, rows: u32) -> (Vec<String>, Vec<String>) {
        let mut rescued = Vec::new();
        let mut left = Vec::new();
        if self.read_only || cols == 0 || rows == 0 {
            return (rescued, self.orphan_folders());
        }
        let dws = self.default_workspace();
        let mut order: Vec<(usize, usize)> = Vec::new();
        let ws_order = std::iter::once(dws).chain((0..self.workspaces.len()).filter(|&w| w != dws));
        for ws in ws_order {
            let Some(w) = self.workspaces.get(ws) else { continue };
            let home = w.home_grid();
            order.extend(home.map(|h| (ws, h)));
            order.extend((0..w.pages.len()).filter(|&i| Some(i) != home && w.pages[i].is_grid()).map(|i| (ws, i)));
        }
        for id in self.orphan_folders() {
            let spot = order.iter().find_map(|&(ws, pi)| {
                let page = &self.workspaces[ws].pages[pi];
                let widgets: Vec<HostedWidget> = self.widgets.iter().filter(|x| self.widget_on(x, ws, &page.id)).cloned().collect();
                let occ = with_widget_blocks(&page.cells, &widgets, cols, None);
                first_free(&occ, cols, rows).map(|p| (ws, pi, p))
            });
            match spot {
                Some((ws, pi, p)) => {
                    self.workspaces[ws].pages[pi].cells.push(Cell { row: p.row, col: p.col, item: Item::Folder(id.clone()) });
                    rescued.push(id);
                }
                None => left.push(id),
            }
        }
        (rescued, left)
    }

    /// Folders left with one app dissolve into it; empty ones disappear.
    pub fn dissolve_small_folders(&mut self) {
        let small: Vec<(String, Option<AppId>)> = self.folders.iter().filter(|f| f.apps.len() <= 1).map(|f| (f.id.clone(), f.apps.first().cloned())).collect();
        for (id, last) in small {
            self.replace_folder_item(&id, last.map(Item::App));
            self.folders.retain(|f| f.id != id);
        }
    }

    /// A folder app dropped on Remove (Launcher3 drag-out of a folder): it
    /// leaves the folder (back to the drawer only); a folder left with one
    /// app turns back into that app, as on any other drag out.
    pub fn take_from_folder(&mut self, id: &str, app: &AppId) {
        if let Some(f) = self.folder_mut(id) {
            f.apps.retain(|a| a != app);
        }
        self.dissolve_small_folders();
    }

    /// "Remove folder…": its tile goes, its apps return to the drawer only.
    pub fn remove_folder(&mut self, id: &str) {
        self.replace_folder_item(id, None);
        self.folders.retain(|f| f.id != id);
    }

    /// Ungroup on the shown grid page: the first app takes the folder's
    /// cell, the rest go to free cells; false (nothing changed) when they
    /// don't all fit. Dock folders ungroup into the shown grid page too.
    pub fn ungroup(&mut self, ws: usize, id: &str, cols: u32, rows: u32) -> bool {
        let Some(f) = self.folder(id).cloned() else { return false };
        let page_widgets = self.page_widgets(ws);
        let mut cells = self.cells(ws).clone();
        let mut dock = self.ws_dock(ws).slots.clone();
        let mut apps = f.apps.clone().into_iter();
        let fi = Item::Folder(id.into());
        if let Some(c) = cells.iter_mut().find(|c| c.item == fi) {
            if let Some(a) = apps.next() {
                c.item = Item::App(a);
            }
        } else if let Some(s) = dock.iter_mut().flatten().find(|s| **s == fi) {
            if let Some(a) = apps.next() {
                *s = Item::App(a);
            }
        }
        for a in apps {
            let occ = with_widget_blocks(&cells, &page_widgets, cols, None);
            let Some(p) = first_free(&occ, cols, rows) else { return false };
            cells.push(Cell { row: p.row, col: p.col, item: Item::App(a) });
        }
        *self.cells_mut(ws) = cells;
        self.ws_dock_mut(ws).slots = dock;
        self.folders.retain(|x| x.id != id);
        true
    }

    /// Pinned on any grid page of the default workspace?
    pub fn on_home(&self, id: &AppId) -> bool {
        let ws = self.default_workspace();
        // No AppId clone per cell: this runs per app per frame.
        self.all_cells(ws).any(|c| matches!(&c.item, Item::App(a) if a == id)) || self.folder_of(id).is_some()
    }

    pub fn in_dock(&self, ws: usize, id: &AppId) -> bool {
        self.ws_dock(ws).items().any(|s| matches!(s, Item::App(a) if a == id))
    }

    /// Pin to the first free cell of the default workspace.
    /// Pin to the first free cell of the grid page shown, else of the next
    /// grid page with room (in page order, wrapping).
    pub fn pin_home(&mut self, id: &AppId, cols: u32, rows: u32) -> bool {
        let ws = self.default_workspace();
        let Some(w) = self.workspaces.get(ws) else { return false };
        let start = self.grid_index(ws).unwrap_or(0);
        let n = w.pages.len();
        for k in 0..n {
            let i = (start + k) % n;
            let page = &self.workspaces[ws].pages[i];
            if !page.is_grid() {
                continue;
            }
            let widgets: Vec<HostedWidget> = self.widgets.iter().filter(|x| x.page == page.id).cloned().collect();
            let blocked = with_widget_blocks(&page.cells, &widgets, cols, None);
            if let Some(p) = first_free(&blocked, cols, rows) {
                self.workspaces[ws].pages[i].cells.push(Cell { row: p.row, col: p.col, item: Item::App(id.clone()) });
                return true;
            }
        }
        false
    }

    /// Into the first free slot of workspace `ws`'s dock.
    pub fn pin_dock(&mut self, ws: usize, id: &AppId) -> bool {
        if self.in_dock(ws, id) {
            return false;
        }
        let Some(i) = self.ws_dock(ws).first_free() else { return false };
        self.ws_dock_mut(ws).put(i, Item::App(id.clone()));
        true
    }

    /// Remove from home and dock of workspace `ws`.
    pub fn unpin(&mut self, ws: usize, id: &AppId) {
        let it = Item::App(id.clone());
        if let Some(w) = self.workspaces.get_mut(ws) {
            for p in &mut w.pages {
                p.cells.retain(|c| c.item != it);
            }
        }
        self.ws_dock_mut(ws).remove_item(&it);
    }

    /// The popup's Remove (Launcher3): drop only the long-pressed
    /// instance when it still holds `id` — the cell at `Home(pos)` on the
    /// grid page shown in `ws`, dock slot `Dock(i)`, or the app's entry in
    /// `Folder(f)` (a folder left with one app dissolves, as on drag-out).
    /// `None` (drawer, search) has no instance: nothing is removed, and the
    /// popup offers no Remove there. False when nothing changed.
    pub fn remove_instance(&mut self, ws: usize, id: &AppId, at: &Instance) -> bool {
        let it = Item::App(id.clone());
        match at {
            Instance::Home(pos) => {
                if ws >= self.workspaces.len() {
                    return false;
                }
                let cells = self.cells_mut(ws);
                let n = cells.len();
                cells.retain(|c| !(c.pos() == *pos && c.item == it));
                cells.len() != n
            }
            Instance::Dock(i) => {
                if self.ws_dock(ws).slots.get(*i).and_then(Option::as_ref) == Some(&it) {
                    self.ws_dock_mut(ws).take(*i);
                    true
                } else {
                    false
                }
            }
            Instance::Folder(f) => {
                let Some(folder) = self.folder_mut(f) else { return false };
                let n = folder.apps.len();
                folder.apps.retain(|a| a != id);
                let changed = folder.apps.len() != n;
                if changed {
                    self.dissolve_small_folders();
                }
                changed
            }
            Instance::None => false,
        }
    }

    /// Whether `at` still holds `id` (the popup offers Remove only then).
    pub fn holds_instance(&self, ws: usize, id: &AppId, at: &Instance) -> bool {
        self.clone().remove_instance(ws, id, at)
    }

    pub fn default_workspace(&self) -> usize {
        self.workspaces.iter().position(|w| w.default).unwrap_or(0)
    }
}

// ---------------------------------------------------------------- grid math

/// Fit = floor((width − 24) / (24 dp min icon + 6 dp gap)).
pub fn fit_columns(width_dp: f32) -> u32 {
    (((width_dp - 24.0) / 30.0).floor() as u32).max(MIN_COLUMNS)
}

/// Clamp a requested column count to `4 … Fit`.
pub fn clamp_columns(cols: u32, width_dp: f32) -> u32 {
    cols.clamp(MIN_COLUMNS, fit_columns(width_dp))
}

/// Cell width for `cols` columns across `width_dp` (12 dp side margins).
pub fn cell_width(width_dp: f32, cols: u32) -> f32 {
    (width_dp - 24.0) / cols as f32
}

/// Design rule: every UI size is a power of two or the sum of two
/// (2, 4, 6, 8, 10, 12, 16, 18, 20, 24, 32, 34, 36, 40, 48, 64, …).
pub fn allowed_size(n: u32) -> bool {
    n > 0 && n.count_ones() <= 2 && n % 2 == 0 || n == 1 || n == 2
}

/// Largest allowed size ≤ `x` (at least 2).
pub fn snap_size(x: f32) -> f32 {
    let mut n = x.floor().max(2.0) as u32;
    while !allowed_size(n) {
        n -= 1;
    }
    n as f32
}

/// Gap between grid icons: 10 dp up to 6 columns, 6 dp above.
pub fn grid_gap(cols: u32) -> f32 {
    if cols <= 6 { 10.0 } else { 6.0 }
}

/// Home icon: the design's proportion (v2, user 2026-12-09) — the raised
/// key (icon + 6 dp pad each side) fills ~71% of the cell (60 dp keys on an
/// 84 dp pitch), so fewer columns give larger icons (and fewer rows).
/// Never wider than the cell minus the gap; even dp; 24–96 dp.
pub fn grid_icon(cell_w: f32) -> f32 {
    grid_icon_for(cell_w, 4)
}

/// Paper look: the raised key's padding round each icon, dp (design).
pub const KEY_PAD: f32 = 10.0;

/// Home row height: the same pitch as the columns (the design's even key
/// spacing), plus the label line; never less than icon + label + 8 dp.
pub fn grid_cell_h(cell_w: f32, icon: f32, label: f32) -> f32 {
    (cell_w.max(icon + 8.0) + label).round()
}

/// Home icon for `cols` columns (column-dependent gap).
pub fn grid_icon_for(cell_w: f32, cols: u32) -> f32 {
    let v = (cell_w * 0.714 - 2.0 * KEY_PAD).min(cell_w - grid_gap(cols)).clamp(24.0, 96.0);
    (v / 2.0).floor() * 2.0
}

/// Dock icon = clamp(slot − 8, 24, 48) dp, snapped to the size rule.
pub fn dock_icon(slot_w: f32) -> f32 {
    snap_size((slot_w - 8.0).clamp(24.0, 48.0))
}

/// Fit for dock icons per row: same 24 dp + gap floor as the grid, min 3.
pub fn fit_dock_icons(width_dp: f32) -> u32 {
    fit_columns(width_dp).max(MIN_DOCK_ICONS)
}

/// Stable inputs of the PORTRAIT home grid, for any lasting layout change
/// (column change, one-time fits, the confirm sheet): never the current
/// frame's rows, which shrink while the top region holds transient rows
/// (stacked widgets) or landscape shows fewer rows of the same layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortraitGrid {
    /// Grid width in dp (portrait, side insets removed).
    pub width: f32,
    /// Height from the top inset to the dock's top, dp (portrait).
    pub height: f32,
    /// Label line height (font scale applied).
    pub label_h: f32,
    /// Labels setting.
    pub labels: bool,
    /// Rows the wordmark setting reserves at the top.
    pub wordmark_rows: u32,
}

impl PortraitGrid {
    /// Cell height for `cols` columns (same rule as home: icon, label, 8 dp).
    pub fn cell_h(&self, cols: u32) -> f32 {
        let cols = clamp_columns(cols, self.width);
        let cell_w = cell_width(self.width, cols);
        let icon = grid_icon_for(cell_w, cols);
        grid_cell_h(cell_w, icon, if self.labels && cell_w >= 40.0 { self.label_h + 4.0 } else { 0.0 })
    }

    /// Canonical grid rows (below the wordmark) for `cols` columns.
    pub fn rows(&self, cols: u32) -> u32 {
        let total = home_rows(0.0, self.height, self.cell_h(cols));
        total - self.wordmark_rows.min(total.saturating_sub(1))
    }
}

/// Rows = floor((dock top − top-region bottom) / cell height).
pub fn home_rows(top_region_bottom: f32, dock_top: f32, cell_h: f32) -> u32 {
    if cell_h <= 0.0 || dock_top <= top_region_bottom {
        return 0;
    }
    ((dock_top - top_region_bottom) / cell_h).floor() as u32
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    Full(String),
    /// Too long for the cell: the longest prefix that fits, then "…".
    Truncated(String),
    None,
}

/// Launch-animation source rect (l, t, r, b; physical px) for an app opened
/// from a tap at `row_y` (logical centre y).
///
/// `icons` are the visible bounds (x, y, w, h; logical) of this app's icons as
/// last painted; they were painted pressed (press = launch depth = the shadow
/// offset), so they already sit where the launch press lands. The one nearest
/// `row_y` (within `2 * row_h`) wins. Without one, the row band
/// (`row_h` tall, `width` wide) is used, as before. Clipped to `0..width`
/// horizontally and `y >= 0`; left/top floor, right/bottom ceil. An empty
/// result is all zeros (the bridge then asks for no animation).
pub fn launch_bounds(icons: &[[f32; 4]], row_y: f32, row_h: f32, width: f32, scale: f32) -> [i32; 4] {
    let near = icons
        .iter()
        .filter(|r| r[2] > 0.0 && r[3] > 0.0)
        .map(|r| (((r[1] + r[3] / 2.0) - row_y).abs(), r))
        .filter(|(d, _)| *d <= 2.0 * row_h)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, r)| *r);
    let [x, y, w, h] = near.unwrap_or([0.0, row_y - row_h / 2.0, width, row_h]);
    let (l, t) = (x.max(0.0), y.max(0.0));
    let (r, b) = ((x + w).min(width), y + h);
    if r <= l || b <= t {
        return [0; 4];
    }
    [(l * scale).floor() as i32, (t * scale).floor() as i32, (r * scale).ceil() as i32, (b * scale).ceil() as i32]
}

/// Grid label rule: full name if it fits, else its first word, else nothing —
/// never an ellipsis. All hidden when cells are under 40 dp. `fits` measures
/// text against the cell.
pub fn grid_label(name: &str, cell_w: f32, fits: impl Fn(&str) -> bool) -> Label {
    if cell_w < 40.0 {
        return Label::None;
    }
    if fits(name) {
        return Label::Full(name.to_string());
    }
    // Longest prefix (by chars, trailing spaces dropped) that fits with "…".
    let chars: Vec<char> = name.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    let cut = |n: usize| format!("{}…", chars[..n].iter().collect::<String>().trim_end());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&cut(mid)) { lo = mid } else { hi = mid - 1 }
    }
    if lo == 0 {
        return Label::None;
    }
    Label::Truncated(cut(lo))
}

// ---------------------------------------------------------------- reflow

/// Cells in reading order.
fn reading_order(cells: &[Cell]) -> Vec<Cell> {
    let mut c = cells.to_vec();
    c.sort_by_key(|c| (c.row, c.col));
    c
}

/// Outcome of a reflow that can't keep every pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overflow {
    /// What the grid would look like if confirmed.
    pub kept: Vec<Cell>,
    /// Items that no longer fit ("Unpin N apps? They stay in the drawer").
    pub dropped: Vec<Item>,
}

/// Re-pack pins into `cols × rows` in reading order. `Ok` when everything
/// fits; `Err(Overflow)` for the confirm sheet (Cancel = keep the old grid).
pub fn reflow(cells: &[Cell], cols: u32, rows: u32) -> Result<Vec<Cell>, Overflow> {
    let cap = (cols * rows) as usize;
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for (i, c) in reading_order(cells).into_iter().enumerate() {
        if i < cap {
            kept.push(Cell { row: i as u32 / cols, col: i as u32 % cols, item: c.item });
        } else {
            dropped.push(c.item);
        }
    }
    if dropped.is_empty() {
        Ok(kept)
    } else {
        Err(Overflow { kept, dropped })
    }
}

/// Pins outside a shrunken `cols × rows` area (e.g. the top region grew).
/// A removed widget never moves pins: this only reports, the caller reflows
/// on confirm.
pub fn out_of_bounds(cells: &[Cell], cols: u32, rows: u32) -> Vec<Item> {
    reading_order(cells).into_iter().filter(|c| c.row >= rows || c.col >= cols).map(|c| c.item).collect()
}

/// Fit pins into a grid that lost rows or columns without moving any pin
/// that still fits: out-of-bounds pins take the first free cells in reading
/// order. `Err(Overflow)` lists those that still don't fit (for the confirm
/// sheet; `kept` is the grid if confirmed).
pub fn fit_into(cells: &[Cell], cols: u32, rows: u32) -> Result<Vec<Cell>, Overflow> {
    let (mut kept, out): (Vec<Cell>, Vec<Cell>) = reading_order(cells).into_iter().partition(|c| c.row < rows && c.col < cols);
    let mut dropped = Vec::new();
    for c in out {
        match first_free(&kept, cols, rows) {
            Some(p) => kept.push(Cell { row: p.row, col: p.col, item: c.item }),
            None => dropped.push(c.item),
        }
    }
    if dropped.is_empty() {
        Ok(kept)
    } else {
        Err(Overflow { kept, dropped })
    }
}

/// Legacy "fills upward" shift (`rows − used rows`): how far older
/// versions drew a page down onto the dock. Only the one-time migrations
/// ([`Layout::anchor_top`], stacked-widget placement) use it; rows are
/// absolute from the top now, like Launcher3.
pub fn fill_shift(cells: &[Cell], rows: u32) -> u32 {
    let used = cells.iter().map(|c| c.row + 1).max().unwrap_or(0);
    rows.saturating_sub(used)
}

/// First free cell in reading order.
pub fn first_free(cells: &[Cell], cols: u32, rows: u32) -> Option<Pos> {
    let used: BTreeSet<Pos> = cells.iter().map(Cell::pos).collect();
    (0..rows).flat_map(|row| (0..cols).map(move |col| Pos { row, col })).find(|p| !used.contains(p))
}

/// Free cell closest to `to` (squared distance, reading order breaks ties).
pub fn nearest_free(cells: &[Cell], cols: u32, rows: u32, to: Pos) -> Option<Pos> {
    let used: BTreeSet<Pos> = cells.iter().map(Cell::pos).collect();
    (0..rows)
        .flat_map(|row| (0..cols).map(move |col| Pos { row, col }))
        .filter(|p| !used.contains(p))
        .min_by_key(|p| {
            let dr = p.row as i64 - to.row as i64;
            let dc = p.col as i64 - to.col as i64;
            (dr * dr + dc * dc, p.row, p.col)
        })
}

pub fn is_full(cells: &[Cell], cols: u32, rows: u32) -> bool {
    first_free(cells, cols, rows).is_none()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DensityError {
    /// Home has no free cell for the displaced dock apps.
    HomeFull,
}

/// Re-seat the dock at a new density. Every app keeps its (row, col)
/// (Launcher3 grid migration keeps positions); apps whose cell no longer
/// exists are returned in reading order. Raising only adds empty slots.
pub fn remap_dock(dock: &mut Dock, icons_per_row: u32, dock_rows: u32) -> Vec<Item> {
    let (ipr, drows) = (icons_per_row.max(1), dock_rows.max(1));
    let old = dock.as_cells();
    dock.icons_per_row = ipr;
    dock.rows = drows;
    dock.slots.clear();
    let mut out = Vec::new();
    for c in old {
        if c.col < ipr && c.row < drows {
            dock.put((c.row * ipr + c.col) as usize, c.item);
        } else {
            out.push(c.item);
        }
    }
    dock.trim();
    out
}

/// Change dock density onto one home page (preview tool): apps that no
/// longer fit go to the first free home cells; refused if home can't take
/// them. The launcher uses [`Layout::set_dock_density`], which never refuses.
pub fn set_dock_density(
    dock: &mut Dock,
    home: &mut Vec<Cell>,
    cols: u32,
    rows: u32,
    icons_per_row: u32,
    dock_rows: u32,
) -> Result<(), DensityError> {
    let mut d = dock.clone();
    let moved = remap_dock(&mut d, icons_per_row, dock_rows);
    let mut trial = home.clone();
    for item in moved {
        let p = first_free(&trial, cols, rows).ok_or(DensityError::HomeFull)?;
        trial.push(Cell { row: p.row, col: p.col, item });
    }
    *dock = d;
    *home = trial;
    Ok(())
}

// ------------------------------------------------------- reorder preview

/// What a live reorder preview replaced: the grid page and dock as they
/// were. The preview lives in the layout while a drag rests on an occupied
/// cell; [`ReorderSnap::restore`] puts it back (drag moved on, cancelled,
/// or a save that must not persist the preview).
#[derive(Debug, Clone, PartialEq)]
pub struct ReorderSnap {
    pub ws: usize,
    pub page: usize,
    pub cells: Vec<Cell>,
    pub dock: Dock,
}

impl ReorderSnap {
    pub fn restore(&self, l: &mut Layout) {
        if let Some(p) = l.workspaces.get_mut(self.ws).and_then(|w| w.pages.get_mut(self.page)) {
            p.cells = self.cells.clone();
        }
        *l.ws_dock_mut(self.ws) = self.dock.clone();
    }
}

/// Launcher3 reorder preview: with the dragged item (`from`) lifted out of
/// its cell / slot (only when it's on this page: `same_page`), push the
/// neighbours of `target` aside on the shown grid page of `ws` or in the
/// dock. Returns the snapshot to restore, or `None` (nothing changed) when
/// there's no room.
pub fn apply_reorder_preview(l: &mut Layout, ws: usize, from: &Source, same_page: bool, target: &Target, centre: Option<(f32, f32)>, cols: u32, rows: u32) -> Option<ReorderSnap> {
    let page = l.grid_index(ws)?;
    let snap = ReorderSnap { ws, page, cells: l.cells(ws).clone(), dock: l.ws_dock(ws).clone() };
    match target {
        Target::Home(at) => {
            let mut cells = snap.cells.clone();
            if let (Source::Home(sp), true) = (from, same_page) {
                cells.retain(|c| c.pos() != *sp);
            }
            let occ = with_widget_blocks(&cells, &l.page_widgets(ws), cols.max(1), None);
            let (_, mut moved) = reorder_icon(&occ, cols.max(1), rows, *at, centre)?;
            strip_widget_blocks(&mut moved);
            *l.cells_mut(ws) = moved;
        }
        Target::Dock(i) => {
            let mut dock = snap.dock.clone();
            if let Source::Dock(j) = from {
                dock.take(*j);
            }
            let at = dock.pos_of(*i);
            let (_, moved) = reorder_icon(&dock.as_cells(), dock.icons_per_row.max(1), dock.rows.max(1), at, centre)?;
            dock.set_cells(moved);
            *l.ws_dock_mut(snap.ws) = dock;
        }
        Target::Outside => return None,
    }
    Some(snap)
}

/// The layout as it should be written to disk: an applied reorder preview
/// is never saved (a kill mid-drag must not unpin the dragged app).
pub fn layout_for_save(l: &Layout, preview: Option<&ReorderSnap>) -> Layout {
    let mut out = l.clone();
    if let Some(s) = preview {
        s.restore(&mut out);
    }
    out
}

// ---------------------------------------------------------------- drop rules

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Home(Pos),
    Dock(usize),
    /// Drawer, shortcut, anywhere that keeps its item when dragged out.
    External,
}

/// One placed copy of an app, as the long-press popup's Remove sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Instance {
    Home(Pos),
    Dock(usize),
    /// Inside folder `id`.
    Folder(String),
    /// Drawer, search, suggestions: not a placed copy.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Home(Pos),
    /// Dock slot under the finger (may be == len for "after the last").
    Dock(usize),
    Outside,
}

/// Haptic the drop should play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feedback {
    Confirm,
    Reject,
}

/// Launcher3 `Workspace.mMaxDistanceForFolderCreation` as a share of the
/// icon size (phones; tablets use 0.75).
pub const FOLDER_CREATION_FACTOR: f32 = 0.55;

/// Is a finger offset `(dx, dy)` from an icon's centre close enough to make
/// or join a folder (Launcher3 `isNearAnIcon` distance test)? Outside it the
/// drag reorders instead.
pub fn within_folder_distance(offset: (f32, f32), icon: f32) -> bool {
    let max = FOLDER_CREATION_FACTOR * icon;
    offset.0 * offset.0 + offset.1 * offset.1 <= max * max
}

/// Launcher3 `ReorderAlgorithm` for a 1×1 item (icon / folder) dropped at
/// `to` on a grid of `cols`×`rows`, finger centre `centre` in cells (cell
/// (0,0)'s centre is (0.5, 0.5); `None` = the target cell's centre).
/// `cells` must not hold the dragged item (its own cell counts as free,
/// `markCellsAsUnoccupiedForView`), so a full page can be rearranged.
/// Widget block cells ([`WIDGET_BLOCK`]) never move. Returns where the item
/// lands and the other cells after the push; `None` = no room at all.
pub fn reorder_icon(cells: &[Cell], cols: u32, rows: u32, to: Pos, centre: Option<(f32, f32)>) -> Option<(Pos, Vec<Cell>)> {
    use crate::reorder::{calculate_reorder, Piece, Req, Span};
    if cols == 0 || rows == 0 {
        return None;
    }
    let block = Item::Folder(WIDGET_BLOCK.into());
    let pieces: Vec<Piece> = cells.iter().map(|c| Piece { at: Span::new(c.col as i32, c.row as i32, 1, 1), movable: c.item != block }).collect();
    let (cx, cy) = centre.unwrap_or((to.col as f32 + 0.5, to.row as f32 + 0.5));
    let req = Req { cols: cols as i32, rows: rows as i32, cx, cy, w: 1, h: 1, min_w: 1, min_h: 1 };
    match calculate_reorder(&pieces, &req) {
        Some(sol) => {
            let moved = cells.iter().zip(&sol.items).map(|(c, s)| Cell { row: s.y as u32, col: s.x as u32, item: c.item.clone() }).collect();
            Some((Pos { row: sol.at.y as u32, col: sol.at.x as u32 }, moved))
        }
        // Fallback (should not happen when a cell is free): nearest free cell.
        None => nearest_free(cells, cols, rows, to).map(|p| (p, cells.to_vec())),
    }
}

/// Apply a drop. On `Reject` nothing changes and the icon springs back.
/// Home and dock are both grids (Launcher3 `Workspace` / `Hotseat` are
/// `CellLayout`s): a drop on an occupied cell pushes the others aside
/// ([`reorder_icon`]); a grid with no room rejects (no swap-out).
pub fn drop_item(
    layout_home: &mut Vec<Cell>,
    dock: &mut Dock,
    cols: u32,
    rows: u32,
    item: Item,
    from: Source,
    to: Target,
) -> Feedback {
    drop_item_at(layout_home, dock, cols, rows, item, from, to, None)
}

/// [`drop_item`] with the finger's centre in cells of the target grid (for
/// the push direction; `None` = the target cell's centre).
#[allow(clippy::too_many_arguments)]
pub fn drop_item_at(
    layout_home: &mut Vec<Cell>,
    dock: &mut Dock,
    cols: u32,
    rows: u32,
    item: Item,
    from: Source,
    to: Target,
    centre: Option<(f32, f32)>,
) -> Feedback {
    let mut home = layout_home.clone();
    let mut d = dock.clone();
    // Lift the item off its source (a dock slot stays as a gap).
    match &from {
        Source::Home(p) => home.retain(|c| c.pos() != *p),
        Source::Dock(i) => {
            d.take(*i);
        }
        _ => {}
    }
    let ok = match to {
        Target::Outside => false,
        Target::Home(p) => match reorder_icon(&home, cols, rows, p, centre) {
            Some((at, moved)) => {
                home = moved;
                home.push(Cell { row: at.row, col: at.col, item });
                true
            }
            None => false,
        },
        Target::Dock(i) if i >= d.capacity() => false,
        Target::Dock(i) if d.get(i).is_none() => {
            d.put(i, item);
            true
        }
        Target::Dock(i) => {
            let dc = d.icons_per_row.max(1);
            let at = d.pos_of(i);
            match reorder_icon(&d.as_cells(), dc, d.rows.max(1), at, centre) {
                Some((at, mut moved)) => {
                    moved.push(Cell { row: at.row, col: at.col, item });
                    d.set_cells(moved);
                    true
                }
                None => false,
            }
        }
    };
    if ok {
        *layout_home = home;
        *dock = d;
        Feedback::Confirm
    } else {
        Feedback::Reject
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn load_maps_old_lowdown_ids() {
        // migration alias test: pre-rename widget id and home pref key.
        let dir = std::env::temp_dir().join(format!("tang-lowdown-alias-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("layout.toml");
        let mut l = Layout::default();
        l.widgets.push(HostedWidget { id: -2, provider: TANG_LOWDOWN.into(), rows: 1, min_rows: 1, at: None, cols: 4, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 });
        l.home.lowdown = false;
        let text = toml::to_string(&l).unwrap().replace(TANG_LOWDOWN, TANG_LOWDOWN_OLD).replace("lowdown = false", "glance = false");
        assert!(text.contains("tang:glance") && text.contains("glance = false"));
        std::fs::write(&path, text).unwrap();
        let back = Layout::load(&path, &Config::default()).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(back.widgets.iter().any(|w| w.provider == TANG_LOWDOWN));
        assert!(!back.widgets.iter().any(|w| w.provider == TANG_LOWDOWN_OLD));
        assert!(!back.home.lowdown);
        assert!(!toml::to_string(&back).unwrap().contains("glance"));
    }
    #[test]
    fn take_from_folder_removes_the_app_and_dissolves_a_pair() {
        let (a, b, c) = (AppId("a".into()), AppId("b".into()), AppId("c".into()));
        let mut l = Layout::default();
        let f = l.make_folder("Gang", vec![a.clone(), b.clone(), c.clone()]);
        l.take_from_folder(&f, &a);
        assert_eq!(l.folder(&f).unwrap().apps, vec![b.clone(), c.clone()]);
        l.take_from_folder(&f, &b);
        assert!(l.folder(&f).is_none(), "a one-app folder dissolves");
    }
    #[test]
    fn remove_instance_takes_only_the_pressed_copy() {
        let a = AppId("a".into());
        let mut l = Layout::default();
        let ws = l.default_workspace();
        assert!(l.pin_home(&a, 4, 4));
        assert!(l.pin_dock(l.default_workspace(), &a));
        let pos = l.cells(ws)[0].pos();
        // Wrong slot / wrong cell: nothing changes.
        assert!(!l.remove_instance(ws, &a, &Instance::Dock(3)));
        assert!(!l.remove_instance(ws, &a, &Instance::Home(Pos { row: pos.row + 1, col: pos.col })));
        assert!(l.holds_instance(ws, &a, &Instance::Home(pos)));
        // Home copy goes, dock copy stays.
        assert!(l.remove_instance(ws, &a, &Instance::Home(pos)));
        assert!(!l.on_home(&a) && l.in_dock(l.default_workspace(), &a));
        // Dock copy by its slot.
        assert!(l.pin_home(&a, 4, 4));
        let slot = l.dock().slots.iter().position(|s| s.as_ref() == Some(&Item::App(a.clone()))).unwrap();
        assert!(l.remove_instance(ws, &a, &Instance::Dock(slot)));
        assert!(l.on_home(&a) && !l.in_dock(l.default_workspace(), &a));
        // No instance (drawer / search): nothing to remove.
        assert!(!l.holds_instance(ws, &a, &Instance::None));
        assert!(!l.remove_instance(ws, &a, &Instance::None));
        assert!(l.on_home(&a));
    }

    #[test]
    fn remove_instance_in_folder_leaves_other_copies_and_dissolves() {
        let (a, b, c) = (AppId("a".into()), AppId("b".into()), AppId("c".into()));
        let mut l = Layout::default();
        let ws = l.default_workspace();
        assert!(l.pin_home(&a, 4, 4));
        let f = l.make_folder("F", vec![a.clone(), b.clone(), c.clone()]);
        l.cells_mut(ws).push(Cell { row: 2, col: 2, item: Item::Folder(f.clone()) });
        // Only the folder entry goes; the home copy of `a` stays.
        assert!(l.remove_instance(ws, &a, &Instance::Folder(f.clone())));
        assert_eq!(l.folder(&f).unwrap().apps, vec![b.clone(), c.clone()]);
        assert!(l.on_home(&a));
        assert!(!l.remove_instance(ws, &a, &Instance::Folder(f.clone())));
        // Down to one app: the folder dissolves into it in place.
        assert!(l.remove_instance(ws, &b, &Instance::Folder(f.clone())));
        assert!(l.folder(&f).is_none());
        assert!(l.cells(ws).iter().any(|x| x.pos() == Pos { row: 2, col: 2 } && x.item == Item::App(c.clone())));
    }

    #[test]
    fn launch_bounds_prefer_the_nearest_icon() {
        let icons = [[10.0, 100.0, 48.0, 48.0], [10.0, 600.0, 48.0, 48.0]];
        assert_eq!(launch_bounds(&icons, 620.0, 48.0, 400.0, 2.0), [20, 1200, 116, 1296]);
        // Fractional edges grow outward.
        assert_eq!(launch_bounds(&[[1.3, 2.3, 10.0, 10.0]], 7.0, 48.0, 400.0, 1.0), [1, 2, 12, 13]);
    }

    #[test]
    fn launch_bounds_fall_back_to_the_row() {
        // No icon, or only one far from the tap.
        assert_eq!(launch_bounds(&[], 100.0, 48.0, 400.0, 1.0), [0, 76, 400, 124]);
        assert_eq!(launch_bounds(&[[0.0, 600.0, 48.0, 48.0]], 100.0, 48.0, 400.0, 1.0), [0, 76, 400, 124]);
    }

    #[test]
    fn launch_bounds_clip_and_empty() {
        assert_eq!(launch_bounds(&[[-10.0, -4.0, 48.0, 48.0]], 20.0, 48.0, 400.0, 1.0), [0, 0, 38, 44]);
        assert_eq!(launch_bounds(&[[0.0, 0.0, 0.0, 0.0]], 0.0, 0.0, 400.0, 1.0), [0; 4]);
    }

    use super::*;
    use crate::Workspace;

    #[test]
    fn icon_labels_default_off_and_persist() {
        // A file written before the setting existed loads with labels hidden.
        let old: Layout = toml::from_str("schema = 2\n[home]\nhaptics = false\n").unwrap();
        assert!(!old.home.labels);
        assert!(old.home.drawer_labels);
        assert!(!old.home.haptics);
        let mut l = old.clone();
        l.home.labels = true;
        let back: Layout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert!(back.home.labels);
    }

    fn app(s: &str) -> Item {
        Item::App(s.into())
    }
    fn cell(r: u32, c: u32, s: &str) -> Cell {
        Cell { row: r, col: c, item: app(s) }
    }

    #[test]
    fn tang_widget_ids_are_negative_and_unique() {
        let mut l = Layout::default();
        assert_eq!(l.next_tang_id(), -1);
        l.widgets.push(HostedWidget { id: -1, provider: TANG_WORDMARK.into(), rows: 1, min_rows: 1, at: None, cols: 0, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 });
        l.widgets.push(HostedWidget { id: 9, provider: "a/.B".into(), rows: 1, min_rows: 1, at: None, cols: 0, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 });
        assert_eq!(l.next_tang_id(), -2);
        assert!(l.widgets[0].is_tang() && !l.widgets[1].is_tang());
    }

    #[test]
    fn stacked_widgets_get_grid_slots_and_keep_the_look() {
        let mut l = Layout::default();
        let page = l.grid_page_id(0);
        let cells = l.cells_mut(0);
        cells.clear();
        cells.push(Cell { row: 0, col: 0, item: Item::App("a".into()) });
        cells.push(Cell { row: 1, col: 3, item: Item::App("b".into()) });
        let w = |id: i32, p: &str, rows: u8, at: Option<Pos>, cols: u8| HostedWidget { id, provider: p.into(), rows, min_rows: 1, at, cols, page: page.clone(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 };
        l.widgets.push(w(-1, TANG_WORDMARK, 2, None, 0));
        l.widgets.push(w(-2, TANG_LOWDOWN, 1, None, 0));
        l.widgets.push(w(7, "a/.B", 1, Some(Pos { row: 2, col: 0 }), 2));
        // 10 grid rows, 4 cols: stack 3 rows on top; pins + placed widget
        // used 3 rows, drawn above the dock (shift 4) → rows 7..=9 now.
        assert!(l.place_stacked_widgets(4, 10));
        assert_eq!((l.widgets[0].at, l.widgets[0].cols, l.widgets[0].rows), (Some(Pos { row: 0, col: 0 }), 4, 2));
        assert_eq!((l.widgets[1].at, l.widgets[1].cols), (Some(Pos { row: 2, col: 0 }), 4));
        assert_eq!(l.widgets[2].at, Some(Pos { row: 9, col: 0 }));
        let rows: Vec<u32> = l.cells(0).iter().map(|c| c.row).collect();
        assert_eq!(rows, vec![7, 8]);
        // Nothing overlaps, and the grid now fills every row (no shift).
        let blocked = with_widget_blocks(l.cells(0), &l.page_widgets(0), 4, None);
        let uniq: BTreeSet<Pos> = blocked.iter().map(Cell::pos).collect();
        assert_eq!(uniq.len(), blocked.len());
        assert_eq!(fill_shift(&blocked, 10), 0);
        // Second run: nothing left to place.
        let before = l.clone();
        assert!(!l.place_stacked_widgets(4, 10));
        assert_eq!(l, before);
        // It survives a TOML round trip (serde unchanged).
        let back: Layout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back.widgets, l.widgets);
    }

    #[test]
    fn stacked_widgets_clamp_like_the_old_stack_and_run_once() {
        let mut l = Layout::default();
        let page = l.grid_page_id(0);
        l.cells_mut(0).clear();
        l.cells_mut(0).push(Cell { row: 0, col: 0, item: Item::App("a".into()) });
        let w = |id: i32, p: &str, rows: u8, pg: &str| HostedWidget { id, provider: p.into(), rows, min_rows: rows, at: None, cols: 0, page: pg.into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 };
        // Lowdown stored at 3 rows (over its cap of 2); then an app widget that
        // only partly fits; then one with no room; one on another page.
        l.widgets.push(w(-1, TANG_LOWDOWN, 3, &page));
        l.widgets.push(w(5, "a/.B", 4, &page));
        l.widgets.push(w(6, "a/.C", 2, &page));
        l.widgets.push(w(7, "a/.D", 1, "elsewhere"));
        // 6 rows: lowdown 2, app widget 3 (keeps one row), the last stays stacked.
        assert!(l.place_stacked_widgets(4, 6));
        assert_eq!((l.widgets[0].at, l.widgets[0].rows, l.widgets[0].min_rows), (Some(Pos { row: 0, col: 0 }), 2, 2));
        assert_eq!((l.widgets[1].at, l.widgets[1].rows), (Some(Pos { row: 2, col: 0 }), 3));
        assert_eq!(l.widgets[2].at, None);
        assert_eq!(l.widgets[3].at, None);
        // The pin stays inside the grid, right above the dock.
        assert_eq!(l.cells(0)[0].row, 5);
        assert!(out_of_bounds(l.cells(0), 4, 6).is_empty());
        // Leftover at: None widgets never re-trigger it.
        assert!(l.stack_placed);
        let before = l.clone();
        assert!(!l.place_stacked_widgets(4, 6));
        assert_eq!(l, before);
    }

    #[test]
    fn legacy_toml_without_positions_parses_and_migrates() {
        let mut l = Layout::default();
        let page = l.grid_page_id(0);
        l.widgets.push(HostedWidget { id: -1, provider: TANG_WORDMARK.into(), rows: 2, min_rows: 1, at: None, cols: 0, page, ws: None, min_cols: 0, max_cols: 0, max_rows: 0 });
        let mut text = toml::to_string(&l).unwrap();
        // An old file: no `at`, `cols` or `stack_placed` keys at all.
        text = text.lines().filter(|x| !x.starts_with("stack_placed") && !x.starts_with("cols =") && !x.starts_with("[widget.at]") && !x.starts_with("row =") && !x.starts_with("col =")).collect::<Vec<_>>().join("\n");
        let mut old: Layout = toml::from_str(&text).unwrap();
        assert!(!old.stack_placed && old.widgets[0].at.is_none());
        assert!(old.place_stacked_widgets(4, 10));
        assert_eq!(old.widgets[0].at, Some(Pos { row: 0, col: 0 }));
        let back: Layout = toml::from_str(&toml::to_string(&old).unwrap()).unwrap();
        assert!(back.stack_placed);
        assert_eq!(back.widgets, old.widgets);
    }

    #[test]
    fn fit_is_about_twelve_on_a_pixel() {
        assert_eq!(fit_columns(412.0), 12);
        assert_eq!(fit_columns(100.0), MIN_COLUMNS);
        assert_eq!(clamp_columns(20, 412.0), 12);
        assert_eq!(clamp_columns(2, 412.0), 4);
    }

    #[test]
    fn icon_sizes_clamp() {
        // Design proportion: key (icon + 12) ≈ 71% of the cell.
        assert_eq!(grid_icon(84.0), 38.0);
        assert_eq!(grid_icon(100.0), 50.0);
        assert_eq!(grid_icon(130.0), 72.0);
        assert_eq!(grid_icon(20.0), 24.0);
        assert_eq!(grid_icon(45.0), 24.0);
        assert_eq!(dock_icon(80.0), 48.0);
        assert_eq!(dock_icon(10.0), 24.0);
        for n in [2, 4, 6, 8, 10, 12, 16, 18, 20, 24, 32, 36, 40, 48, 64] {
            assert!(allowed_size(n), "{n}");
        }
        for n in [14, 22, 28, 44, 56, 60] {
            assert!(!allowed_size(n), "{n}");
        }
        assert_eq!(snap_size(56.0), 48.0);
        assert_eq!(snap_size(30.0), 24.0);
    }

    #[test]
    fn rows_fill_between_top_region_and_dock() {
        assert_eq!(home_rows(200.0, 700.0, 96.0), 5);
        assert_eq!(home_rows(700.0, 200.0, 96.0), 0);
    }

    #[test]
    fn labels_full_then_ellipsis_then_none() {
        let fits = |s: &str| s.chars().count() <= 6;
        assert_eq!(grid_label("Maps", 60.0, fits), Label::Full("Maps".into()));
        assert_eq!(grid_label("Keep Notes", 60.0, fits), Label::Truncated("Keep…".into()));
        assert_eq!(grid_label("Bitwarden", 60.0, fits), Label::Truncated("Bitwa…".into()));
        assert_eq!(grid_label("Bitwarden", 60.0, |s: &str| s.chars().count() <= 1), Label::None);
        assert_eq!(grid_label("Maps", 39.0, fits), Label::None);
    }

    #[test]
    fn migration_from_config() {
        let mut cfg = Config::default();
        cfg.workspaces = vec![Workspace { name: "main".into(), apps: (0..7).map(|i| format!("p/{i}").as_str().into()).collect() }];
        cfg.dock = vec!["d/a".into(), "d/b".into()];
        let l = Layout::migrate(&cfg);
        assert_eq!(l.workspaces.len(), 1);
        assert_eq!(l.workspaces[0].name, "Home");
        assert!(l.workspaces[0].default);
        assert_eq!(l.workspaces[0].pages[0].cells[5], cell(1, 0, "p/5"));
        assert_eq!(l.workspaces[0].pages[0].id, "home");
        assert_eq!(l.dock().slots, slots(&["d/a", "d/b"]));
        assert_eq!(l.dock().icons_per_row, DEFAULT_DOCK_ICONS);
    }

    #[test]
    fn missing_file_migrates_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("layout.toml");
        let mut cfg = Config::default();
        cfg.workspaces[0].apps = vec!["a/A".into()];
        let l = Layout::load(&p, &cfg).unwrap();
        l.save(&p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("schema = 3"), "{text}");
        assert!(text.contains("[[workspace]]"), "{text}");
        assert_eq!(Layout::load(&p, &Config::default()).unwrap(), l);
    }

    #[test]
    fn future_schema_is_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("layout.toml");
        let src = "schema = 9\nmystery = true\n";
        std::fs::write(&p, src).unwrap();
        let l = Layout::load(&p, &Config::default()).unwrap();
        assert!(l.read_only);
        l.save(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), src);
    }

    #[test]
    fn column_reflow_keeps_reading_order_and_reports_overflow() {
        let cells = vec![cell(0, 0, "a"), cell(0, 4, "b"), cell(1, 2, "c")];
        let ok = reflow(&cells, 4, 2).unwrap();
        assert_eq!(ok, vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(0, 2, "c")]);
        let err = reflow(&cells, 4, 0).unwrap_err();
        assert_eq!(err.dropped.len(), 3);
        let err = reflow(&(0..9).map(|i| cell(0, i, &i.to_string())).collect::<Vec<_>>(), 4, 2).unwrap_err();
        assert_eq!(err.dropped, vec![app("8")]);
    }

    #[test]
    fn lowering_dock_moves_rightmost_to_home() {
        let mut dock = Dock { icons_per_row: 5, rows: 1, slots: slots(&["a", "b", "c", "d", "e"]) };
        let mut home = vec![cell(0, 0, "x")];
        set_dock_density(&mut dock, &mut home, 4, 2, 3, 1).unwrap();
        assert_eq!(dock.slots, slots(&["a", "b", "c"]));
        assert_eq!(home, vec![cell(0, 0, "x"), cell(0, 1, "d"), cell(0, 2, "e")]);
    }

    #[test]
    fn dock_column_change_keeps_row_and_col() {
        // 2 rows of 5 with gaps → 4 per row: (1,0) stays (1,0), (1,2) stays.
        let mut dock = Dock { icons_per_row: 5, rows: 2, slots: slots(&["a", "", "c", "", "e", "f", "", "h", "", "j"]) };
        let out = remap_dock(&mut dock, 4, 2);
        assert_eq!(out, vec![app("e"), app("j")]);
        assert_eq!(dock.get(0), Some(&app("a")));
        assert_eq!(dock.get(2), Some(&app("c")));
        assert_eq!(dock.get(4), Some(&app("f")));
        assert_eq!(dock.get(6), Some(&app("h")));
        assert_eq!(dock.len(), 4);
        // Back to 5 wide: positions unchanged (nothing re-packed).
        let out = remap_dock(&mut dock, 5, 2);
        assert!(out.is_empty());
        assert_eq!(dock.get(5), Some(&app("f")));
        assert_eq!(dock.get(7), Some(&app("h")));
    }

    #[test]
    fn dock_shrink_overflows_right_never_unpins() {
        let mut l = Layout::default();
        let ws = l.default_workspace();
        let gi = l.grid_index(ws).unwrap();
        // Shown page full (2×2), nothing to its right.
        *l.cells_mut(ws) = (0..4).map(|i| cell(i / 2, i % 2, &format!("h{i}"))).collect();
        *l.dock_mut() = Dock { icons_per_row: 5, rows: 1, slots: slots(&["a", "b", "c", "d", "e"]) };
        let n_pages = l.workspaces[ws].pages.len();
        let new = l.set_dock_density(ws, 2, 2, 3, 1);
        assert_eq!(new.len(), 1);
        assert_eq!(l.workspaces[ws].pages.len(), n_pages + 1);
        let right = &l.workspaces[ws].pages[gi + 1];
        assert!(right.is_grid());
        assert_eq!(right.cells, vec![cell(0, 0, "d"), cell(0, 1, "e")]);
        assert_eq!(l.dock().len(), 3);
    }

    #[test]
    fn dock_shrink_fills_existing_right_page_first() {
        let mut l = Layout::default();
        let ws = l.default_workspace();
        let gi = l.grid_index(ws).unwrap();
        *l.cells_mut(ws) = (0..3).map(|i| cell(i / 2, i % 2, &format!("h{i}"))).collect();
        let at = l.workspaces[ws].insert_grid_after(gi);
        l.workspaces[ws].pages[at].cells = vec![cell(0, 0, "r")];
        *l.dock_mut() = Dock { icons_per_row: 4, rows: 1, slots: slots(&["a", "b", "c", "d"]) };
        let new = l.set_dock_density(ws, 2, 2, 2, 1);
        assert!(new.is_empty());
        assert_eq!(l.workspaces[ws].pages[gi].cells.last(), Some(&cell(1, 1, "c")));
        assert_eq!(l.workspaces[ws].pages[at].cells, vec![cell(0, 0, "r"), cell(0, 1, "d")]);
    }

    #[test]
    fn lowering_dock_refused_when_home_full() {
        let mut dock = Dock { icons_per_row: 5, rows: 1, slots: slots(&["a", "b", "c", "d", "e"]) };
        let mut home: Vec<Cell> = (0..4).map(|i| cell(0, i, &format!("h{i}"))).collect();
        let before = (dock.clone(), home.clone());
        assert_eq!(set_dock_density(&mut dock, &mut home, 4, 1, 4, 1), Err(DensityError::HomeFull));
        assert_eq!((dock, home), before);
    }

    #[test]
    fn raising_dock_adds_room() {
        let mut dock = Dock { icons_per_row: 3, rows: 1, slots: slots(&["a", "b", "c"]) };
        let mut home = vec![];
        set_dock_density(&mut dock, &mut home, 4, 4, 3, 2).unwrap();
        assert!(dock.has_room());
        assert!(home.is_empty());
    }

    #[test]
    fn reorder_preview_restores_and_is_never_saved() {
        let mut l = Layout::default();
        let ws = l.default_workspace();
        *l.cells_mut(ws) = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(0, 2, "c")];
        let orig = l.clone();
        // Drag "a" and rest on "b": neighbours slide, "a" is lifted out.
        let snap = apply_reorder_preview(&mut l, ws, &Source::Home(Pos { row: 0, col: 0 }), true, &Target::Home(Pos { row: 0, col: 1 }), None, 4, 4).expect("room");
        assert!(!l.cells(ws).iter().any(|c| c.item == app("a")));
        assert_ne!(l, orig);
        // A save mid-preview writes the real layout.
        assert_eq!(layout_for_save(&l, Some(&snap)), orig);
        // Cancel (HOME / lock): restore puts everything back.
        snap.restore(&mut l);
        assert_eq!(l, orig);
    }

    #[test]
    fn dock_reorder_preview_restores() {
        let mut l = Layout::default();
        *l.dock_mut() = Dock { icons_per_row: 4, rows: 1, slots: slots(&["a", "b", "c", "d"]) };
        let ws = l.default_workspace();
        let orig = l.clone();
        let snap = apply_reorder_preview(&mut l, ws, &Source::Dock(0), true, &Target::Dock(2), None, 4, 4).expect("room");
        assert!(!l.dock().contains(&app("a")));
        assert_eq!(l.dock().len(), 3);
        assert_eq!(layout_for_save(&l, Some(&snap)).dock(), orig.dock());
        snap.restore(&mut l);
        assert_eq!(l, orig);
    }

    #[test]
    fn app_dropped_in_open_folder_lands_in_finger_slot() {
        let id = |s: &str| AppId::from(s);
        let mut f = Folder { id: "f".into(), name: "F".into(), apps: vec![id("a"), id("b"), id("c")] };
        f.insert_app(id("x"), Some(1));
        assert_eq!(f.apps, vec![id("a"), id("x"), id("b"), id("c")]);
        f.insert_app(id("y"), Some(99));
        assert_eq!(f.apps.last(), Some(&id("y")));
        f.insert_app(id("z"), None);
        assert_eq!(f.apps.last(), Some(&id("z")));
        f.insert_app(id("x"), Some(0));
        assert_eq!(f.apps[0], id("x"));
        assert_eq!(f.apps.iter().filter(|a| **a == id("x")).count(), 1);
    }

    fn slots(v: &[&str]) -> Vec<Option<Item>> {
        v.iter().map(|s| (!s.is_empty()).then(|| app(s))).collect()
    }

    #[test]
    fn drop_on_free_home_cell_lands_there() {
        let mut home = vec![cell(1, 1, "x")];
        let mut dock = Dock::default();
        let f = drop_item(&mut home, &mut dock, 4, 4, app("n"), Source::External, Target::Home(Pos { row: 3, col: 2 }));
        assert_eq!(f, Feedback::Confirm);
        assert_eq!(home, vec![cell(1, 1, "x"), cell(3, 2, "n")]);
    }

    #[test]
    fn seed_never_pins_under_placed_widgets() {
        let mut l = Layout::default();
        let ranked: Vec<AppId> = (0..20).map(|i| AppId(format!("p{i}/.A"))).collect();
        assert!(l.seed(&ranked, 5, 6));
        let ws = l.default_workspace();
        let page = l.grid_page_id(ws);
        let widgets: Vec<HostedWidget> = l.widgets.iter().filter(|w| w.at.is_some() && l.widget_on(w, ws, &page)).cloned().collect();
        let covered: Vec<Pos> = widgets.iter().flat_map(|w| w.covered(5)).collect();
        for c in l.cells(ws) {
            assert!(!covered.contains(&c.pos()), "pin at {:?} under a widget ({covered:?})", c.pos());
        }
        assert!(!l.cells(ws).is_empty());
    }

    #[test]
    fn drop_on_occupied_home_cell_pushes_neighbours() {
        // Row A B C D (+ a free cell at the end); E dropped on B, finger
        // a little left of B's centre: B C D shift right, E takes B's cell.
        let mut home = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(0, 2, "c"), cell(0, 3, "d")];
        let mut dock = Dock::default();
        let f = drop_item_at(&mut home, &mut dock, 5, 1, app("e"), Source::External, Target::Home(Pos { row: 0, col: 1 }), Some((1.3, 0.5)));
        assert_eq!(f, Feedback::Confirm);
        let at = |s: &str| home.iter().find(|c| c.item == app(s)).unwrap().pos();
        assert_eq!(at("e"), Pos { row: 0, col: 1 });
        assert_eq!(at("a"), Pos { row: 0, col: 0 });
        assert_eq!((at("b").col, at("c").col, at("d").col), (2, 3, 4));
    }

    #[test]
    fn full_page_can_be_rearranged() {
        // 2x2 full page: top-left moved to bottom-right. Its own cell is free.
        let mut home = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(1, 0, "c"), cell(1, 1, "d")];
        let mut dock = Dock::default();
        let f = drop_item(&mut home, &mut dock, 2, 2, app("a"), Source::Home(Pos { row: 0, col: 0 }), Target::Home(Pos { row: 1, col: 1 }));
        assert_eq!(f, Feedback::Confirm);
        assert_eq!(home.len(), 4);
        assert_eq!(home.iter().find(|c| c.item == app("a")).unwrap().pos(), Pos { row: 1, col: 1 });
        let uniq: BTreeSet<Pos> = home.iter().map(Cell::pos).collect();
        assert_eq!(uniq.len(), 4);
    }

    #[test]
    fn widget_blocks_never_move_for_an_icon() {
        let w = HostedWidget { id: 1, provider: "a/.W".into(), rows: 1, min_rows: 1, at: Some(Pos { row: 0, col: 0 }), cols: 2, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 };
        let occ = with_widget_blocks(&[cell(0, 2, "x")], &[w], 3, None);
        let (at, moved) = reorder_icon(&occ, 3, 2, Pos { row: 0, col: 1 }, None).unwrap();
        assert!(at.row == 1 || at.col == 2, "{at:?}");
        for c in moved.iter().filter(|c| c.item == Item::Folder(WIDGET_BLOCK.into())) {
            assert_eq!(c.row, 0);
            assert!(c.col < 2);
        }
    }

    #[test]
    fn drop_on_full_home_or_outside_rejects() {
        let mut home = vec![cell(0, 0, "x")];
        let mut dock = Dock::default();
        assert_eq!(drop_item(&mut home, &mut dock, 1, 1, app("n"), Source::External, Target::Home(Pos { row: 0, col: 0 })), Feedback::Reject);
        assert_eq!(drop_item(&mut home, &mut dock, 4, 4, app("n"), Source::External, Target::Outside), Feedback::Reject);
        assert_eq!(home, vec![cell(0, 0, "x")]);
    }

    #[test]
    fn dock_removal_leaves_a_gap() {
        let mut home = vec![];
        let mut dock = Dock { icons_per_row: 5, rows: 1, slots: slots(&["a", "b", "c", "d", "e"]) };
        let f = drop_item(&mut home, &mut dock, 4, 4, app("c"), Source::Dock(2), Target::Home(Pos { row: 0, col: 0 }));
        assert_eq!(f, Feedback::Confirm);
        assert_eq!(dock.slots, slots(&["a", "b", "", "d", "e"]));
        assert_eq!(home, vec![cell(0, 0, "c")]);
    }

    #[test]
    fn drop_on_empty_dock_slot_lands_in_that_slot() {
        let mut home = vec![cell(0, 0, "n")];
        let mut dock = Dock { icons_per_row: 5, rows: 1, slots: slots(&["a", "b"]) };
        let f = drop_item(&mut home, &mut dock, 4, 4, app("n"), Source::Home(Pos { row: 0, col: 0 }), Target::Dock(4));
        assert_eq!(f, Feedback::Confirm);
        assert_eq!(dock.slots, slots(&["a", "b", "", "", "n"]));
        assert!(home.is_empty());
    }

    #[test]
    fn drop_on_occupied_dock_slot_pushes_like_a_grid_row() {
        let mut home = vec![];
        let mut dock = Dock { icons_per_row: 4, rows: 1, slots: slots(&["a", "b", "c"]) };
        let f = drop_item_at(&mut home, &mut dock, 4, 4, app("n"), Source::External, Target::Dock(1), Some((1.3, 0.5)));
        assert_eq!(f, Feedback::Confirm);
        assert_eq!(dock.slots, slots(&["a", "n", "b", "c"]));
    }

    #[test]
    fn full_dock_rejects_and_nothing_moves_to_home() {
        let mut home = vec![cell(2, 3, "n")];
        let mut dock = Dock { icons_per_row: 2, rows: 1, slots: slots(&["a", "b"]) };
        let before = (home.clone(), dock.clone());
        assert_eq!(drop_item(&mut home, &mut dock, 4, 4, app("n"), Source::Home(Pos { row: 2, col: 3 }), Target::Dock(1)), Feedback::Reject);
        assert_eq!((home, dock), before);
        // Reordering inside a full dock still works (its own slot is free).
        let mut home = vec![];
        let mut dock = Dock { icons_per_row: 3, rows: 1, slots: slots(&["a", "b", "c"]) };
        assert_eq!(drop_item(&mut home, &mut dock, 4, 4, app("a"), Source::Dock(0), Target::Dock(2)), Feedback::Confirm);
        assert_eq!(dock.len(), 3);
        assert_eq!(dock.get(2), Some(&app("a")));
    }

    #[test]
    fn drawer_drop_onto_full_dock_rejects() {
        let mut home = vec![cell(0, 0, "x")];
        let mut dock = Dock { icons_per_row: 1, rows: 1, slots: slots(&["a"]) };
        assert_eq!(drop_item(&mut home, &mut dock, 1, 1, app("n"), Source::External, Target::Dock(0)), Feedback::Reject);
        assert_eq!(dock.slots, slots(&["a"]));
    }

    #[test]
    fn schema_2_packed_dock_reads_as_slots_and_writes_cells() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("layout.toml");
        std::fs::write(&p, "schema = 2\n\n[[workspace]]\nid = \"home\"\nname = \"Home\"\norder = 0\ndefault = true\n\n[dock]\nicons_per_row = 5\nrows = 1\nslots = [{ app = \"a/A\" }, { app = \"b/B\" }]\n").unwrap();
        let mut l = Layout::load(&p, &Config::default()).unwrap();
        assert_eq!(l.schema, SCHEMA);
        assert_eq!(l.dock().slots, slots(&["a/A", "b/B"]));
        l.dock_mut().take(0);
        l.save(&p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("[[workspace.dock.cell]]") && !text.contains("slots"), "{text}");
        let back = Layout::load(&p, &Config::default()).unwrap();
        assert_eq!(back.dock().slots, slots(&["", "b/B"]));
    }

    #[test]
    fn global_dock_moves_into_every_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("layout.toml");
        let ws = |id: &str, d: bool| format!("[[workspace]]\nid = \"{id}\"\nname = \"{id}\"\norder = 0\ndefault = {d}\n\n");
        let text = format!("schema = {SCHEMA}\n\n{}{}[dock]\nicons_per_row = 4\nrows = 1\n\n[[dock.cell]]\nslot = 1\napp = \"a/A\"\n", ws("home", true), ws("work", false));
        std::fs::write(&p, text).unwrap();
        let mut l = Layout::load(&p, &Config::default()).unwrap();
        assert!(l.legacy_dock.is_none());
        for w in &l.workspaces {
            assert_eq!(w.dock.slots, slots(&["", "a/A"]), "{}", w.id);
            assert_eq!(w.dock.icons_per_row, 4);
        }
        // Independent from now on, and the global table is gone on disk.
        l.workspaces[1].dock.take(1);
        l.save(&p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("\n[dock]") && !text.contains("\n[[dock.cell]]"), "{text}");
        let back = Layout::load(&p, &Config::default()).unwrap();
        assert_eq!(back.workspaces[0].dock.slots, slots(&["", "a/A"]));
        assert!(back.workspaces[1].dock.is_empty());
    }

    #[test]
    fn old_layout_with_dock_suggestions_still_loads() {
        // Dock suggestions were removed; layouts saved before that carry
        // `suggestions = true` under [home] and must still load.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("layout.toml");
        let mut l = Layout::load(&p, &Config::default()).unwrap();
        l.dock_mut().slots = slots(&["d/a"]);
        l.save(&p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("[home]"), "{text}");
        let text = text.replacen("[home]\n", "[home]\nsuggestions = true\n", 1);
        std::fs::write(&p, &text).unwrap();
        let back = Layout::load(&p, &Config::default()).unwrap();
        assert_eq!(back.dock().slots, slots(&["d/a"]));
        back.save(&p).unwrap();
        assert!(!std::fs::read_to_string(&p).unwrap().contains("suggestions"));
    }

    #[test]
    fn seed_fills_once_then_never_again() {
        let mut l = Layout::migrate(&Config::default());
        let ranked: Vec<AppId> = (0..20).map(|i| format!("p/{i}").as_str().into()).collect();
        assert!(l.seed(&ranked, 4, 5));
        assert_eq!(l.dock().slots.len(), 5);
        assert_eq!(l.cells(0).len(), 8);
        assert_eq!(l.cells(0)[0], cell(0, 0, "p/5"));
        l.unpin(l.default_workspace(), &"p/0".into());
        l.cells_mut(0).clear();
        l.dock_mut().slots.clear();
        assert!(!l.seed(&ranked, 4, 5));
        assert!(l.dock().slots.is_empty());
    }

    #[test]
    fn pin_and_unpin() {
        let mut l = Layout::migrate(&Config::default());
        let a: AppId = "a/A".into();
        assert!(l.pin_home(&a, 4, 1));
        assert!(l.pin_dock(l.default_workspace(), &a));
        assert!(!l.pin_dock(l.default_workspace(), &a));
        assert!(l.on_home(&a) && l.in_dock(l.default_workspace(), &a));
        l.unpin(l.default_workspace(), &a);
        assert!(!l.on_home(&a) && !l.in_dock(l.default_workspace(), &a));
    }

    #[test]
    fn shortcut_cells_round_trip() {
        let mut l = Layout::migrate(&Config::default());
        let sc = Item::Shortcut(PinnedShortcut { app: "a/A".into(), id: "compose".into(), label: "Compose".into() });
        l.cells_mut(0).push(Cell { row: 0, col: 1, item: sc.clone() });
        let text = toml::to_string_pretty(&l).unwrap();
        let back: Layout = toml::from_str(&text).unwrap();
        assert_eq!(back.cells(0)[0].item, sc, "{text}");
    }

    #[test]
    fn fit_into_keeps_fitting_pins_still() {
        let cells = vec![cell(0, 0, "a"), cell(0, 2, "b"), cell(3, 1, "c")];
        let ok = fit_into(&cells, 4, 2).unwrap();
        assert_eq!(ok, vec![cell(0, 0, "a"), cell(0, 2, "b"), cell(0, 1, "c")]);
        let err = fit_into(&cells, 1, 1).unwrap_err();
        assert_eq!(err.kept, vec![cell(0, 0, "a")]);
        assert_eq!(err.dropped, vec![app("b"), app("c")]);
    }

    #[test]
    fn grid_fills_upward() {
        assert_eq!(fill_shift(&[cell(0, 0, "a"), cell(1, 3, "b")], 5), 3);
        assert_eq!(fill_shift(&[], 5), 5);
        assert_eq!(grid_gap(5), 10.0);
        assert_eq!(grid_gap(7), 6.0);
    }

    #[test]
    fn widgets_round_trip() {
        let mut l = Layout::migrate(&Config::default());
        l.widgets.push(HostedWidget { id: 7, provider: "com.a/.Clock".into(), rows: 2, min_rows: 2, at: Some(Pos { row: 1, col: 0 }), cols: 4, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 });
        let text = toml::to_string_pretty(&l).unwrap();
        let back: Layout = toml::from_str(&text).unwrap();
        assert_eq!(back.widgets, l.widgets, "{text}");
    }

    #[test]
    fn placed_widgets_block_cells() {
        let w = HostedWidget { id: 1, provider: "p".into(), rows: 2, min_rows: 1, at: Some(Pos { row: 0, col: 1 }), cols: 2, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 };
        assert_eq!(w.covered(4).len(), 4);
        let mut all = with_widget_blocks(&[cell(0, 0, "a")], std::slice::from_ref(&w), 4, None);
        assert_eq!(first_free(&all, 4, 3), Some(Pos { row: 0, col: 3 }));
        assert_eq!(find_span(&all, 4, 3, 2, 1), Some(Pos { row: 2, col: 0 }));
        assert!(!span_free(&all, 4, 3, Pos { row: 1, col: 0 }, 2, 1));
        assert!(span_free(&all, 4, 3, Pos { row: 2, col: 2 }, 2, 1));
        strip_widget_blocks(&mut all);
        assert_eq!(all, vec![cell(0, 0, "a")]);
        // Moving the widget itself ignores its own cells.
        let own = with_widget_blocks(&[], std::slice::from_ref(&w), 4, Some(1));
        assert!(own.is_empty());
    }

    #[test]
    fn schema_1_upgrades_to_one_home_grid_page() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("layout.toml");
        std::fs::write(&p, "schema = 1\ncolumns = 5\n\n[[workspace]]\nid = \"home\"\nname = \"Home\"\norder = 0\ndefault = true\ncells = [{ row = 0, col = 1, app = \"a/A\" }]\n\n[[widget]]\nid = 4\nprovider = \"c/.W\"\nrows = 2\n").unwrap();
        let l = Layout::load(&p, &Config::default()).unwrap();
        assert_eq!(l.schema, SCHEMA);
        let w = &l.workspaces[0];
        assert_eq!(w.pages.len(), 1);
        assert_eq!((w.pages[0].id.as_str(), w.pages[0].kind.as_str()), ("home", PAGE_GRID));
        assert_eq!(w.pages[0].cells, vec![cell(0, 1, "a/A")]);
        assert_eq!(l.widgets[0].page, "home");
        l.save(&p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("[[workspace.page]]") && !text.contains("\ncells = [{ row = 0, col = 1, app = \"a/A\" }]\n\n[[workspace.page"), "{text}");
        assert_eq!(Layout::load(&p, &Config::default()).unwrap().workspaces, l.workspaces);
    }

    #[test]
    fn new_workspace_is_feed_then_grid_and_unknown_kinds_round_trip() {
        let mut w = WorkspaceLayout::new("work", "Work", 1);
        assert_eq!(w.pages.iter().map(|p| p.kind.as_str()).collect::<Vec<_>>(), [PAGE_FEED, PAGE_GRID]);
        assert_eq!(w.home_grid(), Some(1));
        assert_eq!(w.new_page_id("feed"), "feed-2");
        w.pages.push(Page { id: "x-1".into(), kind: "hologram".into(), cells: vec![], fresh: false });
        let mut l = Layout::migrate(&Config::default());
        l.workspaces.push(w);
        let text = toml::to_string_pretty(&l).unwrap();
        let back: Layout = toml::from_str(&text).unwrap();
        assert_eq!(back.workspaces[1].pages[2].kind, "hologram");
    }

    #[test]
    fn pin_home_spills_to_the_next_grid_page() {
        let mut l = Layout::migrate(&Config::default());
        l.workspaces[0].pages.push(Page::grid("grid-2"));
        let a: AppId = "a/A".into();
        let b: AppId = "b/B".into();
        assert!(l.pin_home(&a, 1, 1));
        assert!(l.pin_home(&b, 1, 1));
        assert_eq!(l.workspaces[0].pages[1].cells.len(), 1);
        assert!(l.on_home(&b));
        l.unpin(l.default_workspace(), &b);
        assert!(!l.on_home(&b));
        assert!(!l.pin_home(&b, 0, 0));
    }

    #[test]
    fn flip_skips_non_grid_and_new_pages_prune() {
        let mut w = WorkspaceLayout::new("w", "W", 0); // [feed-1, grid-1], home = 1
        assert_eq!(w.next_grid(1, -1), None);
        let g2 = w.insert_grid_after(1);
        assert_eq!((g2, w.pages[2].id.as_str()), (2, "grid-2"));
        w.pages.insert(2, Page { id: "rec-1".into(), kind: PAGE_RECORDINGS.into(), cells: vec![], fresh: false });
        assert_eq!(w.next_grid(1, 1), Some(3));
        assert_eq!(w.next_grid(3, -1), Some(1));
        // grid-2 (drag-made, empty): pruned unless kept; others never.
        let made = vec!["grid-2".to_string()];
        assert_eq!(w.prune_pages(&made, 3, |_| false), 3);
        assert_eq!(w.pages.len(), 4);
        let user_page = w.insert_grid_after(3);
        assert_eq!(w.prune_pages(&made, 1, |_| false), 1);
        assert_eq!(w.pages.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["feed-1", "grid-1", "rec-1", "grid-3"]);
        assert_eq!((user_page, w.home_page), (4, 1));
    }

    #[test]
    fn leaked_widget_ids_skip_layout_pending_and_read_only() {
        let mut l = Layout::migrate(&Config::default());
        let w = |id| HostedWidget { id, provider: "p/P".into(), rows: 1, min_rows: 1, at: None, cols: 4, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 };
        l.widgets = vec![w(5), w(-1)];
        assert_eq!(l.leaked_widget_ids(&[5, 7, 9], Some(9)), vec![7], "layout id and mid-bind id stay");
        assert!(l.leaked_widget_ids(&[5], None).is_empty());
        l.read_only = true;
        assert!(l.leaked_widget_ids(&[7], None).is_empty(), "never trust a newer Tang's layout");
    }

    #[test]
    fn orphaned_folders_are_rescued_onto_home_not_deleted() {
        let mut l = Layout::migrate(&Config::default());
        let gang = l.make_folder("The Gang", vec!["yt/Music".into(), "yt/YT".into()]);
        let placed = l.make_folder("Placed", vec!["a/A".into(), "b/B".into()]);
        l.cells_mut(0).push(Cell { row: 0, col: 0, item: Item::Folder(placed.clone()) });
        l.cells_mut(0).push(Cell { row: 0, col: 1, item: Item::App("c/C".into()) });
        assert_eq!(l.orphan_folders(), vec![gang.clone()]);
        let (rescued, left) = l.rescue_orphan_folders(4, 2);
        assert_eq!((rescued, left), (vec![gang.clone()], vec![]));
        let c = l.cells(0).iter().find(|c| c.item == Item::Folder(gang.clone())).unwrap();
        assert_eq!((c.row, c.col), (0, 2), "first free cell of home");
        assert!(l.orphan_folders().is_empty());
        assert_eq!(l.folder(&gang).unwrap().apps.len(), 2);
        // No room anywhere: kept in the data, reported as still orphaned.
        let lost = l.make_folder("Lost", vec!["d/D".into(), "e/E".into()]);
        let (r, left) = l.rescue_orphan_folders(3, 1);
        assert!(r.is_empty());
        assert_eq!(left, vec![lost.clone()]);
        assert!(l.folder(&lost).is_some());
    }

    #[test]
    fn folders_make_dissolve_ungroup_remove() {
        let mut l = Layout::migrate(&Config::default());
        let (a, b, c): (AppId, AppId, AppId) = ("a/A".into(), "b/B".into(), "c/C".into());
        let f = l.make_folder("Folder", vec![a.clone(), b.clone(), c.clone()]);
        l.cells_mut(0).push(Cell { row: 0, col: 0, item: Item::Folder(f.clone()) });
        assert!(l.on_home(&b));
        assert_eq!(l.pinned_apps().len(), 3);
        assert!(l.ungroup(0, &f, 4, 2));
        assert_eq!(l.cells(0).len(), 3);
        assert_eq!(l.cells(0)[0].item, Item::App(a.clone()));
        assert!(l.folders.is_empty());
        // Dissolve: one app left → the tile becomes that app.
        let g = l.make_folder("G", vec![c.clone()]);
        l.dock_mut().slots.push(Some(Item::Folder(g.clone())));
        l.dissolve_small_folders();
        assert_eq!(l.dock().slots.last(), Some(&Some(Item::App(c.clone()))));
        // Remove: apps go to the drawer only.
        let h = l.make_folder("H", vec![a.clone(), b.clone()]);
        l.cells_mut(0).push(Cell { row: 3, col: 0, item: Item::Folder(h.clone()) });
        l.remove_folder(&h);
        assert!(l.folder(&h).is_none());
        assert!(!l.cells(0).iter().any(|x| x.item == Item::Folder(h.clone())));
        // Ungroup refuses when the rest doesn't fit.
        let k = l.make_folder("K", vec![a, b, c]);
        l.cells_mut(0).push(Cell { row: 1, col: 1, item: Item::Folder(k.clone()) });
        assert!(!l.ungroup(0, &k, 2, 2));
        assert!(l.folder(&k).is_some());
    }

    #[test]
    fn home_icon_apps_include_folder_members() {
        let mut l = Layout::migrate(&Config::default());
        let (a, t, o): (AppId, AppId, AppId) = ("a/A".into(), "com.microsoft.teams/T".into(), "o/O".into());
        let f = l.make_folder("Work", vec![t.clone(), o.clone()]);
        l.cells_mut(0).push(Cell { row: 0, col: 0, item: Item::App(a.clone()) });
        l.cells_mut(0).push(Cell { row: 0, col: 1, item: Item::Folder(f.clone()) });
        l.dock_mut().slots.push(Some(Item::Folder(f)));
        let got = l.home_icon_apps(l.default_workspace());
        assert!(got.contains(&a) && got.contains(&t) && got.contains(&o));
        assert_eq!(got.iter().filter(|x| **x == t).count(), 1);
    }

    #[test]
    fn folder_names() {
        assert_eq!(default_folder_name(&[Some("social".into()), Some("social".into())]), "Social");
        assert_eq!(default_folder_name(&[Some("social".into()), None]), "The Gang");
        assert_eq!(default_folder_name(&[]), "The Gang");
    }

    #[test]
    fn density_round_trips_keep_every_pinned_app() {
        // Exit test (4.5): columns 4→12→4 and dock 5→3→5 keep the set of
        // pinned apps, folder contents included.
        let mut l = Layout::migrate(&Config::default());
        let ids: Vec<AppId> = (0..14).map(|i| format!("p/{i}").as_str().into()).collect();
        for (i, id) in ids.iter().take(10).enumerate() {
            l.cells_mut(0).push(Cell { row: i as u32 / 4, col: i as u32 % 4, item: Item::App(id.clone()) });
        }
        let f = l.make_folder("F", ids[10..12].to_vec());
        l.cells_mut(0).push(Cell { row: 2, col: 2, item: Item::Folder(f.clone()) });
        *l.dock_mut() = Dock { icons_per_row: 5, rows: 1, slots: ids[12..14].iter().cloned().map(Item::App).chain([Item::Folder(l.make_folder("D", vec!["d/1".into(), "d/2".into()]))]).map(Some).collect() };
        let before = l.pinned_apps();
        let rows = 6;
        for cols in [4u32, 12, 4] {
            let cells = reflow(l.cells(0), cols, rows).expect("fits");
            *l.cells_mut(0) = cells;
        }
        for ipr in [5u32, 3, 5] {
            let mut dock = l.dock().clone();
            let mut cells = l.cells(0).clone();
            set_dock_density(&mut dock, &mut cells, 4, rows, ipr, 1).expect("room");
            *l.dock_mut() = dock;
            *l.cells_mut(0) = cells;
        }
        assert_eq!(l.pinned_apps(), before);
    }

    #[test]
    fn out_of_bounds_reports_only() {
        let cells = vec![cell(0, 0, "a"), cell(5, 0, "b")];
        assert_eq!(out_of_bounds(&cells, 4, 4), vec![app("b")]);
    }

    #[test]
    fn push_aside_moves_icons_out_of_the_footprint() {
        let cells = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(1, 0, "c")];
        let out = push_aside(&cells, &[], 4, 3, Pos { row: 0, col: 0 }, 2, 1).unwrap();
        assert_eq!(out.len(), 3);
        assert!(out.iter().all(|c| !(c.row == 0 && c.col < 2)), "{out:?}");
        assert!(out.contains(&cell(1, 0, "c")), "untouched icons stay put");
        let used: BTreeSet<Pos> = out.iter().map(Cell::pos).collect();
        assert_eq!(used.len(), 3, "no two icons share a cell");
        // Free spot: nothing moves.
        assert_eq!(push_aside(&cells, &[], 4, 3, Pos { row: 2, col: 0 }, 4, 1).unwrap(), cells);
    }

    #[test]
    fn push_aside_rejects_full_pages_widgets_and_bounds() {
        let full: Vec<Cell> = (0..2).flat_map(|r| (0..2).map(move |c| cell(r, c, &format!("{r}{c}")))).collect();
        assert_eq!(push_aside(&full, &[], 2, 2, Pos { row: 0, col: 0 }, 1, 1), None);
        let blocks = [Pos { row: 1, col: 1 }];
        assert_eq!(push_aside(&[], &blocks, 4, 3, Pos { row: 0, col: 0 }, 2, 2), None);
        assert_eq!(push_aside(&[], &[], 4, 3, Pos { row: 2, col: 3 }, 2, 1), None);
    }

    #[test]
    fn push_aside_keeps_icons_in_bounds_off_widgets_and_loses_none() {
        // 4x4 page; a widget covers (0,2)-(1,3); icons fill row 0-1 left half.
        let blocks: Vec<Pos> = (0..2).flat_map(|r| (2..4).map(move |c| Pos { row: r, col: c })).collect();
        let cells = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(1, 0, "c"), cell(1, 1, "d"), cell(2, 3, "e")];
        let out = push_aside(&cells, &blocks, 4, 4, Pos { row: 0, col: 0 }, 2, 2).unwrap();
        assert!(out.iter().all(|c| c.row < 4 && c.col < 4), "in bounds: {out:?}");
        assert!(out.iter().all(|c| !blocks.contains(&c.pos())), "off widgets: {out:?}");
        assert!(out.iter().all(|c| !(c.row < 2 && c.col < 2)), "out of footprint: {out:?}");
        let mut a: Vec<_> = cells.iter().map(|c| format!("{:?}", c.item)).collect();
        let mut b: Vec<_> = out.iter().map(|c| format!("{:?}", c.item)).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b, "same pins, none lost or doubled");
        let used: BTreeSet<Pos> = out.iter().map(Cell::pos).collect();
        assert_eq!(used.len(), out.len());
        // On a 4x3 page only 2 cells stay free: 4 displaced icons don't fit.
        let crowded: Vec<Cell> = cells.iter().cloned().chain([cell(2, 0, "f")]).collect();
        assert_eq!(push_aside(&crowded, &blocks, 4, 3, Pos { row: 0, col: 0 }, 2, 2), None);
    }

    #[test]
    fn restore_pushed_merges_changes_made_meanwhile() {
        let before = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(1, 0, "c")];
        // Pushed aside by a 2x1 at (0,0), then "c" uninstalled and "n" added at (0,0).
        let now = vec![cell(1, 1, "a"), cell(1, 2, "b"), cell(0, 0, "n")];
        let out = restore_pushed(&before, &now, &[], 4, 3);
        assert!(out.contains(&cell(0, 0, "a")) && out.contains(&cell(0, 1, "b")), "{out:?}");
        assert!(!out.iter().any(|c| c.item == app("c")), "removed stays removed");
        let n = out.iter().find(|c| c.item == app("n")).unwrap();
        assert_ne!((n.row, n.col), (0, 0), "new icon moved off the restored one");
        let used: BTreeSet<Pos> = out.iter().map(Cell::pos).collect();
        assert_eq!(used.len(), 3);
    }

    #[test]
    fn widget_home_skips_full_pages_and_creates_one() {
        let mut l = Layout::migrate(&Config::default());
        l.workspaces[0].pages[0].cells = (0..2).flat_map(|r| (0..2).map(move |c| cell(r, c, &format!("{r}{c}")))).collect();
        l.workspaces[0].pages.push(Page::grid("grid-2"));
        assert_eq!(l.find_widget_home(0, 0, 2, 1, 2, 2), Some((1, Pos { row: 0, col: 0 }, false)));
        l.workspaces[0].pages[1].cells = l.workspaces[0].pages[0].cells.clone();
        let (i, at, made) = l.find_widget_home(0, 0, 2, 1, 2, 2).unwrap();
        assert_eq!((i, at, made, l.workspaces[0].pages.len()), (2, Pos { row: 0, col: 0 }, true, 3));
        assert!(l.workspaces[0].pages[2].is_grid());
        // A placed widget fills page 3 too: the next call makes page 4.
        let id = l.workspaces[0].pages[2].id.clone();
        l.widgets.push(HostedWidget { id: -1, provider: TANG_LOWDOWN.into(), rows: 2, min_rows: 1, at: Some(Pos { row: 0, col: 0 }), cols: 2, page: id, ws: None, min_cols: 0, max_cols: 0, max_rows: 0 });
        assert_eq!(l.find_widget_home(0, 2, 2, 1, 2, 2).map(|x| (x.0, x.2)), Some((3, true)));
    }

    #[test]
    fn widget_too_big_for_any_page_is_rejected() {
        let mut l = Layout::migrate(&Config::default());
        assert_eq!(l.find_widget_home(0, 0, 5, 1, 4, 5), None);
        assert_eq!(l.find_widget_home(0, 0, 1, 6, 4, 5), None);
        assert_eq!(l.workspaces[0].pages.len(), 1, "no page made for a reject");
    }

    #[test]
    fn widget_home_searches_current_then_from_first() {
        let mut l = Layout::migrate(&Config::default());
        l.workspaces[0].pages.push(Page::grid("grid-2"));
        l.workspaces[0].pages.push(Page::grid("grid-3"));
        // Current page (2) is full: page 0 (before it) is tried before a new page.
        l.workspaces[0].pages[2].cells = (0..2).flat_map(|r| (0..2).map(move |c| cell(r, c, &format!("{r}{c}")))).collect();
        assert_eq!(l.find_widget_home(0, 2, 2, 1, 2, 2), Some((0, Pos { row: 0, col: 0 }, false)));
    }

    #[test]
    fn spans_follow_init_spans() {
        // 2x2 default, resizable down to 1x1 and up to 4 wide, target 3x2.
        let p = ProviderSize { min_w: 110, min_h: 110, min_resize_w: 40, min_resize_h: 40, max_resize_w: 400, max_resize_h: 0, target_cols: 3, target_rows: 2, resize_mode: 3 };
        let s = spans(&p, 4, 5, 80.0, 100.0);
        assert_eq!(s.def, (3, 2));
        assert_eq!(s.min, (1, 1));
        assert_eq!(s.max, (4, 5));
        assert_eq!(s.handles, (true, true));
        // Not resizable: no handles; default capped to the grid.
        let p = ProviderSize { min_w: 900, min_h: 50, ..Default::default() };
        let s = spans(&p, 4, 5, 80.0, 100.0);
        assert_eq!((s.def, s.min, s.handles), ((4, 1), (4, 1), (false, false)));
    }

    #[test]
    fn widget_limit_fields_are_optional_in_toml() {
        let w = HostedWidget { id: 3, provider: "a/.B".into(), rows: 2, min_rows: 1, at: None, cols: 2, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 };
        let t = toml::to_string(&w).unwrap();
        assert!(!t.contains("max_rows"), "{t}");
        let back: HostedWidget = toml::from_str(&t).unwrap();
        assert_eq!(back, w);
        assert_eq!(w.limits(4, 5).max, (4, 5));
    }
}

#[cfg(test)]
mod spans_lock_tests {
    use super::*;
    #[test]
    fn non_resizable_axis_is_locked() {
        // resizeMode = horizontal only, no minResizeHeight: height locked at default.
        let p = ProviderSize { min_w: 110, min_h: 110, resize_mode: 1, ..Default::default() };
        let s = spans(&p, 4, 5, 80.0, 100.0);
        assert_eq!((s.min.1, s.max.1, s.handles.1), (s.def.1, s.def.1, false));
        assert!(s.handles.0);
    }

    // ---- Widgets and icons share rows (cell-based, Launcher3) ----

    fn app(s: &str) -> Item {
        Item::App(s.into())
    }
    fn cell(r: u32, c: u32, s: &str) -> Cell {
        Cell { row: r, col: c, item: app(s) }
    }

    fn wid(id: i32, at: Pos, cols: u8, rows: u8) -> HostedWidget {
        HostedWidget { id, provider: "a/.W".into(), rows, min_rows: 1, at: Some(at), cols, page: "home".into(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 }
    }

    #[test]
    fn icon_lands_beside_a_2x2_widget_in_its_rows() {
        let w = wid(1, Pos { row: 0, col: 0 }, 2, 2);
        let occ = with_widget_blocks(&[], &[w], 4, None);
        // First free cell is col 2 of the widget's first row, not a new row.
        assert_eq!(first_free(&occ, 4, 4), Some(Pos { row: 0, col: 2 }));
        // An icon aimed at a covered cell snaps to the nearest free cell in the same rows.
        assert_eq!(nearest_free(&occ, 4, 4, Pos { row: 1, col: 1 }), Some(Pos { row: 1, col: 2 }));
    }

    #[test]
    fn widget_drops_into_a_row_with_icons_in_other_columns() {
        let cells = vec![cell(0, 2, "a"), cell(0, 3, "b"), cell(1, 3, "c")];
        let mut out = push_aside(&cells, &[], 4, 4, Pos { row: 0, col: 0 }, 2, 2).unwrap();
        // Nothing was under the footprint: every icon stays where it was.
        out.sort_by_key(|c| (c.row, c.col));
        assert_eq!(out, cells);
    }

    #[test]
    fn push_aside_moves_only_overlapping_cells() {
        let cells = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(0, 2, "c"), cell(1, 1, "d"), cell(1, 3, "e")];
        let out = push_aside(&cells, &[], 4, 4, Pos { row: 0, col: 1 }, 2, 2).unwrap();
        let at = |n: &str| out.iter().find(|c| c.item == app(n)).unwrap().pos();
        // Untouched: a (0,0) and e (1,3) keep their cells.
        assert_eq!(at("a"), Pos { row: 0, col: 0 });
        assert_eq!(at("e"), Pos { row: 1, col: 3 });
        // Covered ones move to the nearest free cell outside the footprint.
        for n in ["b", "c", "d"] {
            let p = at(n);
            assert!(!(p.row < 2 && (1..3).contains(&p.col)), "{n} at {p:?}");
        }
        assert_eq!(at("b"), Pos { row: 1, col: 0 });
        assert_eq!(at("c"), Pos { row: 0, col: 3 });
        let mut ps: Vec<Pos> = out.iter().map(Cell::pos).collect();
        ps.sort();
        ps.dedup();
        assert_eq!(ps.len(), 5);
    }

    #[test]
    fn fill_shift_counts_mixed_rows() {
        // 2x2 widget at rows 0-1 cols 0-1, icons in cols 2-3 of row 1.
        let w = wid(1, Pos { row: 0, col: 0 }, 2, 2);
        let occ = with_widget_blocks(&[cell(1, 2, "a"), cell(1, 3, "b")], &[w], 4, None);
        assert_eq!(fill_shift(&occ, 5), 3);
        // A widget lower than the icons sets the shift.
        let w2 = wid(2, Pos { row: 2, col: 2 }, 2, 2);
        let occ = with_widget_blocks(&[cell(0, 0, "a")], &[w2], 4, None);
        assert_eq!(fill_shift(&occ, 5), 1);
    }

    #[test]
    fn reseat_pulls_widgets_in_and_fits_icons_cell_by_cell() {
        // 5 cols: a 2x2 widget at col 3, icons at (0,0) (0,1) (1,2); go to 4 cols.
        let mut ws = vec![wid(1, Pos { row: 0, col: 3 }, 2, 2)];
        let cells = vec![cell(0, 0, "a"), cell(0, 1, "b"), cell(1, 2, "c")];
        assert!(reseat_page(&mut ws, &cells, 4, 4).is_empty());
        assert_eq!((ws[0].at, ws[0].cols), (Some(Pos { row: 0, col: 2 }), 2));
        let out = fit_around(&cells, &ws, 4, 4).unwrap();
        let at = |n: &str| out.iter().find(|c| c.item == app(n)).unwrap().pos();
        assert_eq!(at("a"), Pos { row: 0, col: 0 });
        assert_eq!(at("b"), Pos { row: 0, col: 1 });
        // c was under the widget's new footprint: nearest free, same row.
        assert_eq!(at("c"), Pos { row: 1, col: 1 });
    }

    fn no_overlap(ws: &[HostedWidget], cells: &[Cell], cols: u32, rows: u32) {
        let mut seen = BTreeSet::new();
        for w in ws {
            let a = w.at.unwrap();
            assert!(a.row + w.rows as u32 <= rows, "widget {} past the bottom: {a:?} h {}", w.id, w.rows);
            for p in w.covered(cols) {
                assert!(seen.insert(p), "widgets overlap at {p:?}");
            }
        }
        for c in cells {
            assert!(c.row < rows && c.col < cols, "icon off grid {c:?}");
            assert!(seen.insert(c.pos()), "icon under a widget / doubled at {:?}", c.pos());
        }
    }

    #[test]
    fn relocated_widget_prefers_a_span_free_of_icons_near_its_row() {
        // 5→3 cols: B (0,3) clamps onto A; row 1 is full of icons, so B goes
        // to row 2 (icon-free, nearest), not onto the icons.
        let mut ws = vec![wid(1, Pos { row: 0, col: 0 }, 2, 1), wid(2, Pos { row: 0, col: 3 }, 2, 1)];
        let cells = vec![cell(1, 0, "a"), cell(1, 1, "b"), cell(1, 2, "c")];
        assert!(reseat_page(&mut ws, &cells, 3, 4).is_empty());
        assert_eq!(ws[0].at, Some(Pos { row: 0, col: 0 }));
        assert_eq!((ws[1].at, ws[1].cols), (Some(Pos { row: 2, col: 1 }), 2));
        let out = fit_around(&cells, &ws, 3, 4).unwrap();
        // No icon had to move.
        let mut o = out.clone();
        o.sort_by_key(|c| (c.row, c.col));
        assert_eq!(o, cells);
        no_overlap(&ws, &out, 3, 4);
    }

    fn two_pages() -> Layout {
        let mut l = Layout::default();
        l.workspaces = vec![WorkspaceLayout { default: true, ..WorkspaceLayout::new("main", "Main", 0) }];
        l.workspaces[0].pages = vec![Page::grid("home"), Page::grid("grid-2")];
        l.workspaces[0].home_page = 0;
        l.columns = 5;
        l
    }

    fn on(mut w: HostedWidget, page: &str) -> HostedWidget {
        w.page = page.into();
        w
    }

    #[test]
    fn regrid_refits_icons_on_pages_not_shown() {
        // Page grid-2 (not shown): A (0,0) 2x1, B (0,3) 2x1, icons fill row 1.
        let mut l = two_pages();
        l.current_page = Some(0);
        l.widgets = vec![on(wid(1, Pos { row: 0, col: 0 }, 2, 1), "grid-2"), on(wid(2, Pos { row: 0, col: 3 }, 2, 1), "grid-2")];
        l.workspaces[0].pages[1].cells = vec![cell(1, 0, "a"), cell(1, 1, "b"), cell(1, 2, "c"), cell(2, 0, "d"), cell(2, 1, "e"), cell(2, 2, "f"), cell(3, 0, "g")];
        let r = l.regrid(3, 4);
        assert!(r.new_pages.is_empty() && r.moved_to_new_page.is_empty());
        assert_eq!(l.columns, 3);
        no_overlap(&l.widgets, &l.workspaces[0].pages[1].cells, 3, 4);
        assert_eq!(l.workspaces[0].pages[1].cells.len(), 7);
    }

    #[test]
    fn regrid_other_workspace_pages_too() {
        let mut l = two_pages();
        let mut w2 = WorkspaceLayout::new("work", "Work", 1);
        w2.pages[1].cells = vec![cell(0, 2, "x"), cell(0, 3, "y")];
        l.workspaces.push(w2);
        let mut w = on(wid(7, Pos { row: 0, col: 3 }, 2, 1), "grid-1");
        w.ws = Some("work".into());
        l.widgets = vec![w];
        l.regrid(4, 4);
        // Widget pulled in to col 2 covers x/y's cells: they moved.
        assert_eq!(l.widgets[0].at, Some(Pos { row: 0, col: 2 }));
        no_overlap(&l.widgets, &l.workspaces[1].pages[1].cells, 4, 4);
    }

    #[test]
    fn regrid_adopts_orphan_widgets_and_second_regrid_is_a_no_op() {
        let mut l = two_pages();
        l.current_page = Some(0);
        // Page gone, and a workspace gone: both orphans, rows 2..4 of a 3-row grid.
        let a = on(wid(1, Pos { row: 2, col: 0 }, 2, 2), "gone");
        let mut b = on(wid(2, Pos { row: 0, col: 0 }, 2, 1), "grid-1");
        b.ws = Some("deleted-ws".into());
        l.widgets = vec![a, b];
        let r = l.regrid(5, 3);
        assert_eq!(r.adopted, vec![1, 2]);
        for w in &l.widgets {
            assert!(l.widget_on(w, 0, &l.grid_page_id(0)) || l.workspaces[0].pages.iter().any(|p| l.widget_on(w, 0, &p.id)));
            let at = w.at.unwrap();
            assert!(at.row + w.rows as u32 <= 3);
        }
        let before = l.clone();
        let r2 = l.regrid(5, 3);
        assert!(r2.adopted.is_empty() && r2.moved_to_new_page.is_empty() && r2.new_pages.is_empty());
        assert_eq!(l, before);
    }

    #[test]
    fn fit_widgets_past_bottom_runs_once() {
        let mut l = two_pages();
        l.current_page = Some(0);
        l.widgets = vec![wid(1, Pos { row: 3, col: 0 }, 2, 2)];
        assert!(l.fit_widgets_past_bottom(4).is_some());
        assert_eq!(l.widgets[0].at, Some(Pos { row: 2, col: 0 }));
        assert!(l.bottom_fitted);
        l.widgets[0].at = Some(Pos { row: 3, col: 0 });
        assert!(l.fit_widgets_past_bottom(2).is_none());
        assert_eq!(l.widgets[0].at, Some(Pos { row: 3, col: 0 }));
    }

    #[test]
    fn fit_widgets_past_bottom_nothing_past_reports_no_change() {
        let mut l = two_pages();
        l.widgets = vec![wid(1, Pos { row: 0, col: 0 }, 2, 2)];
        let before = l.widgets.clone();
        assert!(l.fit_widgets_past_bottom(4).is_none());
        assert_eq!(l.widgets, before);
        assert!(l.bottom_fitted);
    }

    #[test]
    fn fit_widgets_past_bottom_full_page_overflows_right_losing_nothing() {
        // 2x2 grid full of icons on both pages; a widget past the bottom is
        // pulled in, the icons it covers overflow to the page on the right,
        // whose own overflow goes to a new page after it: nothing is lost
        // and nothing is left hidden.
        let mut l = two_pages();
        l.columns = 2;
        let cells: Vec<Cell> = (0..4).map(|i| Cell { row: i / 2, col: i % 2, item: Item::App(format!("a{i}").as_str().into()) }).collect();
        l.workspaces[0].pages[0].cells = cells.clone();
        l.workspaces[0].pages[1].cells = cells.clone();
        l.widgets = vec![wid(7, Pos { row: 2, col: 0 }, 2, 1)];
        let before = pinned(&l);
        let r = l.fit_widgets_past_bottom(2).expect("changed");
        assert_eq!(pinned(&l), before);
        assert_eq!(r.new_pages.len(), 1);
        assert_eq!(l.workspaces[0].pages.len(), 3);
        let at = l.widgets[0].at.unwrap();
        assert!(at.row + 1 <= 2);
        for (i, p) in l.workspaces[0].pages.iter().enumerate() {
            let mine: Vec<HostedWidget> = l.widgets.iter().filter(|w| l.widget_on(w, 0, &p.id)).cloned().collect();
            no_overlap(&mine, &p.cells, 2, 2);
            assert!(p.cells.iter().all(|c| c.row < 2 && c.col < 2), "page {i}");
        }
        assert!(l.bottom_fitted);
    }

    #[test]
    fn deferred_columns_set_now_regrid_later() {
        let mut l = two_pages();
        l.workspaces[0].pages[0].cells = (0..5).map(|i| Cell { row: 0, col: i, item: Item::App(format!("a{i}").as_str().into()) }).collect();
        l.defer_columns(4);
        assert_eq!((l.columns, l.regrid_from), (4, Some(5)));
        // Survives a save/load round trip (app killed before portrait).
        let back: Layout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back.regrid_from, Some(5));
        // The page has no widgets: it reflows, as a 5 → 4 change would.
        l.regrid(4, 3);
        assert_eq!(l.regrid_from, None);
        assert_eq!(l.columns, 4);
        assert!(l.workspaces[0].pages[0].cells.iter().all(|c| c.col < 4));
        // Cancel backs a deferred change out.
        l.defer_columns(6);
        assert!(l.cancel_deferred_columns());
        assert_eq!((l.columns, l.regrid_from), (4, None));
        // Changing back to the old count clears the pending regrid.
        l.defer_columns(6);
        l.defer_columns(4);
        assert_eq!((l.columns, l.regrid_from), (4, None));
    }

    #[test]
    fn portrait_grid_rows_ignore_frame_and_follow_columns() {
        let g = PortraitGrid { width: 412.0, height: 700.0, label_h: 20.0, labels: true, wordmark_rows: 1 };
        let cell = g.cell_h(5);
        assert_eq!(g.rows(5), (700.0 / cell).floor() as u32 - 1);
        // More columns: smaller icons, never fewer rows.
        assert!(g.rows(7) >= g.rows(5));
        // Wordmark never takes every row.
        let tiny = PortraitGrid { height: cell * 1.5, wordmark_rows: 3, ..g };
        assert_eq!(tiny.rows(5), 1);
        assert_eq!(PortraitGrid { height: 0.0, ..g }.rows(5), 0);
    }

    #[test]
    fn reorder_span_ignores_cells_outside_the_grid() {
        // 2x1 grid, one icon inside, three left out of bounds by a shrink:
        // a 1x1 span pushing the icon still has the other cell free.
        let icons = vec![
            Cell { row: 0, col: 0, item: Item::App("a".into()) },
            Cell { row: 5, col: 0, item: Item::App("b".into()) },
            Cell { row: 5, col: 1, item: Item::App("c".into()) },
        ];
        // Before: the out-of-bounds icons ate the free count and this was None.
        assert_eq!(reorder_span(&[], &icons, 2, 1, 1, 1, Pos { row: 0, col: 0 }), Some(Pos { row: 0, col: 1 }));
        // An out-of-bounds widget block doesn't take a cell either.
        let blocks = vec![Cell { row: 9, col: 9, item: Item::Folder(WIDGET_BLOCK.into()) }];
        assert_eq!(reorder_span(&blocks, &icons, 2, 1, 1, 1, Pos { row: 0, col: 1 }), Some(Pos { row: 0, col: 1 }));
    }

    #[test]
    fn orphan_widget_without_grid_page_is_reported() {
        let mut l = two_pages();
        l.workspaces[0].pages = vec![];
        l.widgets = vec![on(wid(3, Pos { row: 0, col: 0 }, 1, 1), "gone")];
        let mut out = Regrid::default();
        l.adopt_orphan_widgets(&mut out);
        assert_eq!(out.orphaned, vec![3]);
        assert!(out.adopted.is_empty());
    }

    #[test]
    fn reorder_span_prefers_near_spot_pushing_few_icons() {
        // 4x4: widget block at (0,0) 2x1; rows 0-2 otherwise full of icons,
        // row 3 empty. A 2x1 wanting (0,0): one row down pushing two icons
        // beats the empty area three rows down.
        let blocks = vec![cell(0, 0, "W"), cell(0, 1, "W")];
        let grid = |skip: &dyn Fn(u32, u32) -> bool| -> Vec<Cell> { (0..4).flat_map(|r| (0..4).map(move |c| (r, c))).filter(|&(r, c)| r > 0 || c >= 2).filter(|&(r, c)| !skip(r, c)).map(|(r, c)| cell(r, c, "i")).collect() };
        let icons = grid(&|r, _| r == 3);
        assert_eq!(reorder_span(&blocks, &icons, 4, 4, 2, 1, Pos { row: 0, col: 0 }), Some(Pos { row: 1, col: 0 }));
        // One free cell only: no span leaves room for the icons it pushes.
        let full = grid(&|r, c| r == 2 && c == 3);
        assert_eq!(reorder_span(&blocks, &full, 4, 4, 2, 1, Pos { row: 0, col: 0 }), None);
    }

    #[test]
    fn widget_with_no_room_goes_to_a_new_page_never_overlapping() {
        // One-row grid: A and B side by side at 4 cols; at 2 cols only A fits.
        let mut l = two_pages();
        l.widgets = vec![wid(1, Pos { row: 0, col: 0 }, 2, 1), wid(2, Pos { row: 0, col: 2 }, 2, 1)];
        l.widgets[0].min_cols = 2;
        l.widgets[1].min_cols = 2;
        let r = l.regrid(2, 1);
        assert_eq!(r.moved_to_new_page, vec![2]);
        // The page on the right (grid-2) has room: no new page.
        assert!(r.new_pages.is_empty());
        let pid = "grid-2".to_string();
        assert_eq!((l.widgets[1].page.as_str(), l.widgets[1].at), (pid.as_str(), Some(Pos { row: 0, col: 0 })));
        assert_eq!(l.widgets[1].ws, None);
        no_overlap(&l.widgets[..1], &[], 2, 1);
    }

    #[test]
    fn chain_displacement_keeps_every_widget_apart() {
        // Three 2x1 widgets in one row of 6; to 3 cols each collides with the
        // one before it. Everything lands on the grid without overlap.
        let mut ws = vec![wid(1, Pos { row: 0, col: 0 }, 2, 1), wid(2, Pos { row: 0, col: 2 }, 2, 1), wid(3, Pos { row: 0, col: 4 }, 2, 1)];
        let cells = vec![cell(1, 0, "a"), cell(2, 2, "b")];
        assert!(reseat_page(&mut ws, &cells, 3, 4).is_empty());
        let out = fit_around(&cells, &ws, 3, 4).unwrap();
        no_overlap(&ws, &out, 3, 4);
    }

    #[test]
    fn no_widget_stays_past_the_bottom() {
        // Rows shrank 6→4: a 1x2 widget at row 3 would end at row 5.
        let mut l = two_pages();
        l.widgets = vec![wid(1, Pos { row: 3, col: 0 }, 1, 2), on(wid(2, Pos { row: 2, col: 1 }, 2, 6), "grid-2")];
        l.regrid(5, 4);
        assert_eq!(l.widgets[0].at, Some(Pos { row: 2, col: 0 }));
        // Taller than the grid: clamped to the grid's rows.
        assert_eq!((l.widgets[1].at, l.widgets[1].rows), (Some(Pos { row: 0, col: 1 }), 4));
        let mut ws = vec![wid(3, Pos { row: 3, col: 0 }, 1, 2)];
        reseat_page(&mut ws, &[], 4, 4);
        assert!(ws[0].at.unwrap().row + 2 <= 4);
    }

    fn pinned(l: &Layout) -> Vec<Item> {
        let mut v: Vec<Item> = l.workspaces.iter().flat_map(|w| w.pages.iter().flat_map(|p| p.cells.iter().map(|c| c.item.clone()))).collect();
        v.sort();
        v
    }

    #[test]
    fn regrid_never_unpins_overflow_goes_to_the_page_on_the_right() {
        // 5 icons in one row, 4x1 grid: e overflows onto grid-2 (page+1).
        let mut l = two_pages();
        l.workspaces[0].pages[0].cells = (0..5).map(|c| cell(0, c, &format!("a{c}"))).collect();
        l.workspaces[0].pages[1].cells = vec![cell(0, 0, "x")];
        let before = pinned(&l);
        let r = l.regrid(4, 1);
        assert!(r.new_pages.is_empty());
        assert_eq!(pinned(&l), before);
        assert_eq!(l.workspaces[0].pages[0].cells.len(), 4);
        assert_eq!(l.workspaces[0].pages[1].cells, vec![cell(0, 0, "x"), cell(0, 1, "a4")]);
        // Second run: nothing moves.
        let after = l.clone();
        let r = l.regrid(4, 1);
        assert!(r.new_pages.is_empty() && r.moved_to_new_page.is_empty());
        assert_eq!(l, after);
    }

    #[test]
    fn regrid_inserts_a_new_page_right_after_a_full_source() {
        // [home (5 icons), feed, grid-2 (full)] → 4x1: the overflow gets a
        // new grid page right after home, before the feed page.
        let mut l = two_pages();
        l.workspaces[0].pages = vec![Page::grid("home"), Page { id: "feed-1".into(), kind: PAGE_FEED.into(), cells: vec![], fresh: false }, Page::grid("grid-2")];
        l.workspaces[0].pages[0].cells = (0..5).map(|c| cell(0, c, &format!("a{c}"))).collect();
        l.workspaces[0].pages[2].cells = (0..4).map(|c| cell(0, c, &format!("b{c}"))).collect();
        let before = pinned(&l);
        let r = l.regrid(4, 1);
        assert_eq!(pinned(&l), before);
        let kinds: Vec<&str> = l.workspaces[0].pages.iter().map(|p| p.kind.as_str()).collect();
        assert_eq!(kinds, vec![PAGE_GRID, PAGE_GRID, PAGE_FEED, PAGE_GRID]);
        assert_eq!(r.new_pages, vec![(0, l.workspaces[0].pages[1].id.clone())]);
        assert_eq!(l.workspaces[0].pages[1].cells, vec![cell(0, 0, "a4")]);
        // A full page+1 passes its own overflow further right, never drops it.
        let mut l = two_pages();
        l.workspaces[0].pages[0].cells = (0..5).map(|c| cell(0, c, &format!("a{c}"))).collect();
        l.workspaces[0].pages[1].cells = (0..4).map(|c| cell(0, c, &format!("b{c}"))).collect();
        let before = pinned(&l);
        l.regrid(4, 1);
        assert_eq!(pinned(&l), before);
        assert_eq!(l.workspaces[0].pages.len(), 3);
        assert_eq!(l.workspaces[0].pages[2].cells, vec![cell(0, 0, "a4")]);
    }

    #[test]
    fn regrid_overflow_in_another_workspace_stays_there() {
        let mut l = two_pages();
        let mut w2 = WorkspaceLayout::new("work", "Work", 1);
        w2.pages[1].cells = (0..5).map(|c| cell(0, c, &format!("w{c}"))).collect();
        l.workspaces.push(w2);
        l.regrid(4, 1);
        assert_eq!(l.workspaces[1].pages.len(), 3);
        assert_eq!(l.workspaces[1].pages[2].cells, vec![cell(0, 0, "w4")]);
        assert!(l.workspaces[0].pages.iter().all(|p| p.cells.is_empty()));
    }

    #[test]
    fn tang_widgets_keep_following_the_grid_width() {
        let mut l = two_pages();
        l.columns = 4;
        let mut t = wid(-1, Pos { row: 0, col: 0 }, 0, 1);
        t.provider = TANG_WORDMARK.into();
        l.widgets = vec![t, wid(1, Pos { row: 1, col: 0 }, 0, 1)];
        l.pin_widget_cols();
        assert_eq!(l.widgets[0].cols, 0, "Tang widget not frozen");
        assert_eq!(l.widgets[1].cols, 4, "Android widget pinned");
        l.regrid(5, 4);
        assert_eq!(l.widgets[0].cols, 0);
        assert_eq!(l.widgets[0].covered(5).len(), 5);
        assert_eq!(l.widgets[1].covered(5).len(), 4);
        l.regrid(4, 4);
        assert_eq!((l.widgets[0].cols, l.widgets[0].covered(4).len()), (0, 4));
    }

    #[test]
    fn folder_zone_is_near_the_icon_centre_only() {
        // 64 px icon: within 35.2 px of its centre.
        assert!(within_folder_distance((0.0, 0.0), 64.0));
        assert!(within_folder_distance((24.0, 24.0), 64.0));
        assert!(!within_folder_distance((30.0, 25.0), 64.0));
        assert!(!within_folder_distance((40.0, 0.0), 64.0));
    }

    #[test]
    fn strip_keeps_a_page_the_user_just_added_until_it_was_used() {
        let mut w = WorkspaceLayout { id: "w".into(), name: "W".into(), order: 0, default: true, theme: "default".into(), cells: vec![], pages: vec![Page::grid("home"), Page::grid("grid-1")], home_page: 0, dock: Dock::default() };
        w.pages[1].fresh = true;
        w.strip_empty_pages(0, |_| false);
        assert_eq!(w.pages.len(), 2, "fresh empty page survives a drag's cleanup");
        w.pages[1].cells.push(Cell { row: 0, col: 0, item: Item::App(AppId("a/.A".into())) });
        w.strip_empty_pages(0, |_| false);
        assert!(!w.pages[1].fresh, "used once, no longer fresh");
        w.pages[1].cells.clear();
        w.strip_empty_pages(0, |_| false);
        assert_eq!(w.pages.len(), 1, "then emptied by a drag: stripped like Launcher3");
    }

    #[test]
    fn strip_empty_pages_keeps_first_home_shown_and_widget_pages() {
        let mut w = WorkspaceLayout::new("w", "W", 0); // [feed-1, grid-1], home = 1
        for id in ["grid-2", "grid-3", "grid-4", "grid-5"] {
            w.pages.push(Page::grid(id));
        }
        w.pages[1].cells.clear(); // first grid page, empty: kept
        w.pages[3].cells = vec![cell(0, 0, "a")]; // grid-3 holds a pin
        // grid-4 holds only a widget; grid-5 is shown.
        let keep = w.strip_empty_pages(5, |id| id == "grid-4");
        let ids: Vec<&str> = w.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["feed-1", "grid-1", "grid-3", "grid-4", "grid-5"]);
        assert_eq!(keep, 4);
        assert_eq!(w.home_page, 1);
    }

    // ---- Rows anchored to the top (Launcher3 cellY), one-time migration ----

    #[test]
    fn anchor_top_bakes_the_old_fill_shift_into_rows() {
        let mut l = two_pages();
        l.top_anchored = false;
        // home: icons in rows 0-1 of a 6-row grid drew at rows 4-5.
        l.workspaces[0].pages[0].cells = vec![cell(0, 0, "a"), cell(1, 3, "b")];
        // grid-2: a 2x2 widget at row 0 and an icon in row 2: drew at rows 3-5.
        l.widgets = vec![on(wid(1, Pos { row: 0, col: 0 }, 2, 2), "grid-2")];
        l.workspaces[0].pages[1].cells = vec![cell(2, 4, "c")];
        // Another workspace's page too.
        let mut w2 = WorkspaceLayout::new("work", "Work", 1);
        w2.pages[1].cells = vec![cell(0, 1, "x")];
        l.workspaces.push(w2);
        assert!(l.anchor_top(6));
        assert_eq!(l.workspaces[0].pages[0].cells, vec![cell(4, 0, "a"), cell(5, 3, "b")]);
        assert_eq!(l.workspaces[0].pages[1].cells, vec![cell(5, 4, "c")]);
        assert_eq!(l.widgets[0].at, Some(Pos { row: 3, col: 0 }));
        assert_eq!(l.workspaces[1].pages[1].cells, vec![cell(5, 1, "x")]);
        // Second load: nothing moves.
        let before = l.clone();
        assert!(!l.anchor_top(6));
        assert_eq!(l, before);
    }

    #[test]
    fn fresh_layouts_are_top_anchored_and_a_drop_stays_at_row_0() {
        let mut l = Layout::default();
        assert!(l.top_anchored);
        assert!(!l.anchor_top(6));
        let mut home = vec![];
        let mut dock = Dock::default();
        assert_eq!(drop_item(&mut home, &mut dock, 5, 6, app("a"), Source::External, Target::Home(Pos { row: 0, col: 2 })), Feedback::Confirm);
        assert_eq!(home, vec![cell(0, 2, "a")]);
    }

    #[test]
    fn anchor_top_waits_for_rows() {
        let mut l = two_pages();
        l.top_anchored = false;
        assert!(!l.anchor_top(0));
        assert!(!l.top_anchored);
    }

    /// Device layout.toml: wordmark (-1) and lowdown (-2) stored at cols = 5
    /// on a 5-column grid, icons below. 5 -> 4 -> 6 must end full width.
    #[test]
    fn full_width_tang_widgets_survive_5_4_6() {
        let mut l = two_pages();
        l.columns = 5;
        let mut wm = wid(-1, Pos { row: 0, col: 0 }, 5, 1);
        wm.provider = TANG_WORDMARK.into();
        let mut gl = wid(-2, Pos { row: 1, col: 0 }, 5, 1);
        gl.provider = TANG_LOWDOWN.into();
        gl.min_cols = 2;
        let android = wid(3, Pos { row: 2, col: 0 }, 5, 1);
        l.widgets = vec![wm, gl, android];
        l.workspaces[0].pages[0].cells = (0..5).map(|c| cell(4, c, &format!("i{c}"))).collect();
        // Load: full-width Tang widgets migrate to follow-grid; Android keeps 5.
        assert!(l.pin_widget_cols());
        assert_eq!((l.widgets[0].cols, l.widgets[1].cols, l.widgets[2].cols), (0, 0, 5));
        // Already-migrated files are not rewritten.
        assert!(!l.pin_widget_cols());
        l.regrid(4, 6);
        assert_eq!((l.widgets[0].cols, l.widgets[1].cols), (0, 0));
        assert_eq!(l.widgets[0].span(4).0, 4);
        assert_eq!(l.widgets[2].cols, 4, "Android widget clamped, Launcher3");
        l.regrid(6, 6);
        assert_eq!((l.widgets[0].span(6).0, l.widgets[1].span(6).0), (6, 6));
        assert_eq!(l.widgets[2].cols, 4, "Android widget does not auto-widen");
    }

    /// Same file not migrated at load (regrid straight from stored cols = 5).
    #[test]
    fn regrid_migrates_full_width_tang_widgets_itself() {
        let mut l = two_pages();
        let mut gl = wid(-2, Pos { row: 0, col: 0 }, 5, 1);
        gl.provider = TANG_LOWDOWN.into();
        let mut narrow = wid(-1, Pos { row: 1, col: 0 }, 3, 1);
        narrow.provider = TANG_WORDMARK.into();
        l.widgets = vec![gl, narrow];
        l.regrid(4, 6);
        l.regrid(6, 6);
        assert_eq!(l.widgets[0].span(6).0, 6);
        assert_eq!(l.widgets[1].cols, 3, "a narrower Tang widget keeps its width");
        // Deferred column change (regrid_from) is judged against the old grid.
        let mut l = two_pages();
        let mut gl = wid(-2, Pos { row: 0, col: 0 }, 5, 1);
        gl.provider = TANG_LOWDOWN.into();
        l.widgets = vec![gl];
        l.defer_columns(4);
        l.regrid(4, 6);
        assert_eq!(l.widgets[0].cols, 0);
    }
}

/// One key into a folder-name field. Like Launcher3, the whole name starts
/// selected (`selected`), so the first typed key replaces it and the first
/// backspace clears it; after that keys edit the end. Names cap at 24 chars.
pub fn rename_key(name: &mut String, selected: &mut bool, key: &str) {
    if key == "\x08" {
        if std::mem::take(selected) { name.clear() } else { name.pop(); }
        return;
    }
    if std::mem::take(selected) {
        name.clear();
    }
    for ch in key.chars() {
        if name.chars().count() >= 24 { break }
        name.push(ch);
    }
}

#[cfg(test)]
mod rename_tests {
    use super::rename_key;

    #[test]
    fn first_key_replaces_the_selected_name() {
        let (mut n, mut sel) = ("The Gang".to_string(), true);
        rename_key(&mut n, &mut sel, "B");
        rename_key(&mut n, &mut sel, "ang");
        assert_eq!(n, "Bang");
        assert!(!sel);
    }

    #[test]
    fn first_backspace_clears_then_edits() {
        let (mut n, mut sel) = ("The Gang".to_string(), true);
        rename_key(&mut n, &mut sel, "\x08");
        assert_eq!(n, "");
        let (mut n, mut sel) = ("Gang".to_string(), false);
        rename_key(&mut n, &mut sel, "\x08");
        assert_eq!(n, "Gan");
    }

    #[test]
    fn caps_at_24_chars() {
        let (mut n, mut sel) = (String::new(), false);
        rename_key(&mut n, &mut sel, &"x".repeat(30));
        assert_eq!(n.chars().count(), 24);
    }
}
