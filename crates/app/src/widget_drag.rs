//! Widgets act like any other Android widget: lifted from the Widgets picker
//! (long-press a preview) or moved in edit mode, a widget-sized ghost tracks
//! the finger 1:1 over home, holding at a screen edge turns the page, icons
//! under the footprint slide aside (Pixel-style, live, through the home
//! cells' FLIP) and the drop lands on release. While a candidate fits, the
//! page holds the pushed icons in *visual* rows (data row = visual row; the
//! fill shift is pinned to 0, see `wdrag_floor`) so the snap never drifts;
//! the drop normalises them back to data rows. Cancel / reject restore the
//! snapshot (icons FLIP back) and the ghost fades out through `fx.wdrag`.

use std::time::Instant;

use gpui::{div, img, prelude::*, px, AnyElement, Context};
use launcher_android_bridge::actions;
use launcher_core::layout::{self as lay, Cell, Pos};
use tang_ui::{c, ca, Type, TypeExt};

use super::{LauncherView, TOUCH_SLOP};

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
    /// Candidate (ws, page index, visual row, col); None = off the grid.
    key: Option<(usize, usize, u32, u32)>,
    pub(crate) fits: bool,
    snap: Option<Snap>,
}

/// A dropped Android widget waiting on bind / configure.
pub(crate) struct PendingWidget {
    pub(crate) id: i32,
    pub(crate) provider: String,
    pub(crate) rows: u8,
    pub(crate) span: u8,
    /// Dropped from the picker: already placed; this undoes it on a no.
    pub(crate) undo: Option<Snap>,
    /// Pages the drag opened (pruned again if the drop is undone).
    made: Vec<(usize, String)>,
    /// Where the drag started (shown again on an undo).
    src: (usize, Option<usize>),
}

impl PendingWidget {
    /// Tap-add: placed only once bind / configure say yes.
    pub(crate) fn tap(id: i32, provider: String, rows: u8, span: u8) -> Self {
        PendingWidget { id, provider, rows, span, undo: None, made: vec![], src: (0, None) }
    }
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
    pub(super) fn lift_new_widget(&mut self, provider: String, serial: u64, tang: bool, w: u8, h: u8, at: gpui::Point<gpui::Pixels>) {
        let g = self.geo;
        let (w, h) = ((w as u32).clamp(1, g.cols.max(1)), (h as u32).max(1));
        let grab = (w as f32 * g.cell_w / 2.0, h as f32 * g.cell_h / 2.0);
        self.widget_picker = None; // motion: exits via fx.widget_picker
        self.start_wdrag(WKind::New { provider, serial, tang }, w, h, at, grab, true);
    }

    /// Long-press on a placed Tang widget: armed; it lifts past the touch slop.
    pub(super) fn arm_widget_lift(&mut self, id: i32, at: gpui::Point<gpui::Pixels>) {
        let Some((_, r)) = self.widget_rects.iter().find(|(w, _)| *w == id).copied() else { return };
        let Some(wd) = self.layout.widgets.iter().find(|w| w.id == id && w.at.is_some()) else { return };
        let (w, h) = wd.span(self.geo.cols.max(1));
        let grab = (f32::from(at.x) - r[0], f32::from(at.y) - r[1]);
        self.start_wdrag(WKind::Existing(id), w, h, at, grab, false);
    }

    /// Edit-mode Move pan: the widget lifts and follows the pan.
    pub(super) fn lift_from_edit(&mut self, id: i32, start: gpui::Point<gpui::Pixels>, r: [f32; 4]) -> bool {
        let Some(wd) = self.layout.widgets.iter().find(|w| w.id == id && w.at.is_some()) else { return false };
        let (w, h) = wd.span(self.geo.cols.max(1));
        let grab = (f32::from(start.x) - r[0], f32::from(start.y) - r[1]);
        self.start_wdrag(WKind::Existing(id), w, h, start, grab, true);
        if let Some(d) = self.wdrag.as_mut() {
            d.pan = Some((start, 0.0, 0.0));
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
        let key = match (on_grid, self.layout.grid_index(ws)) {
            (true, Some(page)) => {
                let full_top = g.dock_top - g.rows as f32 * g.cell_h;
                let (gx, gy) = (x - d.grab.0 - g.x0, y - d.grab.1 - full_top);
                let col = ((gx / g.cell_w).round().max(0.0) as u32).min(g.cols - d.w);
                let row = ((gy / g.cell_h).round().max(0.0) as u32).min(g.rows - d.h);
                Some((ws, page, row, col))
            }
            _ => None,
        };
        if key != d.key {
            self.wdrag_apply(key);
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

    /// Put the page back the way it was before the live push-aside.
    pub(super) fn wdrag_restore(&mut self) {
        let Some(s) = self.wdrag.as_mut().and_then(|d| d.snap.take()) else { return };
        self.restore_snap(&s);
        if let Some(d) = self.wdrag.as_mut() {
            d.key = None;
            d.fits = false;
        }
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

    /// New candidate: restore the old one, then push icons aside here if the
    /// page can fit them (else the footprint shows as a reject).
    fn wdrag_apply(&mut self, key: Option<(usize, usize, u32, u32)>) {
        self.wdrag_restore();
        let (cols, rows) = (self.geo.cols.max(1), self.geo.rows);
        let Some(d) = self.wdrag.as_mut() else { return };
        d.key = key;
        let Some((ws, pi, row, col)) = key else { return };
        let skip = match d.kind {
            WKind::Existing(id) => Some(id),
            WKind::New { .. } => None,
        };
        let (w, h) = (d.w, d.h);
        let Some(page) = self.layout.workspaces.get(ws).and_then(|x| x.pages.get(pi)) else { return };
        let page_id = page.id.clone();
        let mine: Vec<lay::HostedWidget> = self.layout.widgets.iter().filter(|x| self.layout.widget_on(x, ws, &page_id)).cloned().collect();
        let shift = lay::fill_shift(&lay::with_widget_blocks(&page.cells, &mine, cols, None), rows);
        let vis: Vec<Cell> = page.cells.iter().map(|c| Cell { row: c.row + shift, col: c.col, item: c.item.clone() }).collect();
        let blocks: Vec<Pos> = mine
            .iter()
            .filter(|x| Some(x.id) != skip)
            .flat_map(|x| x.covered(cols))
            .map(|p| Pos { row: p.row + shift, col: p.col })
            .collect();
        let Some(pushed) = lay::push_aside(&vis, &blocks, cols, rows, Pos { row, col }, w, h) else { return };
        let snap = Snap { ws, page: page_id, cells: page.cells.clone(), ats: mine.iter().map(|x| (x.id, x.at)).collect() };
        if let Some(p) = self.layout.workspaces.get_mut(ws).and_then(|x| x.pages.get_mut(pi)) {
            p.cells = pushed;
        }
        let ids: Vec<i32> = mine.iter().map(|x| x.id).collect();
        for x in self.layout.widgets.iter_mut().filter(|x| ids.contains(&x.id)) {
            if let Some(a) = &mut x.at {
                a.row += shift;
            }
        }
        if let Some(d) = self.wdrag.as_mut() {
            d.snap = Some(snap);
            d.fits = true;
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
        let (_, _, row, col) = d.key?;
        let g = self.geo;
        let full_top = g.dock_top - g.rows as f32 * g.cell_h;
        Some([g.x0 + col as f32 * g.cell_w, full_top + row as f32 * g.cell_h, d.w as f32 * g.cell_w, d.h as f32 * g.cell_h])
    }

    /// Release (`Some`) or cancel (`None`: Back, HOME, a cancelled touch).
    pub(super) fn widget_drag_end(&mut self, p: Option<gpui::Point<gpui::Pixels>>, cx: &mut Context<Self>) {
        if let Some(p) = p {
            self.widget_drag_move(p);
        }
        // The ghost's exit starts under the finger and, on a drop, glides to
        // its cell while it fades (a reject fades where it was).
        let ghost = self.wdrag_ghost();
        if let Some(r) = ghost {
            let rm = self.fx.rm();
            let m = &mut self.fx;
            m.wdrag.sync(&mut m.a, Some(&r), rm);
            *self.wdrag_exit.borrow_mut() = Some((r, r, Instant::now()));
        }
        let lands = p.is_some() && self.wdrag.as_ref().is_some_and(|d| d.lifted && d.fits && d.key.is_some());
        self.wdrag_land = self.wdrag_cell_rect().filter(|_| lands);
        self.edge_hold = None;
        // motion: exits via fx.wdrag (the ghost fades at its last rect)
        let Some(mut d) = self.wdrag.take() else { return };
        let ok = p.is_some() && d.lifted && d.fits && d.key.is_some();
        if !ok {
            if let Some(s) = d.snap.take() {
                self.restore_snap(&s);
            }
            if d.lifted {
                if p.is_some() {
                    self.buzz(actions::Haptic::Reject);
                }
                self.back_to_drag_source(Some(d.src_ws), d.src_page);
            }
            return;
        }
        let (ws, pi, row, col) = d.key.unwrap();
        let snap = d.snap.take().unwrap();
        let Some(page_id) = self.layout.workspaces.get(ws).and_then(|x| x.pages.get(pi)).map(|p| p.id.clone()) else { return };
        let tag = self.layout.widget_ws_tag(ws);
        let at = Some(Pos { row, col });
        let (w, h) = (d.w as u8, d.h as u8);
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
                self.layout.widgets.push(lay::HostedWidget { id, provider: provider.clone(), rows: h, min_rows: h, at, cols: w, page: page_id.clone(), ws: tag });
                self.tang_widget_added(&provider);
            }
            WKind::New { provider, serial, tang: false } => match launcher_android_bridge::widgets::add(&provider, serial) {
                Some(id) => {
                    self.layout.widgets.push(lay::HostedWidget { id, provider: provider.clone(), rows: h, min_rows: h, at, cols: w, page: page_id.clone(), ws: tag });
                    // The pages this drag opened stay known so an undo can prune them.
                    let made = self.drag_new_pages.clone();
                    self.pending_widget = Some(PendingWidget { id, provider, rows: h, span: w, undo: Some(snap.clone()), made, src: (d.src_ws, d.src_page) });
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
            lay::TANG_GLANCE => div().ty(Type::P).text_color(c(t.text())).child("The Lowdown").into_any_element(),
            p => match self.widget_previews.get(p) {
                Some(im) => img(im.clone()).w(px((r[2] - 16.0).max(16.0))).h(px((r[3] - 16.0).max(16.0))).into_any_element(),
                None => div().ty(Type::P).text_color(c(t.text())).child(self.package_label(p.split('/').next().unwrap_or(""))).into_any_element(),
            },
        }
    }
}

/// Long-press listener over a Widgets picker row: lifts that widget.
pub(super) fn picker_lift(entity: gpui::WeakEntity<LauncherView>, provider: String, serial: u64, tang: bool, w: u8, h: u8) -> AnyElement {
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
                    v.lift_new_widget(provider.clone(), serial, tang, w, h, e.position);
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
