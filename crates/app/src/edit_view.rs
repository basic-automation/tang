//! Phase 5 home edit mode: "Edit workspaces" (add, rename, reorder, set
//! default, delete, per-workspace theme), "Edit pages" (page cards: reorder,
//! ✕ remove, ⌂ home page, + Add a page), and the theme picker sheet.
//! Reached from the home long-press menu only.

use gpui::{
    canvas, div, img, prelude::*, px, AnimationExt, AnyElement, Context, LongPressEvent,
    MouseButton, MouseDownEvent, SharedString, TouchPhase,
};
use tang_core::a11y as ax;
use tang_core::pager::PageKind;
use tang_theme::bundle::{Backdrop, Bundle};
use tang_ui::{c, ca, Type, TypeExt};

use super::{popup, text_input, FocusedField, LauncherView, TextFieldState};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Edit {
    Workspaces,
    Pages,
}

/// A destructive step waiting on the confirm sheet.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Confirm {
    DeleteWorkspace(String),
    /// (workspace, page id, pins on it)
    RemovePage(usize, String, usize),
}

#[derive(Default)]
pub(super) struct EditState {
    pub screen: Option<Edit>,
    pub confirm: Option<Confirm>,
    /// Workspace whose name the keyboard edits.
    pub renaming: Option<String>,
    /// The name being edited; it starts fully selected (real select-all).
    pub rename_text: TextFieldState,
    pub add_page: bool,
    /// Workspace card whose ⋮ overflow menu is open (Rename, Set as default, Delete…).
    pub ws_menu: Option<String>,
    /// When an outside press last closed `ws_menu` (so that press's ⋮ tap doesn't reopen it).
    pub ws_menu_closed: Option<std::time::Instant>,
    /// Theme picker open, for `None` = the default bundle, or a workspace id.
    pub picker: Option<Option<String>>,
    /// Card being dragged (long-press): its index and the slot under the finger.
    pub drag: Option<CardDrag>,
    /// Cards as last painted (window px) → index, for drag hit tests.
    pub cards: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, usize)>>>,
    /// The edit body's scroll, so a rename can lift its field above the IME.
    pub scroll: gpui::ScrollHandle,
    /// The name field being renamed, as last painted (window px).
    pub rename_probe: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// A11 (P4): workspace / page card FLIP + insert / remove, and the
    /// bounds their prepaint recorded (a dropped card lands from the finger).
    pub ws_flip: tang_ui::flip::Flip<u64>,
    pub pg_flip: tang_ui::flip::Flip<u64>,
    pub flip_rec: super::FlipRec<u64>,
}

fn renaming_of(v: &LauncherView, id: &str) -> bool {
    v.edit.renaming.as_deref() == Some(id)
}

fn edit_key(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

impl LauncherView {
    /// A11: run a card list's FLIP; returns key -> look and the leaving keys.
    fn edit_flip(
        &self,
        flip: &tang_ui::flip::Flip<u64>,
        keys: &[u64],
    ) -> (
        std::collections::HashMap<u64, tang_ui::flip::RowFx>,
        Vec<(u64, tang_ui::flip::RowFx)>,
    ) {
        for (k, b) in self.edit.flip_rec.borrow_mut().drain(..) {
            flip.record(&k, b);
        }
        let (rows, moving) = flip.frame(
            keys,
            std::time::Instant::now(),
            self.motion_k_raw(),
            tang_ui::pill::reduce_motion(),
        );
        if moving {
            self.icons_moving.set(true);
        }
        let leaving = rows.iter().filter(|(_, f)| f.leaving).copied().collect();
        (rows.into_iter().collect(), leaving)
    }

    fn edit_card_fx(
        &self,
        key: u64,
        fx: tang_ui::flip::RowFx,
        card: impl IntoElement,
    ) -> AnyElement {
        let probe = super::flip_probe((self.edit.flip_rec.clone(), key), fx);
        let card = div().relative().child(card).child(probe);
        if fx.is_rest() {
            return card.into_any_element();
        }
        div()
            .relative()
            .left(px(fx.dx))
            .top(px(fx.dy))
            .opacity(fx.alpha)
            .child(card)
            .into_any_element()
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CardDrag {
    pub from: usize,
    pub over: usize,
    pub pos: gpui::Point<gpui::Pixels>,
    pub start: gpui::Point<gpui::Pixels>,
}

/// Long-press a card, drag, release: reorder (workspace cards or page cards).
fn card_tracker(entity: gpui::WeakEntity<LauncherView>) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let entity = entity.clone();
            window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let Some(entity) = entity.upgrade() else {
                    return;
                };
                let claimed = entity.update(cx, |v, cx| {
                    let hit = v
                        .edit
                        .cards
                        .borrow()
                        .iter()
                        .find(|(b, _)| b.contains(&e.position))
                        .map(|(_, i)| *i);
                    match e.phase {
                        TouchPhase::Started => {
                            if let Some(i) = hit {
                                v.buzz(tang_android_bridge::actions::Haptic::LongPress);
                                v.edit.drag = Some(CardDrag {
                                    from: i,
                                    over: i,
                                    pos: e.position,
                                    start: e.position,
                                });
                            }
                        }
                        _ if v.edit.drag.is_none() => {}
                        TouchPhase::Moved => {
                            if let Some(d) = v.edit.drag.as_mut() {
                                d.pos = e.position;
                                // The lifted card rides under the finger: look past it.
                                let from = d.from;
                                let hit = v
                                    .edit
                                    .cards
                                    .borrow()
                                    .iter()
                                    .find(|(b, i)| *i != from && b.contains(&e.position))
                                    .map(|(_, i)| *i);
                                if let Some(i) = hit {
                                    if i != d.over {
                                        d.over = i;
                                        v.buzz(tang_android_bridge::actions::Haptic::ClockTick);
                                    }
                                }
                            }
                        }
                        TouchPhase::Ended => {
                            // motion: static (the dropped card lands via the A11 FLIP from its drawn position)
                            if let Some(d) = v.edit.drag.take() {
                                v.drop_card(d.from, d.over);
                            }
                        }
                        _ => v.edit.drag = None,
                    }
                    cx.notify();
                    e.phase == TouchPhase::Started && v.edit.drag.is_some()
                });
                // Claim the long press: otherwise the recognizer drops it and
                // its moves / end never arrive (the card stayed lifted).
                if claimed {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
}

/// Child that records its parent's bounds as card `i`.
fn card_probe(
    cards: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, usize)>>>,
    i: usize,
) -> AnyElement {
    canvas(
        move |b, _, _| cards.borrow_mut().push((b, i)),
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

const CARD_W: f32 = 128.0;

impl LauncherView {
    pub(super) fn edit_open(&self) -> bool {
        self.edit.screen.is_some() || self.edit.picker.is_some()
    }

    /// While renaming, keep the name field above `limit` (window px: the
    /// bottom of the area the IME leaves): scroll the body up by the overlap,
    /// measured from the field's last paint.
    fn reveal_rename(&self, limit: f32) {
        let probe = self.edit.rename_probe.take();
        if self.edit.renaming.is_none() || self.edit.drag.is_some() {
            return;
        }
        let Some(b) = probe else { return };
        let over = f32::from(b.origin.y + b.size.height) - limit;
        if over > 0.0 {
            let mut off = self.edit.scroll.offset();
            off.y -= px(over);
            self.edit.scroll.set_offset(off);
        }
    }

    /// Back in edit mode: innermost first. Returns whether it handled Back.
    pub(super) fn edit_back(&mut self) -> bool {
        if self.edit.confirm.take().is_some() {
            return true;
        }
        if std::mem::take(&mut self.edit.add_page) {
            return true;
        }
        if self.edit.ws_menu.take().is_some() {
            return true;
        }
        if self.edit.renaming.take().is_some() {
            self.blur_field();
            return true;
        }
        if self.edit.picker.take().is_some() || self.edit.screen.take().is_some() {
            self.layout_dirty = true;
            return true;
        }
        false
    }

    /// Start renaming workspace `id`: its name selected, keyboard up.
    pub(super) fn start_workspace_rename(&mut self, id: String) {
        let name = self
            .layout
            .workspaces
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.name.clone())
            .unwrap_or_default();
        self.edit.rename_text = text_input::single(&name, text_input::cap::WORKSPACE);
        self.edit.rename_text.edit.select_all();
        self.edit.rename_text.show_handles(true);
        self.edit.renaming = Some(id);
        self.focus_field(FocusedField::WorkspaceRename);
    }

    /// Enter / blur while renaming: commit (an empty name reverts).
    pub(super) fn workspace_rename_submit(&mut self) {
        let Some(id) = self.edit.renaming.take() else {
            return;
        };
        let _ = self
            .layout
            .rename_workspace(&id, self.edit.rename_text.text());
        self.layout_dirty = true;
        self.blur_field();
    }

    /// A pill control; its accessibility label is the visible `label`.
    fn edit_item(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
    ) -> gpui::Stateful<gpui::Div> {
        let label = label.into();
        self.edit_item_ax(id, label.clone(), label.to_string())
    }

    /// [`Self::edit_item`] with a plain spoken label (glyphs, Tang copy).
    fn edit_item_ax(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        spoken: impl Into<String>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active();
        let id: SharedString = id.into();
        div()
            .id(id.clone())
            .relative()
            .children(self.a11y.mark_slop(
                id.to_string(),
                ax::Role::Button,
                spoken,
                ax::flag::CLICKABLE,
                8.0,
            ))
            .px_3()
            .h(px(32.0))
            .rounded(px(16.0))
            .flex()
            .items_center()
            .ty(Type::P)
            .text_color(c(t.text()))
            .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(16.0, tang_ui::skin::Kind::Raised)) } else { d.bg(c(popup::muted(t))) })
            .child(label.into())
    }

    /// A small pill control (⌂) whose 48 dp hit and a11y node wrap the
    /// 32 dp pill: the hit is 48 tall (pulled back to 32 by negative margins)
    /// and at least 48 wide, pulled back sideways too so the pill row keeps
    /// its design width (the page grid keeps its columns). `fill`/`ink`
    /// colour the pill.
    fn edit_btn_ax(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        spoken: impl Into<String>,
        fill: gpui::Rgba,
        ink: gpui::Rgba,
    ) -> gpui::Stateful<gpui::Div> {
        let id: SharedString = id.into();
        let slop = (popup::ROW_HIT - 32.0) / 2.0;
        div()
            .id(id.clone())
            .relative()
            .h(px(popup::ROW_HIT))
            .my(px(-slop))
            .mx(px(-slop))
            .px(px(slop))
            .min_w(px(popup::ROW_HIT))
            .flex()
            .items_center()
            .justify_center()
            .children(self.a11y.mark(
                id.to_string(),
                ax::Role::Button,
                spoken,
                ax::flag::CLICKABLE,
            ))
            .child(
                div()
                    .h(px(32.0))
                    .min_w(px(32.0))
                    .px_3()
                    .rounded(px(16.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .ty(Type::P)
                    .text_color(ink)
                    .bg(fill)
                    .child(label.into()),
            )
    }

    /// Apply a finished card drag in the open editor.
    fn drop_card(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        match self.edit.screen {
            Some(Edit::Workspaces) => {
                if let Some(&i) = self.layout.workspace_order().get(from) {
                    let id = self.layout.workspaces[i].id.clone();
                    let _ = self.layout.move_workspace(&id, to);
                }
            }
            Some(Edit::Pages) => {
                let ws = self.current_ws();
                if let Some(id) = self
                    .layout
                    .workspaces
                    .get(ws)
                    .and_then(|w| w.pages.get(from))
                    .map(|p| p.id.clone())
                {
                    let _ = self.layout.move_page(ws, &id, to);
                }
            }
            None => return,
        }
        self.buzz(tang_android_bridge::actions::Haptic::Confirm);
        self.layout_dirty = true;
    }

    /// Lift / drop-slot look for card `i` while a card drag runs.
    fn card_drag_style(&self, i: usize, d: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active();
        match self.edit.drag {
            Some(g) if g.from == i => {
                let (dx, dy): (f32, f32) =
                    ((g.pos.x - g.start.x).into(), (g.pos.y - g.start.y).into());
                d.relative()
                    .left(px(dx))
                    .top(px(dy - 6.0))
                    .when(!tang_ui::skin::on(), |d| d.shadow(tang_ui::hard_shadow(t.text(), 3.0, 3.0)))
            }
            // Drop cursor: an accent bar on the side the card will land
            // (before the target when moving back, after it when moving on).
            Some(g) if g.over == i => {
                let bar = div()
                    .absolute()
                    .top(px(8.0))
                    .bottom(px(8.0))
                    .w(px(4.0))
                    .rounded(px(2.0))
                    .bg(c(t.accent()));
                // Painted above the lifted card, which usually hovers over this one.
                d.child(
                    gpui::deferred(if g.over < g.from {
                        bar.left(px(-8.0))
                    } else {
                        bar.right(px(-8.0))
                    })
                    .with_priority(4),
                )
            }
            _ => d,
        }
    }

    /// Edit-mode card preview: workspace `i`'s home grid in miniature (its
    /// icons at their cells, dock row), on the workspace's own theme colours.
    fn ws_preview(&self, i: usize) -> AnyElement {
        let t = self.themes.active();
        let w = &self.layout.workspaces[i];
        let look = self.look_at(&tang_core::look::ws_key(&w.id));
        let th = match look.fixed_palette() {
            Some(palette) => tang_theme::Theme {
                name: "look".into(),
                palette: palette.clone(),
            },
            None => self
                .bundles
                .wallpaper_theme
                .clone()
                .unwrap_or_else(|| t.clone()),
        };
        let cols = self.geo.cols.max(4);
        let rows = self.geo.rows.max(4).min(6);
        let (pw, ph) = (72.0, 120.0);
        let cell = ((pw - 8.0) / cols as f32).min((ph - 28.0) / rows as f32);
        let cells = w
            .home_grid()
            .map(|g| w.pages[g].cells.clone())
            .unwrap_or_default();
        let icon = |item: &tang_core::layout::Item| -> AnyElement {
            let sz = (cell * 0.8).max(4.0);
            match item {
                tang_core::layout::Item::App(id) => match self.icons.get(id) {
                    Some((_, r)) => img(r.clone()).size(px(sz)).into_any_element(),
                    None => div()
                        .size(px(sz))
                        .rounded(px(sz / 2.0))
                        .bg(c(th.accent()))
                        .into_any_element(),
                },
                _ => div()
                    .size(px(sz))
                    .rounded(px(sz / 4.0))
                    .bg(c(th.surface()))
                    .into_any_element(),
            }
        };
        let mut grid = div()
            .relative()
            .w(px(cell * cols as f32))
            .h(px(cell * rows as f32));
        for c0 in cells.iter().filter(|c| c.row < rows && c.col < cols) {
            grid = grid.child(
                div()
                    .absolute()
                    .left(px(c0.col as f32 * cell))
                    .top(px(c0.row as f32 * cell))
                    .size(px(cell))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(&c0.item)),
            );
        }
        let dock = div()
            .flex()
            .gap(px(2.0))
            .children(w.dock.items().take(6).map(|it| icon(it)));
        div()
            .flex_none()
            .w(px(pw))
            .h(px(ph))
            .rounded(px(10.0))
            .bg(c(th.bg()))
            .border_1()
            .border_color(c(th.accent()))
            .p(px(4.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .gap(px(4.0))
            .overflow_hidden()
            .child(grid)
            .child(dock)
            .into_any_element()
    }

    /// One home item in miniature (edit cards): app icon, folder 2 × 2, or a widget block.
    fn mini_item(
        &self,
        item: &tang_core::layout::Item,
        sz: f32,
        shape: u8,
        th: &tang_theme::Theme,
    ) -> AnyElement {
        match item {
            tang_core::layout::Item::App(aid) => match self.card_icon(aid, shape) {
                Some(r) => img(r).size(px(sz)).into_any_element(),
                None => div()
                    .size(px(sz))
                    .rounded(px(sz / 2.0))
                    .bg(c(th.accent()))
                    .into_any_element(),
            },
            tang_core::layout::Item::Folder(fid) => {
                // A folder: its first four apps, 2 × 2, on a surface tile.
                let mini = ((sz - 3.0) / 2.0).floor();
                let apps = self
                    .layout
                    .folder(fid)
                    .map(|f| {
                        f.apps
                            .iter()
                            .take(4)
                            .filter_map(|a| self.card_icon(a, shape).map(|r| img(r).size(px(mini))))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                div()
                    .size(px(sz))
                    .rounded(px(sz / 3.0))
                    .bg(c(th.surface()))
                    .p(px(1.0))
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .gap(px(1.0))
                    .children(apps.into_iter().map(|a| a.flex_none()))
                    .into_any_element()
            }
            _ => div()
                .size(px(sz))
                .rounded(px(sz / 4.0))
                .bg(c(th.surface()))
                .into_any_element(),
        }
    }

    /// Edit pages card body: page `pi` of workspace `wi` in miniature, drawn
    /// as its type looks (grid at its cells over the wallpaper, feed stories
    /// and recording rows on a solid page, radar map with its scrub bar), in
    /// the workspace's theme. Absolute children of a cw × ch card.
    fn page_preview(
        &self,
        wi: usize,
        pi: usize,
        cw: f32,
        ch: f32,
        th: &tang_theme::Theme,
        shape: u8,
    ) -> Vec<AnyElement> {
        let w = &self.layout.workspaces[wi];
        let p = &w.pages[pi];
        let (gx, gy, dock_h) = (6.0_f32, 44.0_f32, 30.0_f32);
        let line = |wd: f32, h: f32, col: gpui::Rgba| {
            div()
                .w(px(wd))
                .h(px(h))
                .rounded(px(h / 2.0))
                .bg(col)
                .flex_none()
        };
        let dim = c(th.text_dim());
        let iw = cw - 2.0 * gx;
        let mut out: Vec<AnyElement> = Vec::new();
        match PageKind::parse(&p.kind) {
            PageKind::Grid => {
                let (cols, rows) = (self.geo.cols.max(1), self.geo.rows.max(1));
                let cell_w = iw / cols as f32;
                let cell_h = (ch - gy - dock_h - 8.0) / rows as f32;
                let sz = (cell_w.min(cell_h) * 0.72).max(6.0);
                let mut grid = div()
                    .absolute()
                    .left(px(gx))
                    .top(px(gy))
                    .w(px(cell_w * cols as f32))
                    .h(px(cell_h * rows as f32));
                for c0 in p.cells.iter().filter(|c0| c0.row < rows && c0.col < cols) {
                    grid = grid.child(
                        div()
                            .absolute()
                            .left(px(c0.col as f32 * cell_w))
                            .top(px(c0.row as f32 * cell_h))
                            .w(px(cell_w))
                            .h(px(cell_h))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.mini_item(&c0.item, sz, shape, th)),
                    );
                }
                out.push(grid.into_any_element());
                out.push(
                    div()
                        .absolute()
                        .left(px(gx))
                        .right(px(gx))
                        .bottom(px(8.0))
                        .h(px(dock_h))
                        .flex()
                        .items_center()
                        .justify_around()
                        .children(
                            w.dock
                                .items()
                                .take(cols as usize)
                                .map(|it| self.mini_item(it, sz, shape, th)),
                        )
                        .into_any_element(),
                );
            }
            PageKind::Feed => {
                // Feed pages sit on a solid background: stories with a picture and two lines.
                out.push(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(16.0))
                        .bg(c(th.bg()))
                        .into_any_element(),
                );
                let story = |big: bool| {
                    div()
                        .w(px(iw))
                        .flex_none()
                        .rounded(px(8.0))
                        .bg(c(th.surface()))
                        .p(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .w_full()
                                .h(px(if big { 46.0 } else { 26.0 }))
                                .rounded(px(5.0))
                                .bg(c(th.accent()))
                                .opacity(0.55),
                        )
                        .child(line(iw - 14.0, 4.0, c(th.text())))
                        .child(line(iw * 0.5, 3.0, dim))
                };
                out.push(
                    div()
                        .absolute()
                        .left(px(gx))
                        .top(px(gy))
                        .bottom(px(6.0))
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .overflow_hidden()
                        .child(story(true))
                        .child(story(false))
                        .child(story(false))
                        .into_any_element(),
                );
            }
            PageKind::Recordings => {
                out.push(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(16.0))
                        .bg(c(th.bg()))
                        .into_any_element(),
                );
                let row = |k: usize| {
                    div()
                        .w(px(iw))
                        .flex_none()
                        .h(px(24.0))
                        .rounded(px(8.0))
                        .bg(c(th.surface()))
                        .px(px(4.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .size(px(16.0))
                                .flex_none()
                                .rounded(px(8.0))
                                .bg(c(th.accent()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(tang_ui::glyph::glyph_at(
                                    tang_ui::glyph::Glyph::Mic,
                                    c(th.bg()),
                                    10.0,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(line(iw - 34.0 - (k % 3) as f32 * 8.0, 4.0, c(th.text())))
                                .child(line(24.0, 3.0, dim)),
                        )
                };
                out.push(
                    div()
                        .absolute()
                        .left(px(gx))
                        .top(px(gy))
                        .bottom(px(6.0))
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .overflow_hidden()
                        .children((0..6).map(row))
                        .into_any_element(),
                );
            }
            PageKind::Models => {
                // A title line, then meters: a label line over a well with a level.
                out.push(div().absolute().inset_0().rounded(px(16.0)).bg(c(th.bg())).into_any_element());
                let meter = |k: usize| {
                    div().w(px(iw)).flex_none().flex().flex_col().gap(px(3.0))
                        .child(line(iw * 0.5, 3.0, dim))
                        .child(div().w(px(iw)).h(px(5.0)).rounded(px(3.0)).bg(c(th.surface()))
                            .child(div().h_full().w(px(iw * [0.62, 0.3, 0.45][k % 3])).rounded(px(3.0)).bg(c(th.accent()))))
                };
                out.push(div().absolute().left(px(gx)).top(px(gy)).bottom(px(6.0)).flex().flex_col().gap(px(8.0)).overflow_hidden()
                    .child(line(iw * 0.6, 6.0, c(th.text())))
                    .children((0..4).map(meter)).into_any_element());
            }
            PageKind::Radar => {
                // A map with rain on it, you-are-here, and the scrub bar at the foot.
                // Streets: faint lines on the page colour, so the chip still reads.
                let mut map = div()
                    .absolute()
                    .inset_0()
                    .rounded(px(16.0))
                    .overflow_hidden()
                    .bg(c(th.bg()));
                for k in 1..6 {
                    map = map.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(ch * k as f32 / 6.0))
                            .h(px(1.0))
                            .bg(dim)
                            .opacity(0.35),
                    );
                }
                for k in 1..4 {
                    map = map.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(cw * k as f32 / 4.0))
                            .w(px(1.0))
                            .bg(dim)
                            .opacity(0.35),
                    );
                }
                out.push(map.into_any_element());
                let blob = |x: f32, y: f32, s: f32, col: u32, a: f32| {
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .size(px(s))
                        .rounded(px(s / 2.0))
                        .bg(gpui::rgb(col))
                        .opacity(a)
                };
                out.push(
                    div()
                        .absolute()
                        .inset_0()
                        .overflow_hidden()
                        .rounded(px(16.0))
                        .child(blob(cw * 0.05, ch * 0.30, cw * 0.70, 0x3fae5a, 0.55))
                        .child(blob(cw * 0.25, ch * 0.38, cw * 0.42, 0xe6c03a, 0.65))
                        .child(blob(cw * 0.36, ch * 0.44, cw * 0.18, 0xd8453b, 0.75))
                        .child(blob(cw * 0.55, ch * 0.62, cw * 0.38, 0x3fae5a, 0.45))
                        .child(
                            div()
                                .absolute()
                                .left(px(cw * 0.5 - 4.0))
                                .top(px(ch * 0.52 - 4.0))
                                .size(px(8.0))
                                .rounded(px(4.0))
                                .bg(c(th.accent()))
                                .border_1()
                                .border_color(c(th.bg())),
                        )
                        .into_any_element(),
                );
                out.push(
                    div()
                        .absolute()
                        .left(px(gx))
                        .right(px(gx))
                        .bottom(px(8.0))
                        .h(px(18.0))
                        .rounded(px(9.0))
                        .bg(c(th.bg()))
                        .px(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(tang_ui::rec_glyph(
                            tang_ui::RecGlyph::Play,
                            c(th.text()),
                            10.0,
                        ))
                        .child(
                            div().flex_1().h(px(3.0)).rounded(px(2.0)).bg(dim).child(
                                div()
                                    .w(px(24.0))
                                    .h_full()
                                    .rounded(px(2.0))
                                    .bg(c(th.accent())),
                            ),
                        )
                        .into_any_element(),
                );
            }
            PageKind::Unknown(_) => {
                out.push(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(16.0))
                        .bg(c(th.bg()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .px_2()
                        .text_center()
                        .ty(Type::Label)
                        .text_color(dim)
                        .child("Update Tang to see this page")
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// Full-screen edit surfaces (over home), in paint order.
    pub(super) fn edit_view(
        &self,
        vw: f32,
        vh: f32,
        top: f32,
        bottom: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = vec![];
        self.edit.cards.borrow_mut().clear();
        // Rename lives in a sheet that clears the keyboard itself: no body scroll.
        let _ = vh;
        // A6: the edit screen rises as a full-height sheet (§5.5) and is
        // drawn from its presence's snapshot through the exit.
        if let Some(screen) = self.fx.edit.drawn() {
            let t = self.themes.active().clone();
            let body = match screen {
                Edit::Workspaces => self.workspaces_editor(vw, vh, cx),
                Edit::Pages => self.pages_editor(vw, vh, cx),
            };
            let title = match screen {
                Edit::Workspaces => tang_core::a11y::HM_WORKSPACES,
                Edit::Pages => tang_core::a11y::HM_PAGES,
            };
            out.push(
                div()
                    .id("edit-screen")
                    .absolute()
                    .inset_0()
                    .pt(px(top + 8.0))
                    .pb(px(bottom + 8.0))
                    .map(|d| if tang_ui::skin::on() { d.child(self.own_sheet()) } else { d.bg(ca(t.bg(), 0xf0)) })
                    .occlude()
                    .children(self.a11y.mark("cover/edit", ax::Role::Pane, title, 0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .px_4()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            // The title wraps (never clips) and Done keeps its
                            // whole 48 dp target on screen at any font scale.
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .ty(Type::H2)
                                    .text_color(c(t.text()))
                                    .child(title),
                            )
                            .child(
                                self.icon_btn(
                                    "edit-done",
                                    "",
                                    tang_core::a11y::EDIT_DONE,
                                    tang_ui::glyph::Glyph::Check,
                                    t.accent(),
                                    48.0,
                                )
                                .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(24.0, tang_ui::skin::Kind::Raised)) } else { d.mr(px(-12.0)) })
                                .on_click(cx.listener(
                                    |v, _, _w, cx| {
                                        v.workspace_rename_submit();
                                        v.edit.screen = None;
                                        v.layout_dirty = true;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    // Edit pages edits the workspace on screen: no workspace bar here.
                    .child({
                        // A7: Workspaces <-> Pages body swap, lateral ±32 by tab order (P1).
                        let lv = self
                            .tog(55, 0, matches!(screen, Edit::Pages))
                            .clamp(0.0, 1.0);
                        let (dx, a) = if matches!(screen, Edit::Pages) {
                            (32.0 * (1.0 - lv), lv)
                        } else {
                            (-32.0 * lv, 1.0 - lv)
                        };
                        let el = div()
                            .id("edit-body")
                            .flex_1()
                            .min_h_0()
                            .when(self.edit.drag.is_none(), |d| d.overflow_y_scroll())
                            .track_scroll(&self.edit.scroll)
                            .px_3()
                            .relative()
                            .left(px(dx))
                            .opacity(a)
                            .child(body);
                        if tang_ui::skin::on() { super::feed_view::list_edges(el.into_any_element(), 0.0) } else { el.into_any_element() }
                    })
                    .child(card_tracker(cx.entity().downgrade()).absolute().inset_0())
                    .children({
                        // FAB (design: FAB · Standard, as on Feed): New workspace,
                        // bottom-right; it fades with the Workspaces body.
                        let lv = 1.0
                            - self
                                .tog(55, 0, matches!(screen, Edit::Pages))
                                .clamp(0.0, 1.0);
                        // An overlay's glass is drawn under the + glyph: the key leaves while one is open.
                        let over = tang_ui::skin::on()
                            && (self.edit.renaming.is_some() || self.edit.ws_menu.is_some() || self.edit.confirm.is_some() || self.edit.picker.is_some() || self.edit.add_page);
                        let lv = lv * (1.0 - self.tog(705, 0, over).clamp(0.0, 1.0));
                        (lv > 0.0).then(|| {
                            div()
                                .absolute()
                                .right(px(16.0))
                                .bottom(px(bottom + 80.0))
                                .opacity(lv)
                                .occlude()
                                .children(tang_ui::skin::on().then(|| div().absolute().inset_0().child(tang_ui::skin::level(lv)).child(tang_ui::skin::float(24.0)).child(tang_ui::skin::level(1.0))))
                                .child(
                                    self.fab(
                                        "ws-new",
                                        ax::NEW_WORKSPACE,
                                        tang_ui::glyph::Glyph::Plus,
                                        t.accent(),
                                        if tang_ui::skin::on() { t.accent() } else { t.bg() },
                                    )
                                    .on_click(cx.listener(
                                        |v, _, _w, cx| {
                                            let n = v.layout.workspaces.len() + 1;
                                            // A new workspace starts with the shown one's look:
                                            // theme, colours, icons and wallpaper (each editable after).
                                            let look = v.current_look();
                                            if let Ok(id) =
                                                v.layout.add_workspace(&format!("Gang {n}"))
                                            {
                                                v.state
                                                    .looks
                                                    .insert(tang_core::look::ws_key(&id), look);
                                                v.state_dirty = true;
                                                v.start_workspace_rename(id);
                                            }
                                            v.layout_dirty = true;
                                            cx.notify();
                                        },
                                    )),
                                )
                        })
                    })
                    .into_any_element(),
            );
            out = self
                .fx
                .layer(&self.fx.edit, out, super::fx_view::Layers::Push);
        }
        // A8 / A9 / A10: sheets over edit enter and exit through their
        // presences (the snapshot is drawn while one exits).
        if self.fx.edit_add.mounted() {
            out.extend(
                self.fx
                    .layer_one(&self.fx.edit_add, Some(self.add_page_sheet(cx))),
            );
        }
        if let Some(target) = self.fx.edit_picker.drawn() {
            out.extend(self.fx.layer_one(
                &self.fx.edit_picker,
                Some(self.theme_picker(target.clone(), cx)),
            ));
        }
        if self.fx.edit_rename.mounted() {
            out.extend(
                self.fx
                    .layer_one(&self.fx.edit_rename, Some(self.rename_sheet(bottom, cx))),
            );
        }
        if let Some(cf) = self.fx.edit_confirm.drawn() {
            out.extend(self.fx.layer_one(
                &self.fx.edit_confirm,
                Some(self.confirm_sheet(cf.clone(), cx)),
            ));
        }
        out
    }

    fn workspaces_editor(&self, vw: f32, vh: f32, cx: &mut Context<Self>) -> AnyElement {
        // Each card is that workspace's home screen in miniature: the phone's
        // own aspect, its wallpaper and its colours.
        let cw = 132.0_f32;
        let chh = (cw * (vh.max(vw) / vw.min(vh).max(1.0))).round();
        let t = self.themes.active().clone();
        let order = self.layout.workspace_order();
        let n_ws = order.len();
        let def = self.layout.default_workspace();
        let wkeys: Vec<u64> = order
            .iter()
            .map(|&i| edit_key(&self.layout.workspaces[i].id))
            .collect();
        let (wfx, wleaving) = self.edit_flip(&self.edit.ws_flip, &wkeys);
        let cards = order.into_iter().enumerate().map(|(pos, i)| {
            let w = &self.layout.workspaces[i];
            let id = w.id.clone();
            // A11 (P8 / P10): tags, move buttons and the rename ring come and go in place.
            let tk = super::tkey(&id);
            let menu_open = self.edit.ws_menu.as_deref() == Some(id.as_str());
            let (lv_ren, lv_def, lv_menu) = (
                self.tog(40, tk, renaming_of(self, &id)),
                self.tog(41, tk, i == def),
                self.tog(42, tk, menu_open),
            );
            let renaming = self.edit.renaming.as_deref() == Some(id.as_str());
            let menu_el: Option<AnyElement> = (lv_menu > 0.0).then(|| {
                let lv = lv_menu.clamp(0.0, 1.0);
                let (_, hit) = tang_ui::menu::row_heights(tang_ui::font_scale(), false);
                // Design (039): always five rows; ones that do not apply
                // sit at 38 % and do nothing (a11y DISABLED).
                let rows_def: [(&str, &str, tang_ui::glyph::Glyph, bool, bool); 5] = [
                    ("rename", "Rename", tang_ui::glyph::Glyph::Edit, true, false),
                    (
                        "default",
                        "Set as default",
                        tang_ui::glyph::Glyph::Check,
                        i != def,
                        false,
                    ),
                    (
                        "up",
                        "Move left",
                        tang_ui::glyph::Glyph::SkipPrev,
                        pos > 0,
                        false,
                    ),
                    (
                        "down",
                        "Move right",
                        tang_ui::glyph::Glyph::SkipNext,
                        pos + 1 < n_ws,
                        false,
                    ),
                    (
                        "delete",
                        "Delete…",
                        tang_ui::glyph::Glyph::Uninstall,
                        i != def,
                        true,
                    ),
                ];
                let _ = hit;
                // Context menu card under ⋮ (not an accordion): rises 4 dp and
                // fades with the toggle level; a tap outside closes it.
                let mut m = popup::card(&t)
                    .id(("ws-menu", i))
                    .occlude()
                    .w(px(256.0))
                    .flex()
                    .flex_col()
                    .py_1()
                    .opacity(lv)
                    .top(px(4.0 * (1.0 - lv)))
                    .relative()
                    .on_mouse_down_out(cx.listener(|v, _, _w, cx| {
                        if v.edit.ws_menu.take().is_some() {
                            v.edit.ws_menu_closed = Some(std::time::Instant::now());
                            cx.notify();
                        }
                    }));
                for (k, label, g, on, danger) in rows_def {
                    let mut r = tang_ui::menu::Row::new(g, label);
                    if danger {
                        r = r.danger();
                    }
                    let ax_id = format!("ws-m-{k}/{i}");
                    let flags = if on {
                        ax::flag::CLICKABLE
                    } else {
                        ax::flag::DISABLED
                    };
                    let el = tang_ui::menu::row(
                        &t,
                        gpui::ElementId::Name(format!("ws-m-{k}-{i}").into()),
                        r,
                    )
                    .children(self.a11y.mark(
                        ax_id,
                        ax::Role::Button,
                        format!("{label} {}", w.name),
                        flags,
                    ));
                    if !on {
                        m = m.child(el.opacity(0.38));
                        continue;
                    }
                    let wid = id.clone();
                    m = m.child(el.on_click(cx.listener(move |v, _, _w, cx| {
                        v.edit.ws_menu = None;
                        match k {
                            "rename" => {
                                if v.edit.renaming.as_deref() != Some(wid.as_str()) {
                                    v.start_workspace_rename(wid.clone());
                                }
                            }
                            "default" => {
                                let _ = v.layout.set_default_workspace(&wid);
                                v.layout_dirty = true;
                            }
                            "up" => {
                                let _ = v.layout.move_workspace(&wid, pos - 1);
                                v.layout_dirty = true;
                            }
                            "down" => {
                                let _ = v.layout.move_workspace(&wid, pos + 1);
                                v.layout_dirty = true;
                            }
                            _ => v.edit.confirm = Some(Confirm::DeleteWorkspace(wid.clone())),
                        }
                        cx.notify();
                    })));
                }
                // Under ⋮, kept on screen (a card near the left edge flips it inward).
                gpui::deferred(
                    gpui::anchored()
                        .anchor(gpui::Anchor::TopRight)
                        .snap_to_window_with_margin(px(8.0))
                        .child(div().mt(px(popup::ROW_HIT)).child(tang_ui::skin::level(lv)).child(m).child(tang_ui::skin::level(1.0))),
                )
                .with_priority(1)
                .into_any_element()
            });
            let id_r = id.clone();
            let id_m = id.clone();
            let is_def = i == def;
            let look = self.look_at(&tang_core::look::ws_key(&w.id));
            // The workspace's own theme, exactly as its home applies it.
            let th = match ((), look.fixed_palette()) {
                (_, Some(palette)) => tang_theme::Theme {
                    name: "look".into(),
                    palette: palette.clone(),
                },
                (_, None) => self
                    .bundles
                    .wallpaper_theme
                    .clone()
                    .unwrap_or_else(|| t.clone()),
            };
            let wall = self.look_thumb(&look, cx);
            // Labels sit on theme surface chips (as home's tiles do), so they
            // read on any wallpaper in the workspace's own colours.
            let ink = th.text();
            let more =
                {
                    let name = format!("ws-more:{i}");
                    div()
                        .id(gpui::ElementId::Name(name.clone().into()))
                        .absolute()
                        .top(px(0.0))
                        .right(px(0.0))
                        .size(px(popup::ROW_HIT))
                        .rounded(px(popup::ROW_HIT / 2.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(self.a11y.mark(
                            name,
                            ax::Role::Button,
                            format!("More options for {}", w.name),
                            ax::flag::CLICKABLE,
                        ))
                        .active(|d| d.bg(c(popup::muted(&th))))
                        .child(
                            div()
                                .size(px(24.0))
                                .rounded(px(12.0))
                                .bg(c(th.surface()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(tang_ui::rec_glyph(tang_ui::RecGlyph::More, c(ink), 18.0)),
                        )
                        .children(menu_el)
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            // The tap that closed the menu (outside press) doesn't reopen it.
                            if v.edit.ws_menu_closed.take().is_some_and(|at| {
                                at.elapsed() < std::time::Duration::from_millis(400)
                            }) {
                                return;
                            }
                            v.edit.ws_menu = if v.edit.ws_menu.as_deref() == Some(id_m.as_str()) {
                                None
                            } else {
                                Some(id_m.clone())
                            };
                            cx.notify();
                        }))
                };
            // Rename uses the standard text field above the cards; the card
            // keeps showing its name chip (accent ring while renaming).
            let title = div()
                .id(("ws-name", i))
                .absolute()
                .left(px(8.0))
                .top(px(8.0))
                .max_w(px(cw - 8.0 - popup::ROW_HIT))
                .bg(c(th.surface()))
                .px_2()
                .min_h(px(24.0))
                .flex()
                .items_center()
                .rounded(px(8.0))
                .ty(Type::Label)
                .text_color(c(ink))
                .when(lv_ren > 0.0, |d| {
                    d.border_2()
                        .border_color(tang_ui::enter::fade(c(th.accent()), lv_ren))
                })
                .on_click(cx.listener(move |v, _, _w, cx| {
                    if v.edit.renaming.as_deref() != Some(id_r.as_str()) {
                        v.start_workspace_rename(id_r.clone());
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(SharedString::from(if renaming {
                            self.edit.rename_text.text().to_string()
                        } else {
                            w.name.clone()
                        })),
                );
            // The home grid at its real cells, scaled into the card.
            let (cols, rows) = (self.geo.cols.max(1), self.geo.rows.max(1));
            let (gx, gy, dock_h) = (6.0, 64.0, 34.0);
            let cell_w = (cw - 2.0 * gx) / cols as f32;
            let cell_h = (chh - gy - dock_h - 8.0) / rows as f32;
            let sz = (cell_w.min(cell_h) * 0.72).max(6.0);
            // Each card draws its icons in its own workspace's shape.
            let shape = look.shape.unwrap_or(self.layout.home.icon_shape);
            let icon = |item: &tang_core::layout::Item| self.mini_item(item, sz, shape, &th);
            let mut grid = div()
                .absolute()
                .left(px(gx))
                .top(px(gy))
                .w(px(cell_w * cols as f32))
                .h(px(cell_h * rows as f32));
            if let Some(g) = w.home_grid() {
                for c0 in w.pages[g]
                    .cells
                    .iter()
                    .filter(|c0| c0.row < rows && c0.col < cols)
                {
                    grid = grid.child(
                        div()
                            .absolute()
                            .left(px(c0.col as f32 * cell_w))
                            .top(px(c0.row as f32 * cell_h))
                            .w(px(cell_w))
                            .h(px(cell_h))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(&c0.item)),
                    );
                }
            }
            let dock = div()
                .absolute()
                .left(px(gx))
                .right(px(gx))
                .bottom(px(8.0))
                .h(px(dock_h))
                .flex()
                .items_center()
                .justify_around()
                .children(w.dock.items().take(cols as usize).map(|it| icon(it)));
            let badge = div()
                .absolute()
                .left(px(12.0))
                .top(px(40.0))
                .h(px(20.0))
                .px_2()
                .rounded(px(10.0))
                .bg(c(th.surface()))
                .flex()
                .items_center()
                .opacity(lv_def.clamp(0.0, 1.0))
                .ty(Type::Label)
                .text_color(c(ink))
                .child("Default");
            let card = div()
                .id(("ws-card", i))
                .child(card_probe(self.edit.cards.clone(), pos))
                .relative()
                .flex_none()
                .w(px(cw))
                .h(px(chh))
                .rounded(px(16.0))
                .bg(c(th.bg()))
                .map(|d| card_frame(d, &th, is_def))
                // Clipped here, not on the card: the drop cursor sits outside it.
                // A system-wallpaper look Tang can't read (no media permission): say so.
                // motion: static (a label for a look with no readable wallpaper; it never comes and goes on its own)
                .when(
                    wall.is_none()
                        && matches!(look.wallpaper, tang_core::look::WallpaperSrc::System),
                    |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .px_2()
                                .ty(Type::Label)
                                .text_color(c(th.text_dim()))
                                .text_center()
                                .child("System wallpaper"),
                        )
                    },
                )
                .children(wall.map(|r| {
                    div().absolute().inset_0().child(
                        img(r)
                            .size_full()
                            .rounded(px(16.0))
                            .object_fit(gpui::ObjectFit::Cover),
                    )
                }))
                .child(grid)
                .child(dock)
                .child(title)
                .when(lv_def > 0.0, |d| d.child(badge))
                .child(more);
            let key = edit_key(&self.layout.workspaces[i].id);
            let el = self.edit_card_fx(
                key,
                wfx.get(&key).copied().unwrap_or(tang_ui::flip::RowFx::REST),
                self.card_drag_style(pos, card),
            );
            // The lifted card paints over its neighbours (keeps its slot in the row).
            if self.edit.drag.is_some_and(|g| g.from == pos) {
                div()
                    .relative()
                    .flex_none()
                    .w(px(cw))
                    .h(px(chh))
                    .child(
                        gpui::deferred(div().absolute().top_0().left_0().child(el))
                            .with_priority(3),
                    )
                    .into_any_element()
            } else {
                el
            }
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .px_1()
                    .ty(Type::P)
                    .text_color(c(t.text_dim()))
                    .child("Drag to shuffle · More for options"),
            )
            // Rename: the standard text field (Pill + ✓; the ✓ key submits too).
            // Room for the FAB below the last row.
            .pb(px(80.0))
            .child(
                // Wraps into a grid when the cards outgrow one row.
                div()
                    .id("ws-row")
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(12.0))
                    .pb(px(6.0))
                    .children(cards)
                    // Deleted workspaces close their slot (their data is gone).
                    .children(wleaving.iter().map(|(_, f)| {
                        div()
                            .flex_none()
                            .w(px(cw * f.grow))
                            .ml(px(-10.0 * (1.0 - f.grow)))
                    })),
            )
            .into_any_element()
    }

    fn pages_editor(&self, vw: f32, vh: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let ws = self.current_ws();
        let Some(w) = self.layout.workspaces.get(ws) else {
            return div().into_any_element();
        };
        let home = w.home_page as usize;
        let n = w.pages.len();
        let av = self.availability();
        // Cards match Edit workspaces: the phone's aspect, the workspace's
        // wallpaper and theme, a name chip, hard shadow; home wears the accent ring.
        let card_h = (CARD_W * (vh.max(vw) / vw.min(vh).max(1.0))).round();
        let look = self.look_at(&tang_core::look::ws_key(&w.id));
        let th = match look.fixed_palette() {
            Some(palette) => tang_theme::Theme {
                name: "look".into(),
                palette: palette.clone(),
            },
            None => self
                .bundles
                .wallpaper_theme
                .clone()
                .unwrap_or_else(|| t.clone()),
        };
        let shape = look.shape.unwrap_or(self.layout.home.icon_shape);
        let wall = self.look_thumb(&look, cx);
        let pkeys: Vec<u64> = w.pages.iter().map(|p| edit_key(&p.id)).collect();
        let (pfx, pleaving) = self.edit_flip(&self.edit.pg_flip, &pkeys);
        let cards = w
            .pages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let key = edit_key(&p.id);
                let (lv_dim, lv_home) = (
                    self.tog(45, key, !av.shows(&PageKind::parse(&p.kind))),
                    self.tog(49, key, i == home),
                );
                let kind = PageKind::parse(&p.kind);
                let is_home = i == home;
                let label = match kind {
                    PageKind::Grid => format!("Icon grid · {}", p.cells.len()),
                    PageKind::Feed => "Feed".to_string(),
                    PageKind::Recordings => "Recordings".to_string(),
                    PageKind::Radar => "Radar".to_string(),
                    PageKind::Models => "Models".to_string(),
                    PageKind::Unknown(ref k) => format!("{k} (newer Tang)"),
                };
                // Chip text: the type alone (the grid shows its own icons).
                let short = SharedString::from(match kind {
                    PageKind::Grid => "Icon grid".to_string(),
                    _ => label.clone(),
                });
                (
                    key,
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(
                            self.card_drag_style(
                                i,
                                div()
                                    .id(("page-card", i))
                                    .child(card_probe(self.edit.cards.clone(), i)),
                            )
                            .children(self.a11y.mark(
                                format!("page-card/{i}"),
                                ax::Role::View,
                                ax::page_card(i + 1, n, &label, is_home),
                                0,
                            ))
                            .relative()
                            .w(px(CARD_W))
                            .h(px(card_h))
                            .rounded(px(16.0))
                            .bg(c(th.bg()))
                            .map(|d| card_frame(d, &th, is_home))
                            .opacity(1.0 - 0.45 * lv_dim.clamp(0.0, 1.0))
                            // Grid pages show the workspace wallpaper behind their icons.
                            .when(matches!(kind, PageKind::Grid), |d| {
                                d.children(wall.clone().map(|r| {
                                    div().absolute().inset_0().child(
                                        img(r)
                                            .size_full()
                                            .rounded(px(16.0))
                                            .object_fit(gpui::ObjectFit::Cover),
                                    )
                                }))
                            })
                            .children(self.page_preview(ws, i, CARD_W, card_h, &th, shape))
                            // Name chip, as on workspace cards.
                            .child(
                                div()
                                    .absolute()
                                    .left(px(8.0))
                                    .top(px(8.0))
                                    .max_w(px(CARD_W - 4.0 - popup::ROW_HIT))
                                    .bg(c(th.surface()))
                                    .px_2()
                                    .min_h(px(24.0))
                                    .flex()
                                    .items_center()
                                    .rounded(px(8.0))
                                    .ty(Type::Label)
                                    .text_color(c(th.text()))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(short.clone()),
                                    ),
                            )
                            // Home wears a "Home" tag under its name (as the default workspace does).
                            .when(lv_home > 0.0, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(px(12.0))
                                        .top(px(40.0))
                                        .h(px(20.0))
                                        .px_2()
                                        .rounded(px(10.0))
                                        .bg(c(th.surface()))
                                        .flex()
                                        .items_center()
                                        .opacity(lv_home.clamp(0.0, 1.0))
                                        .ty(Type::Label)
                                        .text_color(c(th.text()))
                                        .child("Home"),
                                )
                            })
                            .child(self.page_more(i, &p.id, is_home, &th, cx)),
                        )
                        .into_any_element(),
                )
            })
            .map(|(key, el)| {
                self.edit_card_fx(
                    key,
                    pfx.get(&key).copied().unwrap_or(tang_ui::flip::RowFx::REST),
                    el,
                )
            })
            .collect::<Vec<_>>();
        let plus = div()
            .id("page-add")
            .relative()
            .children(self.a11y.mark(
                "page-add",
                ax::Role::Button,
                ax::ADD_PAGE,
                ax::flag::CLICKABLE,
            ))
            .w(px(CARD_W))
            .h(px(card_h))
            .rounded(px(16.0))
            .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(16.0, tang_ui::skin::Kind::Well)) } else { d.border_2().border_dashed().border_color(c(t.text_dim())) })
            .flex()
            .items_center()
            .justify_center()
            .ty(Type::H2)
            .child(tang_ui::glyph::glyph_at(
                tang_ui::glyph::Glyph::Plus,
                c(t.text_dim()),
                32.0,
            ))
            .on_click(cx.listener(|v, _, _w, cx| {
                v.edit.add_page = true;
                cx.notify();
            }))
            .into_any_element();
        // Removed pages close their slot (their data is gone).
        let closing = pleaving
            .iter()
            .map(|(_, f)| div().flex_none().w(px(CARD_W * f.grow)).h(px(card_h)));
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .justify_center()
            .children(cards)
            .children(closing)
            .child(plus)
            .into_any_element()
    }

    /// Page card ⋮ (top-right): Set as home page, Remove. Both sit at 38 %
    /// on the home page (it can't be removed and already is home).
    fn page_more(
        &self,
        i: usize,
        pid: &str,
        is_home: bool,
        th: &tang_theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.themes.active().clone();
        let mkey = format!("page:{pid}");
        let open = self.edit.ws_menu.as_deref() == Some(mkey.as_str());
        let lv = self.tog(47, edit_key(pid), open).clamp(0.0, 1.0);
        let menu_el: Option<AnyElement> = (lv > 0.0).then(|| {
            let mut m = popup::card(&t)
                .id(("pg-menu", i))
                .occlude()
                .w(px(256.0))
                .flex()
                .flex_col()
                .py_1()
                .opacity(lv)
                .top(px(4.0 * (1.0 - lv)))
                .relative()
                .on_mouse_down_out(cx.listener(|v, _, _w, cx| {
                    if v.edit.ws_menu.take().is_some() {
                        v.edit.ws_menu_closed = Some(std::time::Instant::now());
                        cx.notify();
                    }
                }));
            let rows: [(&str, &str, tang_ui::glyph::Glyph, bool); 2] = [
                (
                    "home",
                    "Set as home page",
                    tang_ui::glyph::Glyph::Check,
                    false,
                ),
                ("remove", "Remove", tang_ui::glyph::Glyph::Uninstall, true),
            ];
            for (k, label, g, danger) in rows {
                let mut r = tang_ui::menu::Row::new(g, label);
                if danger {
                    r = r.danger();
                }
                let on = !is_home;
                let el = tang_ui::menu::row(
                    &t,
                    gpui::ElementId::Name(format!("pg-m-{k}-{i}").into()),
                    r,
                )
                .children(self.a11y.mark(
                    format!("pg-m-{k}/{i}"),
                    ax::Role::Button,
                    format!("{label}, page {}", i + 1),
                    if on {
                        ax::flag::CLICKABLE
                    } else {
                        ax::flag::DISABLED
                    },
                ));
                if !on {
                    m = m.child(el.opacity(0.38));
                    continue;
                }
                let pid = pid.to_string();
                m = m.child(el.on_click(cx.listener(move |v, _, _w, cx| {
                    v.edit.ws_menu = None;
                    let ws = v.current_ws();
                    if k == "home" {
                        let _ = v.layout.set_home_page(ws, &pid);
                        v.layout_dirty = true;
                    } else {
                        match v.layout.remove_page_needs_confirm(ws, &pid) {
                            Some(kd) => {
                                v.edit.confirm = Some(Confirm::RemovePage(ws, pid.clone(), kd))
                            }
                            None => v.remove_page_now(ws, &pid),
                        }
                    }
                    cx.notify();
                })));
            }
            gpui::deferred(
                gpui::anchored()
                    .anchor(gpui::Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.0))
                    .child(div().mt(px(popup::ROW_HIT)).child(tang_ui::skin::level(lv)).child(m).child(tang_ui::skin::level(1.0))),
            )
            .with_priority(1)
            .into_any_element()
        });
        let name = format!("page-more/{i}");
        div()
            .id(("page-more", i))
            .absolute()
            .top(px(0.0))
            .right(px(0.0))
            .size(px(popup::ROW_HIT))
            .rounded(px(popup::ROW_HIT / 2.0))
            .flex()
            .items_center()
            .justify_center()
            .children(self.a11y.mark(
                name,
                ax::Role::Button,
                format!("More options for page {}", i + 1),
                ax::flag::CLICKABLE,
            ))
            .active(|d| d.bg(c(popup::muted(th))))
            .child(
                div()
                    .size(px(24.0))
                    .rounded(px(12.0))
                    .bg(c(th.surface()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tang_ui::rec_glyph(
                        tang_ui::RecGlyph::More,
                        c(th.text()),
                        18.0,
                    )),
            )
            .children(menu_el)
            .on_click(cx.listener(move |v, _, _w, cx| {
                if v.edit
                    .ws_menu_closed
                    .take()
                    .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(400))
                {
                    return;
                }
                v.edit.ws_menu = if v.edit.ws_menu.as_deref() == Some(mkey.as_str()) {
                    None
                } else {
                    Some(mkey.clone())
                };
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn remove_page_now(&mut self, ws: usize, page: &str) {
        match self.layout.remove_page(ws, page) {
            Ok(widgets) => {
                for id in widgets.into_iter().filter(|&id| id >= 0) {
                    tang_android_bridge::widgets::remove(id);
                }
                self.layout.current_page = None;
                self.layout_dirty = true;
            }
            Err(e) => log::warn!("remove page {page}: {e:?}"),
        }
    }

    fn sheet(
        &self,
        id: &'static str,
        title: &str,
        rows: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sheet_lift(id, title, rows, 0.0, cx)
    }

    /// [`Self::sheet`] whose surface also runs under the keyboard (`kb` dp).
    fn sheet_lift(
        &self,
        id: &'static str,
        title: &str,
        rows: Vec<AnyElement>,
        kb: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let v2 = tang_ui::skin::on();
        let t = self.themes.active().clone();
        div()
            .id(id)
            .absolute()
            .inset_0()
            .occlude()
            .bg(tang_ui::scrim(tang_theme::Rgb(0), (popup::SCRIM * 255.0) as u8))
            .children(self.a11y.mark(
                format!("cover/{id}"),
                ax::Role::Pane,
                title.to_string(),
                ax::flag::DISMISSABLE,
            ))
            .flex()
            .flex_col()
            .justify_end()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.edit.add_page = false;
                    v.edit.picker = None;
                    v.edit.confirm = None;
                    if v.edit.renaming.take().is_some() {
                        v.blur_field();
                    }
                    cx.notify();
                }),
            )
            .child(div().relative().when(v2, |d| d.child(tang_ui::skin::sheet(24.0))).child(
                div()
                    .id(SharedString::from(format!("{id}-body")))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .max_h(px(560.0 + kb))
                    .overflow_y_scroll()
                    // Design: Sheet (component) — surface, r24 top, 2 dp text
                    // edge, grabber, title, body slot, literal buttons.
                    .when(!v2, |d| d.rounded_t(px(24.0)).bg(c(t.surface())).border_2().border_b_0().border_color(c(t.text())))
                    .px_4()
                    .pt(px(8.0))
                    .pb(px(32.0 + kb))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .mx_auto()
                            .w(px(32.0))
                            .h(px(4.0))
                            .rounded(px(2.0))
                            .bg(c(t.text_dim())),
                    )
                    .child(
                        div()
                            .mt(px(16.0))
                            .ty(Type::H3)
                            .text_color(c(t.text()))
                            .child(title.to_string()),
                    )
                    .children(rows),
            ))
            .into_any_element()
    }

    /// Rename workspace: the standard sheet with the standard text field
    /// (Pill + ✓; the keyboard ✓ submits too). Scrim / back cancels.
    fn rename_sheet(&self, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let field = self.text_field_el(
            SharedString::from("ws-name-field"),
            FocusedField::WorkspaceRename,
            &tang_ui::text_field::TextFieldStyle::from_theme(&t),
            "Workspace name",
            cx,
        );
        let probe = self.edit.rename_probe.clone();
        let el = div()
            .relative()
            // motion: static invisible bounds probe (the field's last paint)
            .child(
                canvas(move |b, _, _| probe.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            // motion: static (an a11y node, nothing drawn)
            .children(self.a11y.mark(
                "ws-name".to_string(),
                ax::Role::EditText,
                self.edit.rename_text.text().to_string(),
                ax::flag::EDITABLE | ax::flag::FOCUSED,
            ))
            .child(
                self.boxed_field(
                    &t,
                    0x5E7_0001,
                    true,
                    false,
                    self.key_wave(FocusedField::WorkspaceRename),
                )
                .ty(Type::P)
                .text_color(c(t.text()))
                .child(field),
            )
            .into_any_element();
        let mark = |id: &str, label: &str| {
            self.a11y.mark(
                id.to_string(),
                ax::Role::Button,
                label.to_string(),
                ax::flag::CLICKABLE,
            )
        };
        let buttons = tang_ui::button_pair()
            .child(
                tang_ui::button("rn-cancel", "Cancel")
                    .outlined()
                    .split()
                    .render(&t)
                    .children(mark("rn-cancel", "Cancel"))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        if v.edit.renaming.take().is_some() {
                            v.blur_field();
                        }
                        cx.notify();
                    })),
            )
            .child(
                tang_ui::button("rn-ok", "Rename")
                    .split()
                    .render(&t)
                    .children(mark("rn-ok", "Rename"))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.workspace_rename_submit();
                        cx.notify();
                    })),
            )
            .into_any_element();
        // The surface runs under the keyboard (bottom includes the IME).
        self.sheet_lift(
            "ws-rename-sheet",
            "Rename workspace",
            vec![el, buttons],
            bottom,
            cx,
        )
    }

    fn add_page_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let av = self.availability();
        let row =
            |k: PageKind, label: &'static str, desc: &'static str, why: Option<&'static str>| {
                // Feed can be placed before Phase 7 (its slot is skipped until then);
                // Recordings needs a source first.
                let enabled = why.is_none() || av.shows(&k);
                div()
                    .id(SharedString::from(format!("add-{}", k.as_str())))
                    .relative()
                    .children(self.a11y.mark(
                        format!("add-{}", k.as_str()),
                        ax::Role::Button,
                        format!(
                            "{label}, {}",
                            if enabled { desc } else { why.unwrap_or(desc) }
                        ),
                        ax::flag::CLICKABLE | if enabled { 0 } else { ax::flag::DISABLED },
                    ))
                    .p_3()
                    .rounded(px(if tang_ui::skin::on() { 16.0 } else { 12.0 }))
                    .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(16.0, tang_ui::skin::Kind::Raised)) } else { d.bg(c(popup::muted(&t))) })
                    .opacity(
                        1.0 - 0.45
                            * self
                                .tog(50, super::tkey(k.as_str()), !enabled)
                                .clamp(0.0, 1.0),
                    )
                    .flex()
                    .flex_col()
                    .child(div().text_color(c(t.text())).child(label))
                    .child(
                        div()
                            .ty(Type::P)
                            .text_color(c(t.text_dim()))
                            .child(if enabled { desc } else { why.unwrap_or(desc) }),
                    )
                    .when(enabled, |d| {
                        d.on_click(cx.listener(move |v, _, _w, cx| {
                            let ws = v.current_ws();
                            if let Ok(id) = v.layout.add_page(ws, &k) {
                                log::info!("page added: {id}");
                            }
                            v.edit.add_page = false;
                            v.layout_dirty = true;
                            cx.notify();
                        }))
                    })
                    .into_any_element()
            };
        let rows = vec![
            row(
                PageKind::Grid,
                "Icon grid",
                "A blank grid. Drop apps, folders and widgets on that thang.",
                None,
            ),
            row(
                PageKind::Feed,
                "Feed",
                "Your RSS and Atom feeds, Discover-style, minus the creep.",
                None,
            ),
            row(
                PageKind::Recordings,
                "Recordings",
                "Your calls on tape, played right there, bang",
                Some("Can't yet: no calls on tape. Turn on call recording in Phone → Settings."),
            ),
            row(
                PageKind::Radar,
                "Radar",
                "Live rain and snow radar, an hour back and six ahead. Watch it hang.",
                None,
            ),
            row(
                PageKind::Models,
                "Models",
                "The AI runnin\u{2019} on this phone: what it\u{2019}s doin\u{2019} and what it costs. No cloud gang.",
                None,
            ),
        ];
        self.sheet("add-page", "Brang in a page", rows, cx)
    }

    fn theme_picker(&self, target: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let key = self.look_key_for(target.as_deref());
        let look = self.look_at(&key);
        let inherits = target.as_deref().is_some_and(|ws| self.look_inherits(ws));
        let modified = look.is_modified(&self.bundles.list);
        let preset_name = look.preset.as_ref().map(|p| {
            self.bundles
                .list
                .iter()
                .find(|b| b.id == p.id)
                .map_or_else(|| format!("{} (gone)", p.id), |b| b.name.clone())
        });
        // Header: Applied · remixed · your own · riding the default (A: cross-fade + 4 dp slide).
        let state = match (&preset_name, modified, inherits) {
            (_, _, true) => 3u64,
            (None, _, _) => 2,
            (Some(_), true, _) => 1,
            (Some(_), false, _) => 0,
        };
        let head = |s: u64, text: String, sub: Option<&str>| -> Option<AnyElement> {
            let lv = self.tog(240, s, state == s).clamp(0.0, 1.0);
            (lv > 0.0).then(|| {
                // The applied-preset header is spoken like a heading, so the
                // retired-id "(gone)" suffix reaches TalkBack too.
                let spoken = match sub {
                    Some(sub) => format!("{text}, {sub}"),
                    None => text.clone(),
                };
                div()
                    .relative()
                    .top(px(4.0 * (1.0 - lv)))
                    .opacity(lv)
                    .flex()
                    .flex_col()
                    .children(self.a11y.mark(
                        format!("theme-head/{s}"),
                        ax::Role::View,
                        spoken,
                        ax::flag::HEADING,
                    ))
                    .child(div().text_color(c(t.text())).child(text))
                    // motion: static (subtitle inside the faded header)
                    .when_some(sub.map(str::to_string), |d, sub| {
                        d.child(div().ty(Type::P).text_color(c(t.text_dim())).child(sub))
                    })
                    .into_any_element()
            })
        };
        let pn = preset_name.clone().unwrap_or_default();
        let mut rows: Vec<AnyElement> = vec![div()
            .ty(Type::P)
            .text_color(c(t.text_dim()))
            .child("Themes are presets: slap one on, then remix the thang")
            .into_any_element()];
        rows.extend(head(0, pn.clone(), None));
        rows.extend(head(
            1,
            format!("{pn}, remixed"),
            Some("You changed the thang, it's your own gang"),
        ));
        rows.extend(head(2, "Your own thang".into(), None));
        rows.extend(head(
            3,
            "Riding the default gang".into(),
            Some("Touch anything below and this workspace forks its own thang"),
        ));
        // Re-apply / Forget preset come and go with Modified (fade + height).
        let lv_mod = self
            .tog(241, super::tkey(&key), modified && !inherits)
            .clamp(0.0, 1.0);
        if lv_mod > 0.0 {
            let (tg1, tg2) = (target.clone(), target.clone());
            let id = look
                .preset
                .as_ref()
                .map(|p| p.id.clone())
                .unwrap_or_default();
            let gone = look.preset_bundle(&self.bundles.list).is_none();
            rows.push(
                div()
                    .flex()
                    .gap_2()
                    .h(px(32.0 * lv_mod))
                    .opacity(lv_mod)
                    .when(!gone, |d| {
                        d.child(self.edit_item("pick-reapply", "Restore preset").on_click(
                            cx.listener(move |v, _, _w, cx| {
                                v.apply_preset(tg1.as_deref(), &id);
                                v.save_if_dirty(cx);
                                cx.notify();
                            }),
                        ))
                    })
                    .child(
                        self.edit_item("pick-forget", "Forget preset")
                            .on_click(cx.listener(move |v, _, _w, cx| {
                                v.forget_preset(tg2.as_deref());
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        let undo_at = self
            .look_undo
            .as_ref()
            .filter(|(k, ..)| *k == key)
            .map(|(_, _, at, _)| *at);
        let undo_on = undo_at.is_some_and(|at| at.elapsed().as_secs() < 6);
        // One timer per undo: redraw at the 6 s mark so the row fades out on time.
        if let Some(at) = undo_at.filter(|at| undo_on && self.look_undo_armed.get() != Some(*at)) {
            self.look_undo_armed.set(Some(at));
            let left = std::time::Duration::from_secs(6).saturating_sub(at.elapsed())
                + std::time::Duration::from_millis(20);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let lv_undo = self.tog(242, super::tkey(&key), undo_on).clamp(0.0, 1.0);
        if lv_undo > 0.0 {
            rows.push(
                div()
                    .h(px(32.0 * lv_undo))
                    .overflow_hidden()
                    .opacity(lv_undo)
                    .child(
                        self.edit_item("pick-undo", "Undo: restore previous look")
                            .on_click(cx.listener(|v, _, _w, cx| {
                                v.undo_adopt_colours(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }

        // The Look: wallpaper, colours and icons, each on its own.
        rows.push(
            div()
                .pt_2()
                .text_size(tang_ui::rem(12.0))
                .text_color(c(t.text_dim()))
                .child("Look · each bit on its own, no gang-up")
                .into_any_element(),
        );
        let ring = |site: u16, k: &str, on: bool| {
            tang_ui::enter::fade(
                c(t.accent()),
                self.tog(site, super::tkey(k), on).clamp(0.0, 1.0),
            )
        };
        let wp = look.wallpaper.clone();
        let (tg_a, tg_b, tg_c) = (target.clone(), target.clone(), target.clone());
        let preset_wall = look.preset.as_ref().and_then(|p| {
            let b = self.bundles.list.iter().find(|b| b.id == p.id)?;
            // motion: static (a value, not a mount)
            (!bundle_uses_system(b)).then(|| tang_core::look::WallpaperSrc::Bundle {
                id: b.id.clone(),
                bg: tang_core::look::clamp_bg(b, p.bg),
            })
        });
        let wall_label = match &wp {
            tang_core::look::WallpaperSrc::System => "the system's".to_string(),
            tang_core::look::WallpaperSrc::Bundle { id, bg } => format!("{id} #{}", bg + 1),
            tang_core::look::WallpaperSrc::File { .. } => "your own pic".to_string(),
        };
        rows.push(
            div()
                .text_color(c(t.text()))
                .child(format!("Wallpaper ›  {wall_label}"))
                .into_any_element(),
        );
        let mut wall_row = div().flex().flex_wrap().gap_2();
        let pick_key = key.clone();
        wall_row = wall_row.child(
            self.edit_item("look-wall-pick", "Pick from the system")
                .on_click(cx.listener(move |v, _, _w, cx| {
                    // The pick comes back through the external-change path, adopted
                    // into the look being edited (not whatever is on screen).
                    v.look_pick = Some((pick_key.clone(), std::time::Instant::now()));
                    tang_android_bridge::actions::open_wallpaper();
                    cx.notify();
                })),
        );
        if let Some(pw) = preset_wall {
            let on = wp == pw;
            wall_row = wall_row.child(
                self.edit_item("look-wall-preset", "The preset's own")
                    .border_2()
                    .border_color(ring(243, &format!("{key}/preset"), on))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.set_look_wallpaper(tg_a.as_deref(), pw.clone());
                        cx.notify();
                    })),
            );
        }
        wall_row = wall_row.child(
            self.edit_item("look-wall-system", "Leave it to the system")
                .border_2()
                .border_color(ring(
                    243,
                    &format!("{key}/system"),
                    wp == tang_core::look::WallpaperSrc::System,
                ))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.set_look_wallpaper(tg_b.as_deref(), tang_core::look::WallpaperSrc::System);
                    cx.notify();
                })),
        );
        rows.push(wall_row.into_any_element());
        let from_wall = look.colors.is_wallpaper();
        let tg_d = target.clone();
        rows.push(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(div().text_color(c(t.text())).child("Colours ›"))
                .child(
                    self.edit_item("look-col-wall", "From the wallpaper")
                        .border_2()
                        .border_color(ring(244, &format!("{key}/w"), from_wall))
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            v.set_look_colours(tg_c.as_deref(), true);
                            cx.notify();
                        })),
                )
                .child(
                    self.edit_item("look-col-fixed", "Fixed (from the preset)")
                        .border_2()
                        .border_color(ring(244, &format!("{key}/f"), !from_wall))
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            v.set_look_colours(tg_d.as_deref(), false);
                            cx.notify();
                        })),
                )
                .into_any_element(),
        );
        rows.push(
            div()
                .text_size(tang_ui::rem(12.0))
                .text_color(c(t.text_dim()))
                .child(format!(
                    "Icons ›  {} · swap 'em from Home › Icons, no harangue",
                    look.icon_style().label()
                ))
                .into_any_element(),
        );

        if target.is_none() {
            // Home always follows the look (sync_system_wallpaper); the lock
            // screen is opt-in (WallpaperManager FLAG_LOCK = 2).
            rows.push(
                // flex_none + self_start: a bare child of the scrolling column
                // otherwise shrinks below 32 and stretches full width.
                self.edit_item_ax(
                    "pick-syswall-lock",
                    "Set as lock screen wallpaper",
                    ax::set_wallpaper(2),
                )
                .flex_none()
                .self_start()
                .on_click(cx.listener(move |v, _, w, cx| {
                    let (vw, vh): (f32, f32) = (
                        w.viewport_size().width.into(),
                        w.viewport_size().height.into(),
                    );
                    let k = w.scale_factor();
                    v.set_lock_wallpaper((vw * k).round() as u32, (vh * k).round() as u32, cx);
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        rows.push(
            div()
                .pt_2()
                .text_size(tang_ui::rem(12.0))
                .text_color(c(t.text_dim()))
                .child("Presets")
                .into_any_element(),
        );
        if let Some(ws) = target.clone() {
            rows.push(
                self.edit_item("pick-same", "Default")
                    .border_2()
                    .border_color(tang_ui::enter::fade(
                        c(t.accent()),
                        self.tog(51, 0, inherits).clamp(0.0, 1.0),
                    ))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.inherit_default_look(&ws);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let current = if inherits {
            String::new()
        } else {
            look.preset
                .as_ref()
                .map(|p| p.id.clone())
                .unwrap_or_default()
        };
        for (k, b) in self.bundles.list.iter().enumerate() {
            let on = b.id == current;
            let (tg, id) = (target.clone(), b.id.clone());
            let bg = if on {
                look.preset.as_ref().map_or(0, |p| p.bg as usize)
            } else {
                0
            };
            let thumb_th = b.theme_at(bg).cloned().unwrap_or_else(|| t.clone());
            let lv_remix = self.tog(245, super::tkey(&b.id), on && modified);
            let lv_upd = self.tog(
                246,
                super::tkey(&b.id),
                on && look.preset_updated(&self.bundles.list),
            );
            rows.push(
                div()
                    .id(("pick", k))
                    .relative()
                    .children(self.a11y.mark(
                        format!("pick/{k}"),
                        ax::Role::Button,
                        format!("{} theme", b.name),
                        ax::flag::CLICKABLE | if on { ax::flag::SELECTED } else { 0 },
                    ))
                    .p_2()
                    .rounded(px(if tang_ui::skin::on() { 16.0 } else { 12.0 }))
                    .map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(16.0, tang_ui::skin::Kind::Raised)) } else { d.bg(c(popup::muted(&t))) })
                    .border_2()
                    .border_color(tang_ui::enter::fade(
                        c(t.accent()),
                        (self.tog(52, super::tkey(&b.id), on) * (1.0 - 0.6 * lv_remix))
                            .clamp(0.0, 1.0),
                    ))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child({
                        // The theme's own wallpaper (current background, else #1);
                        // its colours stand in while it decodes.
                        let pic = self.pick_thumb(b, bg, cx);
                        div()
                            .w(px(40.0))
                            .h(px(72.0))
                            .rounded(px(8.0))
                            .overflow_hidden()
                            .bg(c(thumb_th.bg()))
                            .border_1()
                            .border_color(c(thumb_th.accent()))
                            .children(pic.map(|im| {
                                img(im).size_full().with_animation(
                                    ("thumb-in", k),
                                    gpui::Animation::new(std::time::Duration::from_millis(200)),
                                    |e, d| e.opacity(d),
                                )
                            }))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_color(c(t.text())).child(b.name.clone()))
                            .child(
                                div()
                                    .ty(Type::P)
                                    .text_color(c(t.text_dim()))
                                    .child(b.subtitle()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_center()
                                    .child(swatches(b, bg, &t))
                                    .child(tang_ui::tag(&t, b.icons.label().to_string()))
                                    // B: remixed / update chips scale 0.8→1 + fade, reverse out.
                                    .when(lv_remix > 0.0, |d| {
                                        d.child(
                                            div()
                                                .opacity(lv_remix.clamp(0.0, 1.0))
                                                .relative()
                                                .top(px(3.0 * (1.0 - lv_remix)))
                                                .child(tang_ui::tag(&t, "remixed")),
                                        )
                                    })
                                    .when(lv_upd > 0.0, |d| {
                                        d.child(
                                            div()
                                                .opacity(lv_upd.clamp(0.0, 1.0))
                                                .relative()
                                                .top(px(3.0 * (1.0 - lv_upd)))
                                                .child(tang_ui::tag(&t, "update")),
                                        )
                                    }),
                            ),
                    )
                    .when(
                        self.tog(53, super::tkey(&b.id), b.can_cycle() && on) > 0.0,
                        |d| {
                            // Next background of this bundle (like Omarchy's cycling). A3: P8 in / out.
                            let lv = self
                                .tog(53, super::tkey(&b.id), b.can_cycle() && on)
                                .clamp(0.0, 1.0);
                            let tg2 = target.clone();
                            d.child(
                                self.edit_item(
                                    SharedString::from(format!("pick-next-{k}")),
                                    "Next background",
                                )
                                .opacity(lv)
                                .on_click(cx.listener(
                                    move |v, _, _w, cx| {
                                        cx.stop_propagation();
                                        v.look_next_background(tg2.as_deref());
                                        cx.notify();
                                    },
                                )),
                            )
                        },
                    )
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.pick_bundle(tg.clone(), &id);
                        v.save_if_dirty(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if target.is_none() {
            rows.push(
                self.edit_item_ax("pick-import", ax::IMPORT_THEME, ax::IMPORT_THEME)
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.edit.picker = None;
                        tang_android_bridge::theme::theme_import_pick();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        self.sheet("theme-picker", tang_core::a11y::HM_THEMES, rows, cx)
    }

    /// Picker card tap: stamp that preset on the target look (applies at
    /// once; a remixed look is simply re-stamped).
    pub(super) fn pick_bundle(&mut self, target: Option<String>, id: &str) {
        match (target.as_deref(), id) {
            (Some(ws), "default") => self.inherit_default_look(ws),
            (t, id) => {
                let key = self.look_key_for(t);
                let before = self.look_at(&key);
                if before.is_modified(&self.bundles.list) {
                    actions_toast("Preset slapped on. Undo if you want your old thang");
                    self.look_undo = Some((key, before, std::time::Instant::now(), false));
                }
                self.apply_preset(t, id);
            }
        }
    }

    /// Picker "Next background" on the target look.
    fn look_next_background(&mut self, target: Option<&str>) {
        let key = self.look_key_for(target);
        let mut l = self.look_at(&key);
        if l.next_background(&self.bundles.list) {
            self.edit_look(&key, |x| *x = l);
        }
    }

    fn confirm_sheet(&self, cf: Confirm, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let (title, body, go) = match &cf {
            Confirm::DeleteWorkspace(id) => {
                let name = self
                    .layout
                    .workspaces
                    .iter()
                    .find(|w| &w.id == id)
                    .map(|w| w.name.clone())
                    .unwrap_or_default();
                (
                    format!("Ditch {name}?"),
                    "Its apps hang back in the drawer.".to_string(),
                    "Remove workspace",
                )
            }
            Confirm::RemovePage(_, _, n) => (
                "Ditch this page?".to_string(),
                format!(
                    "{n} apps and folders hang back in the drawer. Widgets on it get the boot."
                ),
                "Remove page",
            ),
        };
        let mark = |id: &str, label: &str| {
            self.a11y.mark(
                id.to_string(),
                ax::Role::Button,
                label.to_string(),
                ax::flag::CLICKABLE,
            )
        };
        let rows = vec![
            tang_ui::danger_callout(&t, body).into_any_element(),
            tang_ui::button_pair()
                .child(
                    tang_ui::button("cf-cancel", "Cancel")
                        .outlined()
                        .split()
                        .render(&t)
                        .children(mark("cf-cancel", "Cancel"))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.edit.confirm = None;
                            cx.notify();
                        })),
                )
                .child(
                    tang_ui::button("cf-ok", go)
                        .danger()
                        .split()
                        .render(&t)
                        .children(mark("cf-ok", go))
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            match v.edit.confirm.take() {
                                Some(Confirm::DeleteWorkspace(id)) => {
                                    if v.layout.delete_workspace(&id).is_ok() {
                                        // Its look goes with it: a new workspace of the
                                        // same name starts fresh on the default.
                                        let k = tang_core::look::ws_key(&id);
                                        if v.state.looks.remove(&k).is_some() {
                                            v.state_dirty = true;
                                        }
                                        let dir = v.looks_dir().join(&k);
                                        cx.background_executor()
                                            .spawn(async move {
                                                let _ = std::fs::remove_dir_all(dir);
                                            })
                                            .detach();
                                        v.ws = v.layout.default_workspace();
                                        v.apply_bundle();
                                        v.layout_dirty = true;
                                    }
                                }
                                Some(Confirm::RemovePage(ws, p, _)) => v.remove_page_now(ws, &p),
                                None => {}
                            }
                            cx.notify();
                        })),
                )
                .into_any_element(),
        ];
        let _ = &cf;
        self.sheet("confirm", &title, rows, cx)
    }
}

/// 4 swatches (accent, accent2, muted, highlight) of a bundle.
fn swatches(b: &Bundle, bg: usize, t: &tang_theme::Theme) -> AnyElement {
    let Some(th) = b.theme_at(bg) else {
        // Wallpaper (auto): colours come from the system wallpaper.
        return div()
            .ty(Type::Details)
            .text_color(c(t.text_dim()))
            .child(if b.backdrop == Backdrop::System {
                "auto"
            } else {
                ""
            })
            .into_any_element();
    };
    let g = tang_theme::output_gamut();
    div()
        .flex()
        .gap_1()
        .children(
            [
                th.accent(),
                th.palette.blue.to_rgb_in(g),
                th.palette.muted.to_rgb_in(g),
                th.highlight(),
            ]
            .map(|col| {
                div()
                    .size(px(12.0))
                    .rounded(px(6.0))
                    .bg(c(col))
                    .border_1()
                    .border_color(c(t.text_dim()))
            }),
        )
        .into_any_element()
}

fn bundle_uses_system(b: &Bundle) -> bool {
    tang_theme::bundle::uses_palette_mode(b)
}

fn actions_toast(msg: &str) {
    tang_android_bridge::actions::toast(msg);
}

/// A workspace / page card's edge: a raised paper frame (v2), else an outline
/// with a hard shadow. The default one wears an accent ring either way.
fn card_frame<E: Styled + ParentElement>(d: E, th: &tang_theme::Theme, marked: bool) -> E {
    if tang_ui::skin::on() {
        let d = d.child(div().absolute().inset(px(-4.0)).child(tang_ui::skin::piece(20.0, tang_ui::skin::Kind::Raised)));
        return if marked { d.border_2().border_color(c(th.accent())) } else { d };
    }
    d.border(px(if marked { 2.5 } else { 1.5 })).border_color(c(if marked { th.accent() } else { th.text() })).shadow(tang_ui::hard_shadow(th.accent(), 3.0, 3.0))
}
