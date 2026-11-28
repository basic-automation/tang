//! Widgets act like any other Android widget: lifted from the Widgets picker
//! (long-press a preview) or moved in edit mode, a widget-sized ghost tracks
//! the finger 1:1 over home, holding at a screen edge turns the page and the
//! drop lands on release. Placement follows the Pixel launcher (Launcher3
//! `Workspace#manageReorderOnDragOver`, solver in `launcher_core::reorder`):
//! a free nearest spot shows its outline at once; an occupied one plays a
//! hint (the items in the way nudge toward where they'd go) and, after the
//! finger rests `REORDER_TIMEOUT`, the solution applies (items glide through
//! the home cells' FLIP and wiggle). The same solution is used for the drop,
//! which may land the widget smaller (down to its minimum size). No solution
//! at all: the drop is refused with a toast and the ghost glides back. While a candidate fits, the
//! page holds the pushed icons in *visual* rows (data row = visual row; the
//! fill shift is pinned to 0, see `wdrag_floor`) so the snap never drifts;
//! the drop normalises them back to data rows. Cancel / reject restore the
//! snapshot (icons FLIP back) and the ghost fades out through `fx.wdrag`.

use std::time::Instant;

use gpui::{div, img, prelude::*, px, AnyElement, Context};
use launcher_android_bridge::actions;
use launcher_core::layout::{self as lay, Cell, Pos};
use launcher_core::reorder::{self, Piece, Span};
use tang_ui::{c, ca, Type, TypeExt};

use super::{LauncherView, TOUCH_SLOP};

/// Launcher3 `Workspace.REORDER_TIMEOUT`: rest before a reorder applies.
pub(crate) const REORDER_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(650);
/// Launcher3 `ENTER_SPRING_LOAD_HOVER_TIME`: edge hold before a page turn.
pub(crate) const PAGE_TURN_HOLD: std::time::Duration = std::time::Duration::from_millis(500);
/// Refused drop (Launcher3 `out_of_space`, in Tang's voice).
const NO_ROOM: &str = "No room on this home for that thang. Dang!";

/// What a reorder piece is on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ref {
    Cell(usize),
    Widget(i32),
}

/// A computed reorder for one candidate (Launcher3 `mPreviousSolution`):
/// reused by the timer and the drop so the preview always matches.
#[derive(Clone, Debug)]
struct Plan {
    key: (usize, usize, u32, u32),
    sol: Option<reorder::Solution>,
    refs: Vec<Ref>,
    base: Vec<Piece>,
}

/// Reorder hint / preview wiggle on home icons (`ReorderPreviewAnimation`).
#[derive(Clone, Debug)]
pub(crate) struct Shake {
    /// true: one 650 ms nudge toward the new cell; false: 300 ms ping-pong.
    hint: bool,
    since: Instant,
    /// (icon, unit direction, start delay ms 0..60).
    items: Vec<(lay::Item, (f32, f32), u32)>,
    /// Returning to rest (150 ms, decelerate) since.
    ending: Option<Instant>,
    /// Where the replaced shake left each icon (dx, dy, dscale): faded out
    /// over `REST_MS` from `since` so a new shake never jumps.
    carry: Vec<(lay::Item, (f32, f32, f32))>,
}

const HINT_MS: f32 = 650.0;
const PREVIEW_MS: f32 = 300.0;
const REST_MS: f32 = 150.0;

impl Shake {
    fn progress(&self, delay: u32, at: Instant) -> f32 {
        let t = at.saturating_duration_since(self.since).as_secs_f32() * 1000.0 - delay as f32;
        if t <= 0.0 {
            return 0.0;
        }
        if self.hint {
            let u = (t / HINT_MS).min(1.0);
            0.5 - 0.5 * (std::f32::consts::PI * u).cos()
        } else {
            0.5 - 0.5 * (std::f32::consts::PI * t / PREVIEW_MS).cos()
        }
    }

    /// (dx, dy, scale) for `item` at `now`, `mag` = 0.12 × icon px; `None`
    /// once the whole shake has come to rest.
    pub(crate) fn look(&self, item: &lay::Item, now: Instant, mag: f32, icon: f32) -> Option<(f32, f32, f32)> {
        let (x, y, p) = self.norm(item, now)?;
        let dip = 4.0 / icon.max(1.0);
        Some((x * mag, y * mag, 1.0 - dip * p))
    }

    /// Unit-free look (dir.x·p, dir.y·p, p), own shake plus the faded carry.
    fn norm(&self, item: &lay::Item, now: Instant) -> Option<(f32, f32, f32)> {
        let carry = self.carry.iter().find(|(i, _)| i == item).map(|(_, c)| {
            let u = (now.saturating_duration_since(self.since).as_secs_f32() * 1000.0 / REST_MS).min(1.0);
            let k = (1.0 - u).powf(3.0);
            (c.0 * k, c.1 * k, c.2 * k)
        });
        let own = self.items.iter().find(|(i, _, _)| i == item).map(|(_, v, delay)| {
            let p = match self.ending {
                Some(e) => {
                    let u = (now.saturating_duration_since(e).as_secs_f32() * 1000.0 / REST_MS).min(1.0);
                    self.progress(*delay, e) * (1.0 - u).powf(3.0) // DECELERATE_1_5-ish tail
                }
                None => self.progress(*delay, now),
            };
            (v.0 * p, v.1 * p, p)
        });
        match (own, carry) {
            (None, None) => None,
            (o, c) => {
                let (o, c) = (o.unwrap_or_default(), c.unwrap_or_default());
                Some((o.0 + c.0, o.1 + c.1, o.2 + c.2))
            }
        }
    }

    pub(crate) fn done(&self, now: Instant) -> bool {
        let carried = self.carry.is_empty() || now.saturating_duration_since(self.since).as_secs_f32() * 1000.0 >= REST_MS;
        carried && self.ending.is_some_and(|e| now.saturating_duration_since(e).as_secs_f32() * 1000.0 >= REST_MS)
    }
}

/// `ReorderPreviewAnimation` direction: unit vector along (dx, dy).
fn unit(dx: i32, dy: i32) -> (f32, f32) {
    let (x, y) = (dx as f32, dy as f32);
    match (dx, dy) {
        (0, 0) => (0.0, 0.0),
        (_, 0) => (x.signum(), 0.0),
        (0, _) => (0.0, y.signum()),
        _ => {
            let a = (y / x).atan();
            (x.signum() * a.cos().abs(), y.signum() * a.sin().abs())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WKind {
    /// A placed widget being moved (edit mode, or a long-pressed Tang widget).
    Existing(i32),
    /// From the picker: not in the layout until it lands.
    New { provider: String, serial: u64, tang: bool },
}

/// The page as it was before the live push-aside (restored on cancel, kept
/// for an Android drop until bind / configure says yes).
#[derive(Clone, Debug)]
pub(crate) struct Snap {
    ws: usize,
    page: String,
    cells: Vec<Cell>,
    ats: Vec<(i32, Option<Pos>)>,
    /// Fill shift the page had when its rows went visual.
    shift: u32,
}

pub(crate) struct WidgetDrag {
    pub(crate) kind: WKind,
    w: u32,
    h: u32,
    pub(crate) pos: gpui::Point<gpui::Pixels>,
    start: gpui::Point<gpui::Pixels>,
    /// Finger offset from the ghost's top-left.
    grab: (f32, f32),
    pub(crate) lifted: bool,
    src_ws: usize,
    src_page: Option<usize>,
    /// Driven by edit-mode pans (ScrollWheel) rather than LongPress moves:
    /// (pan start, accumulated dx, dy).
    pub(crate) pan: Option<(gpui::Point<gpui::Pixels>, f32, f32)>,
    pub(crate) last: Instant,
    /// Nearest top-left at full size (ws, page index, visual row, col),
    /// occupied cells ignored; None = off the grid.
    key: Option<(usize, usize, u32, u32)>,
    pub(crate) fits: bool,
    snap: Option<Snap>,
    /// Minimum span (cols, rows): the drop may shrink down to it.
    min: (u32, u32),
    /// The reorder for `key` (Launcher3 `mPreviousSolution`).
    plan: Option<Plan>,
    /// Occupied candidate waiting out `REORDER_TIMEOUT` since.
    pub(crate) reorder_at: Option<Instant>,
    /// Outline / drop area (ws, page index, visual row, col, w, h).
    cand: Option<(usize, usize, u32, u32, u32, u32)>,
    /// Where a refused drop glides back to (window px).
    src_rect: Option<[f32; 4]>,
    /// Provider limits of a new widget (stored on the drop).
    lim: Option<lay::Spans>,
}

/// A dropped Android widget waiting on bind / configure.
pub(crate) struct PendingWidget {
    pub(crate) id: i32,
    pub(crate) provider: String,
    /// Provider spans (tap-add places it at `def`, keeps min / max).
    pub(crate) sp: lay::Spans,
    /// Dropped from the picker: already placed; this undoes it on a no.
    pub(crate) undo: Option<Snap>,
    /// Pages the drag opened (pruned again if the drop is undone).
    made: Vec<(usize, String)>,
    /// Where the drag started (shown again on an undo).
    src: (usize, Option<usize>),
}

impl PendingWidget {
    /// Tap-add: placed only once bind / configure say yes.
    pub(crate) fn tap(id: i32, provider: String, sp: lay::Spans) -> Self {
        PendingWidget { id, provider, sp, undo: None, made: vec![], src: (0, None) }
    }
}

/// `HostedWidget` limit fields (min_cols, min_rows, max_cols, max_rows)
/// from provider spans (0 = no limit beyond the grid).
pub(crate) fn limit_fields(sp: &lay::Spans) -> (u8, u8, u8, u8) {
    let c = |v: u32| v.min(u8::MAX as u32) as u8;
    (c(sp.min.0.max(1)), c(sp.min.1.max(1)), c(sp.max.0), c(sp.max.1))
}

/// Take a dropped-but-unconfirmed widget back out of `layout`: the widget
/// leaves and its push-aside is undone against the page as it is now
/// (icons added / removed meanwhile are kept / stay gone). Used for the
/// undo and for every save while bind / configure is pending.
pub(crate) fn unplace(layout: &mut lay::Layout, pw: &PendingWidget, cols: u32, rows: u32) {
    layout.widgets.retain(|w| w.id != pw.id);
    let Some(s) = &pw.undo else { return };
    for (id, at) in &s.ats {
        if let Some(w) = layout.widgets.iter_mut().find(|w| w.id == *id) {
            w.at = *at;
        }
    }
    let blocks: Vec<Pos> = layout.widgets.iter().filter(|w| layout.widget_on(w, s.ws, &s.page)).flat_map(|w| w.covered(cols)).collect();
    if let Some(page) = layout.workspaces.get_mut(s.ws).and_then(|w| w.pages.iter_mut().find(|p| p.id == s.page)) {
        page.cells = lay::restore_pushed(&s.cells, &page.cells, &blocks, cols, rows);
    }
}

impl LauncherView {
    /// Long-press on a picker row: the picker animates closed and the ghost
    /// lifts under the finger at the widget's default size.
    pub(super) fn lift_new_widget(&mut self, provider: String, serial: u64, tang: bool, sp: lay::Spans, at: gpui::Point<gpui::Pixels>) {
        let g = self.geo;
        let (w, h) = (sp.def.0.clamp(1, g.cols.max(1)), sp.def.1.max(1));
        let grab = (w as f32 * g.cell_w / 2.0, h as f32 * g.cell_h / 2.0);
        self.widget_picker = None; // motion: exits via fx.widget_picker
        self.start_wdrag(WKind::New { provider, serial, tang }, w, h, at, grab, true);
        if let Some(d) = self.wdrag.as_mut() {
            d.min = (sp.min.0.min(w).max(1), sp.min.1.min(h).max(1));
            d.lim = Some(sp);
            // Refused: the ghost glides back to where it was picked up.
            d.src_rect = Some([f32::from(at.x) - grab.0, f32::from(at.y) - grab.1, w as f32 * g.cell_w, h as f32 * g.cell_h]);
        }
    }

    /// Long-press on a placed Tang widget: armed; it lifts past the touch slop.
    pub(super) fn arm_widget_lift(&mut self, id: i32, at: gpui::Point<gpui::Pixels>) {
        let Some((_, r)) = self.widget_rects.iter().find(|(w, _)| *w == id).copied() else { return };
        let Some(wd) = self.layout.widgets.iter().find(|w| w.id == id && w.at.is_some()) else { return };
        let (w, h) = wd.span(self.geo.cols.max(1));
        let grab = (f32::from(at.x) - r[0], f32::from(at.y) - r[1]);
        let min = wd.limits(self.geo.cols.max(1), self.geo.rows.max(1)).min;
        self.start_wdrag(WKind::Existing(id), w, h, at, grab, false);
        if let Some(d) = self.wdrag.as_mut() {
            d.min = min;
            d.src_rect = Some(r);
        }
    }

    /// Edit-mode Move pan: the widget lifts and follows the pan.
    pub(super) fn lift_from_edit(&mut self, id: i32, start: gpui::Point<gpui::Pixels>, r: [f32; 4]) -> bool {
        let Some(wd) = self.layout.widgets.iter().find(|w| w.id == id && w.at.is_some()) else { return false };
        let (w, h) = wd.span(self.geo.cols.max(1));
        let grab = (f32::from(start.x) - r[0], f32::from(start.y) - r[1]);
        let min = wd.limits(self.geo.cols.max(1), self.geo.rows.max(1)).min;
        self.start_wdrag(WKind::Existing(id), w, h, start, grab, true);
        if let Some(d) = self.wdrag.as_mut() {
            d.pan = Some((start, 0.0, 0.0));
            d.min = min;
            d.src_rect = Some(r);
        }
        true
    }

    fn start_wdrag(&mut self, kind: WKind, w: u32, h: u32, at: gpui::Point<gpui::Pixels>, grab: (f32, f32), lifted: bool) {
        let ws = self.current_ws();
        *self.wdrag_cell_anim.borrow_mut() = None;
        self.wdrag_land = None;
        self.wdrag = Some(WidgetDrag {
            kind,
            w,
            h,
            pos: at,
            start: at,
            grab,
            lifted: false,
            src_ws: ws,
            src_page: self.layout.grid_index(ws),
            pan: None,
            last: Instant::now(),
            key: None,
            fits: false,
            snap: None,
            min: (w, h),
            plan: None,
            reorder_at: None,
            cand: None,
            src_rect: None,
            lim: None,
        });
        if lifted {
            self.wdrag_lift();
            self.widget_drag_move(at);
        }
    }

    fn wdrag_lift(&mut self) {
        let Some(d) = self.wdrag.as_mut() else { return };
        if d.lifted {
            return;
        }
        d.lifted = true;
        self.menu = None;
        self.home_menu = None;
        self.widget_menu = None;
        self.chip_hover = Default::default();
        self.buzz(actions::Haptic::LongPress);
    }

    /// Finger moved (window px). Integer snap math every move; the
    /// push-aside reruns only when the snapped cell or page changes.
    pub(super) fn widget_drag_move(&mut self, p: gpui::Point<gpui::Pixels>) -> bool {
        let g = self.geo;
        let Some(d) = self.wdrag.as_mut() else { return false };
        d.pos = p;
        d.last = Instant::now();
        if !d.lifted {
            let (dx, dy): (f32, f32) = ((p.x - d.start.x).into(), (p.y - d.start.y).into());
            if dx * dx + dy * dy < TOUCH_SLOP * TOUCH_SLOP {
                return false;
            }
            self.wdrag_lift();
        }
        let Some(d) = self.wdrag.as_ref() else { return false };
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        let ws = self.current_ws();
        let on_grid = g.rows > 0 && y >= g.grid_y0 && y < g.dock_top && d.w <= g.cols && d.h <= g.rows;
        let full_top = g.dock_top - g.rows as f32 * g.cell_h;
        // Visual centre of the ghost, in cells (Launcher3 `mDragViewVisualCenter`).
        let centre = (
            (x - d.grab.0 + d.w as f32 * g.cell_w / 2.0 - g.x0) / g.cell_w.max(1.0),
            (y - d.grab.1 + d.h as f32 * g.cell_h / 2.0 - full_top) / g.cell_h.max(1.0),
        );
        let key = match (on_grid, self.layout.grid_index(ws)) {
            (true, Some(page)) => {
                let (c, r) = reorder::nearest_cell(g.cols as i32, g.rows as i32, centre.0, centre.1, d.w as i32, d.h as i32);
                Some((ws, page, r as u32, c as u32))
            }
            _ => None,
        };
        if key != d.key {
            self.wdrag_retarget(key, centre);
        }
        // Held at a screen edge → turn the page (the render tick flips it).
        let vw = g.x0 * 2.0 + g.cell_w * g.cols as f32;
        let dir = if x < 24.0 { -1 } else if x > vw - 24.0 { 1 } else { 0 };
        match (dir, self.edge_hold) {
            (0, _) => self.edge_hold = None,
            (k, Some((h, _))) if h == k => {}
            (k, _) => self.edge_hold = Some((k, Instant::now())),
        }
        true
    }

    /// Put the page back the way it was before the live reorder (items
    /// glide home through the FLIP).
    pub(super) fn wdrag_restore(&mut self) {
        let Some(s) = self.wdrag.as_mut().and_then(|d| d.snap.take()) else { return };
        self.restore_snap(&s);
    }

    fn restore_snap(&mut self, s: &Snap) {
        if let Some(page) = self.layout.workspaces.get_mut(s.ws).and_then(|w| w.pages.iter_mut().find(|p| p.id == s.page)) {
            page.cells = s.cells.clone();
        }
        for (id, at) in &s.ats {
            if let Some(w) = self.layout.widgets.iter_mut().find(|w| w.id == *id) {
                w.at = *at;
            }
        }
    }

    /// The page's items as reorder pieces in visual rows, from their
    /// original places (the snapshot when a reorder is showing).
    fn wdrag_pieces(&self, ws: usize, pi: usize, skip: Option<i32>) -> Option<(Vec<Piece>, Vec<Ref>, u32)> {
        let cols = self.geo.cols.max(1);
        let page = self.layout.workspaces.get(ws)?.pages.get(pi)?;
        let snap = self.wdrag.as_ref().and_then(|d| d.snap.as_ref()).filter(|s| s.ws == ws && s.page == page.id);
        let cells = snap.map_or(&page.cells, |s| &s.cells);
        let at_of = |w: &lay::HostedWidget| snap.and_then(|s| s.ats.iter().find(|a| a.0 == w.id).map(|a| a.1)).unwrap_or(w.at);
        let mine: Vec<&lay::HostedWidget> = self.layout.widgets.iter().filter(|x| self.layout.widget_on(x, ws, &page.id)).collect();
        let shift = match snap {
            Some(s) => s.shift,
            None => {
                let ws_list: Vec<lay::HostedWidget> = mine.iter().map(|w| (*w).clone()).collect();
                lay::fill_shift(&lay::with_widget_blocks(cells, &ws_list, cols, None), self.geo.rows)
            }
        };
        let mut pieces = Vec::with_capacity(cells.len() + mine.len());
        let mut refs = Vec::with_capacity(cells.len() + mine.len());
        for (i, c) in cells.iter().enumerate() {
            pieces.push(Piece { at: Span::new(c.col as i32, (c.row + shift) as i32, 1, 1), movable: true });
            refs.push(Ref::Cell(i));
        }
        for w in mine.iter().filter(|w| Some(w.id) != skip) {
            let Some(at) = at_of(w) else { continue };
            let (sw, sh) = w.span(cols);
            pieces.push(Piece { at: Span::new(at.col as i32, (at.row + shift) as i32, sw as i32, sh as i32), movable: true });
            refs.push(Ref::Widget(w.id));
        }
        Some((pieces, refs, shift))
    }

    /// New nearest cell (Launcher3 `manageReorderOnDragOver`): solve once;
    /// a free spot applies now, an occupied one hints and arms the timer.
    fn wdrag_retarget(&mut self, key: Option<(usize, usize, u32, u32)>, centre: (f32, f32)) {
        let (cols, rows) = (self.geo.cols.max(1), self.geo.rows);
        let Some(d) = self.wdrag.as_mut() else { return };
        d.key = key;
        let Some((ws, pi, row, col)) = key else {
            d.plan = None;
            d.reorder_at = None;
            d.cand = None;
            d.fits = false;
            self.wdrag_restore();
            self.shake_end();
            return;
        };
        let skip = match d.kind {
            WKind::Existing(id) => Some(id),
            WKind::New { .. } => None,
        };
        let (w, h, min) = (d.w, d.h, d.min);
        let Some((base, refs, _)) = self.wdrag_pieces(ws, pi, skip) else { return };
        let req = reorder::Req { cols: cols as i32, rows: rows as i32, cx: centre.0, cy: centre.1, w: w as i32, h: h as i32, min_w: min.0 as i32, min_h: min.1 as i32 };
        let sol = reorder::calculate_reorder(&base, &req);
        let here = Span::new(col as i32, row as i32, w as i32, h as i32);
        let occupied = reorder::region_occupied(&base, &here);
        let dist = ((centre.0 - (col as f32 + w as f32 / 2.0)).powi(2) + (centre.1 - (row as f32 + h as f32 / 2.0)).powi(2)).sqrt();
        let near = dist < reorder::reorder_radius(w as i32, h as i32);
        let plan = Plan { key: (ws, pi, row, col), sol, refs, base };
        if !occupied {
            if let Some(d) = self.wdrag.as_mut() {
                d.plan = Some(plan);
                d.reorder_at = None;
            }
            self.shake_end();
            self.wdrag_apply_plan();
        } else if near {
            // Hint: what's in the way nudges toward where it would go; the
            // outline waits for the reorder (as Launcher3).
            let hint = self.shake_items(&plan, true);
            if let Some(d) = self.wdrag.as_mut() {
                d.plan = Some(plan);
                d.reorder_at = Some(Instant::now());
            }
            self.shake_start(true, hint);
        } else {
            // Occupied but outside the reorder radius (Launcher3 leaves the
            // last preview up): nothing previews, but the drop solves for
            // this cell, never an older one.
            if let Some(d) = self.wdrag.as_mut() {
                d.plan = Some(plan);
                d.reorder_at = None;
            }
        }
    }

    /// The reorder timer ran out (render tick): apply the cached solution;
    /// the moved items glide (FLIP) then wiggle. No solution: items go home.
    pub(super) fn wdrag_fire_reorder(&mut self) {
        let Some(d) = self.wdrag.as_mut() else { return };
        d.reorder_at = None;
        let has = d.plan.as_ref().is_some_and(|p| p.sol.is_some());
        if !has {
            d.cand = None;
            d.fits = false;
            self.wdrag_restore();
            self.shake_end();
            return;
        }
        self.wdrag_apply_plan();
        let items = self.wdrag.as_ref().and_then(|d| d.plan.as_ref()).map(|p| self.shake_items(p, false)).unwrap_or_default();
        self.shake_start(false, items);
    }

    /// Icons the plan moves, with their reorder direction: the hint points
    /// at the new cell (from where it shows now), the preview back toward
    /// the original cell.
    fn shake_items(&self, plan: &Plan, hint: bool) -> Vec<(lay::Item, (f32, f32), u32)> {
        let Some(sol) = &plan.sol else { return vec![] };
        let (ws, pi, ..) = plan.key;
        let Some(page) = self.layout.workspaces.get(ws).and_then(|w| w.pages.get(pi)) else { return vec![] };
        let snap = self.wdrag.as_ref().and_then(|d| d.snap.as_ref()).filter(|s| s.ws == ws && s.page == page.id);
        let mut out = vec![];
        // 0..60 ms start delays (Launcher3: Math.random() * 60), seeded once here.
        let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9e37, |d| d.subsec_nanos());
        let here = self.wdrag.as_ref().map(|d| Span::new(plan.key.3 as i32, plan.key.2 as i32, d.w as i32, d.h as i32));
        for k in sol.moved(&plan.base) {
            if hint && here.is_some_and(|r| !plan.base[k].at.intersects(&r)) {
                continue; // Launcher3 MODE_HINT: only what the drop region covers nudges
            }
            let Ref::Cell(i) = plan.refs[k] else { continue };
            let Some(item) = snap.map_or(page.cells.get(i), |s| s.cells.get(i)).map(|c| c.item.clone()) else { continue };
            let (to, orig) = (sol.items[k], plan.base[k].at);
            // Shown now: its temp cell (visual rows) when a reorder is up, else the original.
            let shown = match snap {
                Some(_) => page.cells.iter().find(|c| c.item == item).map_or((orig.x, orig.y), |c| (c.col as i32, c.row as i32)),
                None => (orig.x, orig.y),
            };
            let v = if hint { unit(to.x - shown.0, to.y - shown.1) } else { unit(orig.x - to.x, orig.y - to.y) };
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            out.push((item, v, (seed >> 8) % 61));
        }
        out
    }

    fn shake_start(&mut self, hint: bool, items: Vec<(lay::Item, (f32, f32), u32)>) {
        if items.is_empty() || tang_ui::pill::reduce_motion() {
            self.shake_end();
            return;
        }
        // The replaced shake's current offsets carry over and fade (no jump).
        let now = Instant::now();
        let carry = self.shake_carry(now);
        self.shake = Some(Shake { hint, since: now, items, ending: None, carry });
        self.icons_moving.set(true);
    }

    /// Every icon's current shake offset, frozen (only on replacement).
    fn shake_carry(&self, now: Instant) -> Vec<(lay::Item, (f32, f32, f32))> {
        let Some(s) = self.shake.as_ref() else { return vec![] };
        let mut out: Vec<(lay::Item, (f32, f32, f32))> = vec![];
        for i in s.items.iter().map(|(i, _, _)| i).chain(s.carry.iter().map(|(i, _)| i)) {
            if out.iter().any(|(o, _)| o == i) {
                continue;
            }
            if let Some(l) = s.norm(i, now) {
                out.push((i.clone(), l));
            }
        }
        out
    }

    /// Wiggles come to rest (150 ms) instead of stopping dead.
    pub(super) fn shake_end(&mut self) {
        if let Some(s) = self.shake.as_mut() {
            if s.ending.is_none() {
                s.ending = Some(Instant::now());
                self.icons_moving.set(true);
            }
        }
    }

    /// Restore, then write the plan's solution into the page (visual rows;
    /// the drop normalises them back to data rows).
    fn wdrag_apply_plan(&mut self) {
        self.wdrag_restore();
        let cols = self.geo.cols.max(1);
        let Some(d) = self.wdrag.as_ref() else { return };
        let Some(plan) = d.plan.clone() else { return };
        let (ws, pi, ..) = plan.key;
        let Some(sol) = plan.sol else {
            if let Some(d) = self.wdrag.as_mut() {
                d.fits = false;
            }
            return;
        };
        let Some(page) = self.layout.workspaces.get(ws).and_then(|x| x.pages.get(pi)) else { return };
        let page_id = page.id.clone();
        let mine: Vec<lay::HostedWidget> = self.layout.widgets.iter().filter(|x| self.layout.widget_on(x, ws, &page_id)).cloned().collect();
        let shift = lay::fill_shift(&lay::with_widget_blocks(&page.cells, &mine, cols, None), self.geo.rows);
        let snap = Snap { ws, page: page_id, cells: page.cells.clone(), ats: mine.iter().map(|x| (x.id, x.at)).collect(), shift };
        let mut cells = page.cells.clone();
        for c in cells.iter_mut() {
            c.row += shift;
        }
        for (k, r) in plan.refs.iter().enumerate() {
            let to = sol.items[k];
            match *r {
                Ref::Cell(i) => {
                    if let Some(c) = cells.get_mut(i) {
                        c.row = to.y as u32;
                        c.col = to.x as u32;
                    }
                }
                Ref::Widget(_) => {}
            }
        }
        if let Some(p) = self.layout.workspaces.get_mut(ws).and_then(|x| x.pages.get_mut(pi)) {
            p.cells = cells;
        }
        let ids: Vec<i32> = mine.iter().map(|x| x.id).collect();
        for x in self.layout.widgets.iter_mut().filter(|x| ids.contains(&x.id)) {
            let k = plan.refs.iter().position(|r| *r == Ref::Widget(x.id));
            if let Some(a) = &mut x.at {
                match k {
                    Some(k) => *a = Pos { row: sol.items[k].y as u32, col: sol.items[k].x as u32 },
                    None => a.row += shift,
                }
            }
        }
        if let Some(d) = self.wdrag.as_mut() {
            d.snap = Some(snap);
            d.fits = true;
            d.cand = Some((ws, pi, sol.at.y as u32, sol.at.x as u32, sol.at.w as u32, sol.at.h as u32));
        }
    }

    /// While a candidate holds the page in visual rows, the fill shift is
    /// pinned to 0 (a marker in the last row): `Some(row)` to add.
    pub(super) fn wdrag_floor(&self, ws: usize, page: &str) -> Option<u32> {
        let d = self.wdrag.as_ref()?;
        let s = d.snap.as_ref()?;
        if s.ws == ws && s.page == page && self.geo.rows > 0 { Some(self.geo.rows - 1) } else { None }
    }

    /// Page turn while held at the edge (render tick): the old page gets its
    /// icons back first, then the candidate is recomputed on the new page.
    pub(super) fn wdrag_flip(&mut self, dir: i32) {
        self.wdrag_restore();
        self.shake_end();
        if let Some(d) = self.wdrag.as_mut() {
            d.key = None;
            d.plan = None;
            d.reorder_at = None;
            d.cand = None;
            d.fits = false;
        }
        self.flip_page(dir);
        if let Some(p) = self.wdrag.as_ref().map(|d| d.pos) {
            self.widget_drag_move(p);
        }
    }

    /// Ghost rect (window px) under the finger.
    pub(super) fn wdrag_ghost(&self) -> Option<[f32; 4]> {
        let d = self.wdrag.as_ref().filter(|d| d.lifted)?;
        let g = self.geo;
        Some([f32::from(d.pos.x) - d.grab.0, f32::from(d.pos.y) - d.grab.1, d.w as f32 * g.cell_w, d.h as f32 * g.cell_h])
    }

    /// Slot of a dropped Android widget still binding / configuring.
    pub(super) fn pending_rect(&self) -> Option<[f32; 4]> {
        let pw = self.pending_widget.as_ref().filter(|p| p.undo.is_some())?;
        self.widget_rects.iter().find(|(id, _)| *id == pw.id).map(|(_, r)| *r)
    }

    /// Footprint rect of the candidate (window px).
    pub(super) fn wdrag_cell_rect(&self) -> Option<[f32; 4]> {
        let d = self.wdrag.as_ref().filter(|d| d.lifted)?;
        let (_, _, row, col, w, h) = d.cand?;
        let g = self.geo;
        let full_top = g.dock_top - g.rows as f32 * g.cell_h;
        Some([g.x0 + col as f32 * g.cell_w, full_top + row as f32 * g.cell_h, w as f32 * g.cell_w, h as f32 * g.cell_h])
    }

    /// Release (`Some`) or cancel (`None`: Back, HOME, a cancelled touch).
    pub(super) fn widget_drag_end(&mut self, p: Option<gpui::Point<gpui::Pixels>>, cx: &mut Context<Self>) {
        if let Some(p) = p {
            self.widget_drag_move(p);
            // Released before the reorder dwell: solve now (Launcher3 drops
            // into an occupied cell with its solution).
            if self.wdrag.as_ref().is_some_and(|d| d.reorder_at.is_some()) {
                self.wdrag_fire_reorder();
            }
        }
        // Launcher3 `acceptDrop` / `onDrop`: the cached solution (even one
        // still waiting on the timer) is the drop; none = no room.
        let on_grid = self.wdrag.as_ref().is_some_and(|d| d.lifted && d.key.is_some());
        let solvable = on_grid && self.wdrag.as_ref().and_then(|d| d.plan.as_ref()).is_some_and(|pl| pl.sol.is_some() && self.wdrag.as_ref().and_then(|d| d.key).is_some_and(|(ws, pi, r, c)| pl.key == (ws, pi, r, c)));
        if p.is_some() && solvable {
            self.wdrag_apply_plan();
        }
        self.shake_end();
        // The ghost's exit starts under the finger and, on a drop, glides
        // (and resizes) into its cell while it fades; a refused drop glides
        // back to where it came from.
        let ghost = self.wdrag_ghost();
        if let Some(r) = ghost {
            let rm = self.fx.rm();
            let m = &mut self.fx;
            m.wdrag.sync(&mut m.a, Some(&r), rm);
            *self.wdrag_exit.borrow_mut() = Some((r, r, Instant::now()));
        }
        let lands = p.is_some() && solvable && self.wdrag.as_ref().is_some_and(|d| d.fits && d.cand.is_some());
        self.wdrag_land = if lands { self.wdrag_cell_rect() } else { self.wdrag.as_ref().filter(|d| d.lifted && p.is_some()).and_then(|d| d.src_rect) };
        self.edge_hold = None;
        // motion: exits via fx.wdrag (the ghost glides to its cell / back home and fades)
        let Some(mut d) = self.wdrag.take() else { return };
        if !lands {
            if let Some(s) = d.snap.take() {
                self.restore_snap(&s);
            }
            if d.lifted {
                if p.is_some() {
                    self.buzz(actions::Haptic::Reject);
                    if on_grid {
                        actions::toast(NO_ROOM);
                    }
                }
                self.back_to_drag_source(Some(d.src_ws), d.src_page);
            }
            return;
        }
        let (ws, pi, row, col, cw, ch) = d.cand.unwrap();
        let snap = d.snap.take().unwrap();
        let Some(page_id) = self.layout.workspaces.get(ws).and_then(|x| x.pages.get(pi)).map(|p| p.id.clone()) else { return };
        let tag = self.layout.widget_ws_tag(ws);
        let at = Some(Pos { row, col });
        let (w, h) = (cw as u8, ch as u8);
        match d.kind.clone() {
            WKind::Existing(id) => {
                if let Some(x) = self.layout.widgets.iter_mut().find(|x| x.id == id) {
                    x.at = at;
                    x.cols = w;
                    x.rows = h;
                    x.page = page_id.clone();
                    x.ws = tag;
                }
                if let Some(ed) = self.widget_edit.as_mut() {
                    ed.cand = None;
                    ed.pan = None;
                }
            }
            WKind::New { provider, tang: true, .. } => {
                let id = self.layout.next_tang_id();
                self.layout.widgets.push(lay::HostedWidget { id, provider: provider.clone(), rows: h, min_rows: 1, at, cols: w, page: page_id.clone(), ws: tag, min_cols: 0, max_cols: 0, max_rows: 0 });
                self.tang_widget_added(&provider);
            }
            WKind::New { provider, serial, tang: false } => match launcher_android_bridge::widgets::add(&provider, serial) {
                Some(id) => {
                    let sp = d.lim.unwrap_or(lay::Spans { min: (1, 1), def: (w as u32, h as u32), max: (0, 0), handles: (true, true) });
                    let (min_cols, min_rows, max_cols, max_rows) = limit_fields(&sp);
                    self.layout.widgets.push(lay::HostedWidget { id, provider: provider.clone(), rows: h, min_rows, at, cols: w, page: page_id.clone(), ws: tag, min_cols, max_cols, max_rows });
                    // The pages this drag opened stay known so an undo can prune them.
                    let made = self.drag_new_pages.clone();
                    self.pending_widget = Some(PendingWidget { id, provider, sp, undo: Some(snap.clone()), made, src: (d.src_ws, d.src_page) });
                }
                None => {
                    self.wdrag_land = None;
                    self.restore_snap(&snap);
                    self.buzz(actions::Haptic::Reject);
                    self.back_to_drag_source(Some(d.src_ws), d.src_page);
                    actions::toast("Dang, that widget wouldn't hang.");
                    return;
                }
            },
        }
        self.normalize_page(ws, &page_id);
        self.buzz(actions::Haptic::Confirm);
        self.prune_drag_pages(ws, pi);
        self.save_layout(cx);
    }

    /// Page `page` of `ws` back to data rows (top used row = 0).
    fn normalize_page(&mut self, ws: usize, page: &str) {
        let here: Vec<i32> = self.layout.widgets.iter().filter(|w| self.layout.widget_on(w, ws, page)).map(|w| w.id).collect();
        let Some(p) = self.layout.workspaces.get_mut(ws).and_then(|w| w.pages.iter_mut().find(|p| p.id == page)) else { return };
        let mut cells = std::mem::take(&mut p.cells);
        let (mut mine, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.layout.widgets).into_iter().partition(|w| here.contains(&w.id));
        lay::normalize_top_all(&mut cells, &mut mine);
        self.layout.widgets = mine.into_iter().chain(others).collect();
        if let Some(p) = self.layout.workspaces.get_mut(ws).and_then(|w| w.pages.iter_mut().find(|p| p.id == page)) {
            p.cells = cells;
        }
    }

    /// Bind / configure said no to a dropped widget: its placeholder fades
    /// (fx.wdrag_pending), the icons slide back (home cells' FLIP), pages the
    /// drag opened are pruned and the source page shows again.
    pub(super) fn undo_widget_drop(&mut self, pw: &PendingWidget, undo: &Snap) {
        let (cols, rows) = (self.geo.cols.max(1), self.geo.rows.max(1));
        unplace(&mut self.layout, pw, cols, rows);
        self.normalize_page(undo.ws, &undo.page);
        self.drag_new_pages = pw.made.clone();
        self.back_to_drag_source(Some(pw.src.0), pw.src.1);
        self.layout_dirty = true;
        self.buzz(actions::Haptic::Reject);
        actions::toast("No bind, no thang. Dang!");
    }

    /// Ghost + footprint, entering and leaving through `fx.wdrag`.
    pub(super) fn wdrag_view(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.themes.active().clone();
        let ds = self.fx.ds();
        let mut out = vec![];
        // Pending Android drop: a placeholder holds its slot until bind /
        // configure answer, then fades (yes: the native view takes over).
        if let Some(&r) = self.fx.wdrag_pending.drawn().filter(|_| self.fx.wdrag_pending.mounted()) {
            let a = self.fx.wdrag_pending.look(&self.fx.a, ds).alpha.clamp(0.0, 1.0);
            out.push(div().absolute().left(px(r[0] + 2.0)).top(px(r[1] + 2.0)).w(px((r[2] - 4.0).max(0.0))).h(px((r[3] - 4.0).max(0.0)))
                .rounded(px(16.0)).bg(ca(t.surface(), 0x90)).border_2().border_color(ca(t.accent(), 0x80)).opacity(a)
                .flex().items_center().justify_center()
                .child(div().ty(Type::P).text_color(c(t.text_dim())).child("Hang tight, gang"))
                .into_any_element());
        }
        // Footprint: own presence (fades on / off the grid), springs between
        // cells; accent when it fits, dim when not.
        if let Some(&(r, fits)) = self.fx.wdrag_cell.drawn().filter(|_| self.fx.wdrag_cell.mounted()) {
            let a = self.fx.wdrag_cell.look(&self.fx.a, ds).alpha.clamp(0.0, 1.0);
            let r = self.spring_rect(&self.wdrag_cell_anim, r);
            let col = if fits { c(t.accent()) } else { ca(t.text_dim(), 0x99) };
            out.push(div().absolute().left(px(r[0] + 2.0)).top(px(r[1] + 2.0)).w(px((r[2] - 4.0).max(0.0))).h(px((r[3] - 4.0).max(0.0))).rounded(px(16.0)).border_2().border_color(col).bg(ca(t.accent(), if fits { 0x22 } else { 0x00 })).opacity(a).into_any_element());
        }
        let Some(d) = self.wdrag.as_ref().filter(|d| d.lifted) else {
            // Exit: the ghost fades, gliding to its cell on a drop.
            let Some(&r) = self.fx.wdrag.drawn().filter(|_| self.fx.wdrag.mounted()) else { return out };
            let r = match self.wdrag_land {
                Some(l) => self.spring_rect(&self.wdrag_exit, l),
                None => r,
            };
            let a = self.fx.wdrag.look(&self.fx.a, ds).alpha.clamp(0.0, 1.0);
            out.push(div().absolute().left(px(r[0] + 2.0)).top(px(r[1] + 2.0)).w(px((r[2] - 4.0).max(0.0))).h(px((r[3] - 4.0).max(0.0)))
                .rounded(px(16.0)).bg(ca(t.surface(), 0xb0)).border_2().border_color(c(t.accent())).opacity(a).into_any_element());
            return out;
        };
        let Some(r) = self.wdrag_ghost() else { return out };
        let content: AnyElement = match &d.kind {
            WKind::Existing(id) => {
                let prov = self.layout.widgets.iter().find(|w| w.id == *id).map(|w| w.provider.clone()).unwrap_or_default();
                self.ghost_content(&prov, r, cx)
            }
            WKind::New { provider, .. } => self.ghost_content(provider, r, cx),
        };
        out.push(
            div()
                .absolute()
                .left(px(r[0]))
                .top(px(r[1]))
                .w(px(r[2]))
                .h(px(r[3]))
                .rounded(px(16.0))
                .bg(ca(t.surface(), 0xd0))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .shadow(vec![
                    gpui::BoxShadow { color: gpui::hsla(0.0, 0.0, 0.0, 0.35), offset: gpui::point(px(0.0), px(12.0)), blur_radius: px(16.0), spread_radius: px(-4.0), inset: false },
                    gpui::BoxShadow { color: c(t.accent()).into(), offset: gpui::point(px(4.0), px(4.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: false },
                ])
                .child(content)
                .into_any_element(),
        );
        out
    }

    fn ghost_content(&self, provider: &str, r: [f32; 4], cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        match provider {
            lay::TANG_WORDMARK => super::wordmark(&t, r[3], &self.wordmark_label(), r[2]),
            lay::TANG_WORKSPACES => self.workspace_chips(r[2], cx),
            // Pixel lifts the widget itself, not a name card (the label also sat over the live slot).
            lay::TANG_GLANCE => self.glance_view(&t, r[2], r[3], cx),
            p => match self.widget_previews.get(p) {
                Some(im) => img(im.clone()).w(px((r[2] - 16.0).max(16.0))).h(px((r[3] - 16.0).max(16.0))).into_any_element(),
                None => div().ty(Type::P).text_color(c(t.text())).child(self.package_label(p.split('/').next().unwrap_or(""))).into_any_element(),
            },
        }
    }
}

/// Long-press listener over a Widgets picker row: lifts that widget.
pub(super) fn picker_lift(entity: gpui::WeakEntity<LauncherView>, provider: String, serial: u64, tang: bool, sp: lay::Spans) -> AnyElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // Rows scrolled under the header don't take presses.
            let visible = bounds.intersect(&window.content_mask().bounds);
            let (entity, provider) = (entity.clone(), provider.clone());
            window.on_mouse_event(move |e: &gpui::LongPressEvent, phase, window, cx| {
                if !phase.bubble() || e.phase != gpui::TouchPhase::Started || !visible.contains(&e.start_position) {
                    return;
                }
                let Some(entity) = entity.upgrade() else { return };
                let took = entity.update(cx, |v, cx| {
                    if v.wdrag.is_some() || v.pending_widget.is_some() || v.widget_picker.is_none() {
                        return false;
                    }
                    v.lift_new_widget(provider.clone(), serial, tang, sp, e.position);
                    cx.notify();
                    true
                });
                if took {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}
