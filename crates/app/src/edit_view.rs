//! Phase 5 home edit mode: "Edit workspaces" (add, rename, reorder, set
//! default, delete, per-workspace theme), "Edit pages" (page cards: reorder,
//! ✕ remove, ⌂ home page, + Add a page), and the theme picker sheet.
//! Reached from the home long-press menu only.

use gpui::{canvas, div, img, prelude::*, px, AnyElement, Context, LongPressEvent, MouseButton, MouseDownEvent, SharedString, TouchPhase};
use launcher_core::pager::PageKind;
use launcher_theme::bundle::{Backdrop, Bundle};
use tang_ui::{c, ca};

use super::{popup, LauncherView};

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
    pub rename_text: String,
    pub add_page: bool,
    /// Theme picker open, for `None` = the default bundle, or a workspace id.
    pub picker: Option<Option<String>>,
    /// Card being dragged (long-press): its index and the slot under the finger.
    pub drag: Option<CardDrag>,
    /// Cards as last painted (window px) → index, for drag hit tests.
    pub cards: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, usize)>>>,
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
    fn edit_flip(&self, flip: &tang_ui::flip::Flip<u64>, keys: &[u64]) -> (std::collections::HashMap<u64, tang_ui::flip::RowFx>, Vec<(u64, tang_ui::flip::RowFx)>) {
        for (k, b) in self.edit.flip_rec.borrow_mut().drain(..) {
            flip.record(&k, b);
        }
        let (rows, moving) = flip.frame(keys, std::time::Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if moving {
            self.icons_moving.set(true);
        }
        let leaving = rows.iter().filter(|(_, f)| f.leaving).copied().collect();
        (rows.into_iter().collect(), leaving)
    }

    fn edit_card_fx(&self, key: u64, fx: tang_ui::flip::RowFx, card: impl IntoElement) -> AnyElement {
        let probe = super::flip_probe((self.edit.flip_rec.clone(), key), fx);
        let card = div().relative().child(card).child(probe);
        if fx.is_rest() {
            return card.into_any_element();
        }
        div().relative().left(px(fx.dx)).top(px(fx.dy)).opacity(fx.alpha).child(card).into_any_element()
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
                let Some(entity) = entity.upgrade() else { return };
                let claimed = entity.update(cx, |v, cx| {
                    let hit = v.edit.cards.borrow().iter().find(|(b, _)| b.contains(&e.position)).map(|(_, i)| *i);
                    match e.phase {
                        TouchPhase::Started => {
                            if let Some(i) = hit {
                                v.buzz(launcher_android_bridge::actions::Haptic::LongPress);
                                v.edit.drag = Some(CardDrag { from: i, over: i, pos: e.position, start: e.position });
                            }
                        }
                        _ if v.edit.drag.is_none() => {}
                        TouchPhase::Moved => {
                            if let Some(d) = v.edit.drag.as_mut() {
                                d.pos = e.position;
                                if let Some(i) = hit {
                                    if i != d.over {
                                        d.over = i;
                                        v.buzz(launcher_android_bridge::actions::Haptic::ClockTick);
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
fn card_probe(cards: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, usize)>>>, i: usize) -> AnyElement {
    canvas(move |b, _, _| cards.borrow_mut().push((b, i)), |_, _, _, _| {}).absolute().inset_0().into_any_element()
}

const CARD_W: f32 = 110.0;
const CARD_H: f32 = 196.0;

impl LauncherView {
    pub(super) fn edit_open(&self) -> bool {
        self.edit.screen.is_some() || self.edit.picker.is_some()
    }

    /// Back in edit mode: innermost first. Returns whether it handled Back.
    pub(super) fn edit_back(&mut self) -> bool {
        if self.edit.confirm.take().is_some() {
            return true;
        }
        if std::mem::take(&mut self.edit.add_page) {
            return true;
        }
        if self.edit.renaming.take().is_some() {
            self.hide_keyboard();
            return true;
        }
        if self.edit.picker.take().is_some() || self.edit.screen.take().is_some() {
            self.layout_dirty = true;
            return true;
        }
        false
    }

    /// Keyboard input while renaming a workspace. Returns true if consumed.
    pub(super) fn edit_input(&mut self, s: &str) -> bool {
        let Some(id) = self.edit.renaming.clone() else { return false };
        match s {
            "\x08" => {
                self.edit.rename_text.pop();
            }
            "\n" => {
                // Empty reverts (rename_workspace refuses it).
                let _ = self.layout.rename_workspace(&id, &self.edit.rename_text);
                self.edit.renaming = None;
                self.layout_dirty = true;
                self.hide_keyboard();
            }
            t => {
                if self.edit.rename_text.chars().count() < 20 {
                    self.edit.rename_text.push_str(t);
                }
            }
        }
        true
    }

    fn edit_item(&self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active();
        div()
            .id(id.into())
            .px_3()
            .h(px(32.0))
            .rounded(px(16.0))
            .flex()
            .items_center()
            .text_size(tang_ui::rem(13.0))
            .text_color(c(t.text()))
            .bg(c(popup::muted(t)))
            .child(label.into())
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
                if let Some(id) = self.layout.workspaces.get(ws).and_then(|w| w.pages.get(from)).map(|p| p.id.clone()) {
                    let _ = self.layout.move_page(ws, &id, to);
                }
            }
            None => return,
        }
        self.buzz(launcher_android_bridge::actions::Haptic::Confirm);
        self.layout_dirty = true;
    }

    /// Lift / drop-slot look for card `i` while a card drag runs.
    fn card_drag_style(&self, i: usize, d: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active();
        match self.edit.drag {
            Some(g) if g.from == i => {
                let (dx, dy): (f32, f32) = ((g.pos.x - g.start.x).into(), (g.pos.y - g.start.y).into());
                d.relative().left(px(dx)).top(px(dy - 6.0)).shadow(tang_ui::hard_shadow(t.text(), 3.0, 3.0))
            }
            Some(g) if g.over == i => d.border_2().border_color(c(t.accent())),
            _ => d,
        }
    }

    /// Edit-mode card preview: workspace `i`'s home grid in miniature (its
    /// icons at their cells, dock row), on the workspace's own theme colours.
    fn ws_preview(&self, i: usize) -> AnyElement {
        let t = self.themes.active();
        let w = &self.layout.workspaces[i];
        let b = launcher_theme::bundle::resolve(&self.bundles.list, &w.theme, &self.config.theme);
        let th = b.theme_at(self.state.bundle_bg.get(&b.id).copied().unwrap_or(0) as usize).cloned().unwrap_or_else(|| t.clone());
        let cols = self.geo.cols.max(4);
        let rows = self.geo.rows.max(4).min(6);
        let (pw, ph) = (72.0, 120.0);
        let cell = ((pw - 8.0) / cols as f32).min((ph - 28.0) / rows as f32);
        let cells = w.home_grid().map(|g| w.pages[g].cells.clone()).unwrap_or_default();
        let icon = |item: &launcher_core::layout::Item| -> AnyElement {
            let sz = (cell * 0.8).max(4.0);
            match item {
                launcher_core::layout::Item::App(id) => match self.icons.get(id) {
                    Some((_, r)) => img(r.clone()).size(px(sz)).into_any_element(),
                    None => div().size(px(sz)).rounded(px(sz / 2.0)).bg(c(th.accent())).into_any_element(),
                },
                _ => div().size(px(sz)).rounded(px(sz / 4.0)).bg(c(th.surface())).into_any_element(),
            }
        };
        let mut grid = div().relative().w(px(cell * cols as f32)).h(px(cell * rows as f32));
        for c0 in cells.iter().filter(|c| c.row < rows && c.col < cols) {
            grid = grid.child(div().absolute().left(px(c0.col as f32 * cell)).top(px(c0.row as f32 * cell)).size(px(cell)).flex().items_center().justify_center().child(icon(&c0.item)));
        }
        let dock = div().flex().gap(px(2.0)).children(self.layout.dock.slots.iter().take(6).map(|it| icon(it)));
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

    /// Full-screen edit surfaces (over home), in paint order.
    pub(super) fn edit_view(&self, vw: f32, top: f32, bottom: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        self.edit.cards.borrow_mut().clear();
        // A6: the edit screen rises as a full-height sheet (§5.5) and is
        // drawn from its presence's snapshot through the exit.
        if let Some(screen) = self.fx.edit.drawn() {
            let t = self.themes.active().clone();
            let body = match screen {
                Edit::Workspaces => self.workspaces_editor(vw, cx),
                Edit::Pages => self.pages_editor(vw, cx),
            };
            let title = match screen {
                Edit::Workspaces => "Edit workspaces",
                Edit::Pages => "Edit pages",
            };
            out.push(
                div()
                    .id("edit-screen")
                    .absolute()
                    .inset_0()
                    .pt(px(top + 8.0))
                    .pb(px(bottom + 8.0))
                    .bg(ca(t.bg(), 0xf0))
                    .occlude()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .px_4()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(tang_ui::rem(20.0)).text_color(c(t.text())).child(title))
                            .child(self.edit_item("edit-done", "Done").on_click(cx.listener(|v, _, _w, cx| {
                                v.edit.screen = None;
                                v.edit.renaming = None;
                                v.layout_dirty = true;
                                cx.notify();
                            }))),
                    )
                    .children({
                        // A7: the workspace bar drops in from the top on Pages (P8 rise).
                        let lv = self.tog(54, 0, matches!(screen, Edit::Pages));
                        (lv > 0.0).then(|| self.workspace_bar(cx)).flatten().map(|b| div().relative().top(px(-24.0 * (1.0 - lv))).opacity(lv.clamp(0.0, 1.0)).child(b))
                    })
                    .child({
                        // A7: Workspaces <-> Pages body swap, lateral ±32 by tab order (P1).
                        let lv = self.tog(55, 0, matches!(screen, Edit::Pages)).clamp(0.0, 1.0);
                        let (dx, a) = if matches!(screen, Edit::Pages) { (32.0 * (1.0 - lv), lv) } else { (-32.0 * lv, 1.0 - lv) };
                        div().id("edit-body").flex_1().min_h_0().when(self.edit.drag.is_none(), |d| d.overflow_y_scroll()).px_3().relative().left(px(dx)).opacity(a).child(body)
                    })
                    .child(card_tracker(cx.entity().downgrade()).absolute().inset_0())
                    .into_any_element(),
            );
            out = self.fx.layer(&self.fx.edit, out, super::fx_view::Layers::Push);
        }
        // A8 / A9 / A10: sheets over edit enter and exit through their
        // presences (the snapshot is drawn while one exits).
        if self.fx.edit_add.mounted() {
            out.extend(self.fx.layer_one(&self.fx.edit_add, Some(self.add_page_sheet(cx))));
        }
        if let Some(target) = self.fx.edit_picker.drawn() {
            out.extend(self.fx.layer_one(&self.fx.edit_picker, Some(self.theme_picker(target.clone(), cx))));
        }
        if let Some(cf) = self.fx.edit_confirm.drawn() {
            out.extend(self.fx.layer_one(&self.fx.edit_confirm, Some(self.confirm_sheet(cf.clone(), cx))));
        }
        out
    }

    fn workspaces_editor(&self, _vw: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let order = self.layout.workspace_order();
        let n = order.len();
        let def = self.layout.default_workspace();
        let wkeys: Vec<u64> = order.iter().map(|&i| edit_key(&self.layout.workspaces[i].id)).collect();
        let (wfx, wleaving) = self.edit_flip(&self.edit.ws_flip, &wkeys);
        let cards = order.into_iter().enumerate().map(|(pos, i)| {
            let w = &self.layout.workspaces[i];
            let id = w.id.clone();
            // A11 (P8 / P10): tags, move buttons and the rename ring come and go in place.
            let tk = super::tkey(&id);
            let (lv_ren, lv_def, lv_l, lv_r, lv_sd) = (self.tog(40, tk, renaming_of(self, &id)), self.tog(41, tk, i == def), self.tog(42, tk, pos > 0), self.tog(43, tk, pos + 1 < n), self.tog(44, tk, i != def));
            let renaming = self.edit.renaming.as_deref() == Some(id.as_str());
            let name: SharedString = if renaming { format!("{}▏", self.edit.rename_text).into() } else { w.name.clone().into() };
            let theme_id = self.layout.workspace_theme(i, "default").to_string();
            let theme_label: SharedString = if w.theme == "default" { "Same as default".into() } else { theme_id.clone().into() };
            let bundle = launcher_theme::bundle::resolve(&self.bundles.list, &w.theme, &self.config.theme).clone();
            let (id_r, id_t, id_l, id_rgt, id_def, id_del) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
            let card = div()
                .id(("ws-card", i))
                .child(card_probe(self.edit.cards.clone(), pos))
                .p_3()
                .rounded(px(16.0))
                .bg(c(t.surface()))
                .flex()
                .flex_col()
                .gap_2()
                .child(self.ws_preview(i))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id(("ws-name", i))
                                .flex_1()
                                .px_2()
                                .py_1()
                                .rounded(px(8.0))
                                .text_size(tang_ui::rem(17.0))
                                .text_color(c(t.text()))
                                .when(lv_ren > 0.0, |d| d.bg(tang_ui::enter::fade(c(popup::muted(&t)), lv_ren)).border_2().border_color(tang_ui::enter::fade(c(t.accent()), lv_ren)))
                                .child(name)
                                .on_click(cx.listener(move |v, _, _w, cx| {
                                    v.edit.rename_text = v.layout.workspaces.iter().find(|w| w.id == id_r).map(|w| w.name.clone()).unwrap_or_default();
                                    v.edit.renaming = Some(id_r.clone());
                                    v.show_keyboard();
                                    cx.notify();
                                })),
                        )
                        .when(lv_def > 0.0, |d| d.child(div().opacity(lv_def.clamp(0.0, 1.0)).top(px(4.0 * (1.0 - lv_def))).relative().child(tang_ui::tag(&t, "default")))),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            self.edit_item(SharedString::from(format!("ws-theme-{i}")), format!("Theme ›  {theme_label}"))
                                .child(swatches(&bundle, self.state.bundle_bg.get(&bundle.id).copied().unwrap_or(0) as usize, &t))
                                .on_click(cx.listener(move |v, _, _w, cx| {
                                    v.edit.picker = Some(Some(id_t.clone()));
                                    cx.notify();
                                })),
                        )
                        .child(div().text_size(tang_ui::rem(12.0)).text_color(c(t.text_dim())).child(format!("Icons: {}", bundle.icons.label()))),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .when(lv_l > 0.0, |d| {
                            d.child(self.edit_item(SharedString::from(format!("ws-left-{i}")), "◀").opacity(lv_l.clamp(0.0, 1.0)).on_click(cx.listener(move |v, _, _w, cx| {
                                let _ = v.layout.move_workspace(&id_l, pos - 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        })
                        .when(lv_r > 0.0, |d| {
                            d.child(self.edit_item(SharedString::from(format!("ws-right-{i}")), "▶").opacity(lv_r.clamp(0.0, 1.0)).on_click(cx.listener(move |v, _, _w, cx| {
                                let _ = v.layout.move_workspace(&id_rgt, pos + 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        })
                        .when(lv_sd > 0.0, |d| {
                            d.child(self.edit_item(SharedString::from(format!("ws-def-{i}")), "Set default").opacity(lv_sd.clamp(0.0, 1.0)).on_click(cx.listener(move |v, _, _w, cx| {
                                let _ = v.layout.set_default_workspace(&id_def);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                            // The default workspace has no trash until another is default.
                            .child(self.edit_item(SharedString::from(format!("ws-del-{i}")), "Delete…").text_color(c(t.accent())).on_click(cx.listener(move |v, _, _w, cx| {
                                v.edit.confirm = Some(Confirm::DeleteWorkspace(id_del.clone()));
                                cx.notify();
                            })))
                        }),
                );
            let key = edit_key(&self.layout.workspaces[i].id);
            self.edit_card_fx(key, wfx.get(&key).copied().unwrap_or(tang_ui::flip::RowFx::REST), self.card_drag_style(pos, card))
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(cards)
            // Deleted workspaces close their slot (their data is gone).
            .children(wleaving.iter().map(|(k, f)| div().flex_none().h(px(self.edit.ws_flip.height(k) * f.grow)).mt(px(-12.0 * (1.0 - f.grow)))))
            .child(self.edit_item("ws-new", "+ New workspace").h(px(48.0)).justify_center().on_click(cx.listener(|v, _, _w, cx| {
                let n = v.layout.workspaces.len() + 1;
                if let Ok(id) = v.layout.add_workspace(&format!("Workspace {n}")) {
                    v.edit.rename_text = v.layout.workspaces.iter().find(|w| w.id == id).map(|w| w.name.clone()).unwrap_or_default();
                    v.edit.renaming = Some(id);
                    v.show_keyboard();
                }
                v.layout_dirty = true;
                cx.notify();
            })))
            .into_any_element()
    }

    fn pages_editor(&self, _vw: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let ws = self.current_ws();
        let Some(w) = self.layout.workspaces.get(ws) else { return div().into_any_element() };
        let home = w.home_page as usize;
        let n = w.pages.len();
        let av = self.availability();
        let pkeys: Vec<u64> = w.pages.iter().map(|p| edit_key(&p.id)).collect();
        let (pfx, pleaving) = self.edit_flip(&self.edit.pg_flip, &pkeys);
        let cards = w.pages.iter().enumerate().map(|(i, p)| {
            let key = edit_key(&p.id);
            let (lv_dim, lv_nh, lv_pl, lv_pr, lv_home) = (self.tog(45, key, !av.shows(&PageKind::parse(&p.kind))), self.tog(46, key, i != home), self.tog(47, key, i > 0), self.tog(48, key, i + 1 < n), self.tog(49, key, i == home));
            let kind = PageKind::parse(&p.kind);
            let is_home = i == home;
            let label = match kind {
                PageKind::Grid => format!("Icon grid · {}", p.cells.len()),
                PageKind::Feed => "Feed".to_string(),
                PageKind::Recordings => "Recordings".to_string(),
                PageKind::Unknown(ref k) => format!("{k} (newer Tang)"),
            };
            let (pid_x, pid_h, pid_l, pid_r) = (p.id.clone(), p.id.clone(), p.id.clone(), p.id.clone());
            (key, div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    self.card_drag_style(i, div()
                        .id(("page-card", i))
                        .child(card_probe(self.edit.cards.clone(), i)))
                        .relative()
                        .w(px(CARD_W))
                        .h(px(CARD_H))
                        .rounded(px(14.0))
                        .bg(c(t.surface()))
                        .opacity(1.0 - 0.45 * lv_dim.clamp(0.0, 1.0))
                        .p_2()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(div().text_size(tang_ui::rem(12.0)).text_color(c(t.text())).child(label))
                        .when(lv_nh > 0.0, |d| {
                            d.child(
                                div()
                                    .opacity(lv_nh.clamp(0.0, 1.0))
                                    .id(("page-x", i))
                                    .absolute()
                                    .top(px(4.0))
                                    .right(px(4.0))
                                    .size(px(28.0))
                                    .rounded(px(14.0))
                                    .bg(c(popup::muted(&t)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(c(t.text()))
                                    .child("×")
                                    .on_click(cx.listener(move |v, _, _w, cx| {
                                        let ws = v.current_ws();
                                        match v.layout.remove_page_needs_confirm(ws, &pid_x) {
                                            Some(k) => v.edit.confirm = Some(Confirm::RemovePage(ws, pid_x.clone(), k)),
                                            None => v.remove_page_now(ws, &pid_x),
                                        }
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .when(lv_pl > 0.0, |d| {
                            d.child(self.edit_item(SharedString::from(format!("pg-l-{i}")), "◀").opacity(lv_pl.clamp(0.0, 1.0)).on_click(cx.listener(move |v, _, _w, cx| {
                                let ws = v.current_ws();
                                let _ = v.layout.move_page(ws, &pid_l, i - 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        })
                        .child(
                            self.edit_item(SharedString::from(format!("pg-h-{i}")), if is_home { "⌂ home" } else { "⌂" })
                                .when(lv_home > 0.0, |d| d.bg(tang_ui::enter::fade(c(t.accent()), lv_home)))
                                .when(lv_home > 0.5, |d| d.text_color(c(t.bg())))
                                .on_click(cx.listener(move |v, _, _w, cx| {
                                    let ws = v.current_ws();
                                    let _ = v.layout.set_home_page(ws, &pid_h);
                                    v.layout_dirty = true;
                                    cx.notify();
                                })),
                        )
                        .when(lv_pr > 0.0, |d| {
                            d.child(self.edit_item(SharedString::from(format!("pg-r-{i}")), "▶").opacity(lv_pr.clamp(0.0, 1.0)).on_click(cx.listener(move |v, _, _w, cx| {
                                let ws = v.current_ws();
                                let _ = v.layout.move_page(ws, &pid_r, i + 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        }),
                )
                .into_any_element())
        })
        .map(|(key, el)| self.edit_card_fx(key, pfx.get(&key).copied().unwrap_or(tang_ui::flip::RowFx::REST), el))
        .collect::<Vec<_>>();
        let plus = div()
            .id("page-add")
            .w(px(CARD_W))
            .h(px(CARD_H))
            .rounded(px(14.0))
            .border_2()
            .border_dashed()
            .border_color(c(t.text_dim()))
            .flex()
            .items_center()
            .justify_center()
            .text_size(tang_ui::rem(28.0))
            .text_color(c(t.text_dim()))
            .child("+")
            .on_click(cx.listener(|v, _, _w, cx| {
                v.edit.add_page = true;
                cx.notify();
            }))
            .into_any_element();
        // Removed pages close their slot (their data is gone).
        let closing = pleaving.iter().map(|(_, f)| div().flex_none().w(px(CARD_W * f.grow)).h(px(CARD_H)));
        div().flex().flex_wrap().gap_3().justify_center().children(cards).children(closing).child(plus).into_any_element()
    }

    pub(super) fn remove_page_now(&mut self, ws: usize, page: &str) {
        match self.layout.remove_page(ws, page) {
            Ok(widgets) => {
                for id in widgets.into_iter().filter(|&id| id >= 0) {
                    launcher_android_bridge::widgets::remove(id);
                }
                self.layout.current_page = None;
                self.layout_dirty = true;
            }
            Err(e) => log::warn!("remove page {page}: {e:?}"),
        }
    }

    fn sheet(&self, id: &'static str, title: &str, rows: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        div()
            .id(id)
            .absolute()
            .inset_0()
            .occlude()
            .bg(ca(launcher_theme::Rgb(0), (popup::SCRIM * 255.0) as u8))
            .flex()
            .flex_col()
            .justify_end()
            .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                v.edit.add_page = false;
                v.edit.picker = None;
                v.edit.confirm = None;
                cx.notify();
            }))
            .child(
                div()
                    .id(SharedString::from(format!("{id}-body")))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .max_h(px(560.0))
                    .overflow_y_scroll()
                    .rounded_t(px(24.0))
                    .bg(c(t.surface()))
                    .p_4()
                    .pb(px(32.0))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_size(tang_ui::rem(18.0)).text_color(c(t.text())).child(title.to_string()))
                    .children(rows),
            )
            .into_any_element()
    }

    fn add_page_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let av = self.availability();
        let row = |k: PageKind, label: &'static str, desc: &'static str, why: Option<&'static str>| {
            // Feed can be placed before Phase 7 (its slot is skipped until then);
            // Recordings needs a source first.
            let enabled = why.is_none() || av.shows(&k);
            div()
                .id(SharedString::from(format!("add-{}", k.as_str())))
                .p_3()
                .rounded(px(12.0))
                .bg(c(popup::muted(&t)))
                .opacity(1.0 - 0.45 * self.tog(50, super::tkey(k.as_str()), !enabled).clamp(0.0, 1.0))
                .flex()
                .flex_col()
                .child(div().text_color(c(t.text())).child(label))
                .child(div().text_size(tang_ui::rem(12.0)).text_color(c(t.text_dim())).child(if enabled { desc } else { why.unwrap_or(desc) }))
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
            row(PageKind::Grid, "Icon grid", "Another page of apps, folders and widgets", None),
            row(PageKind::Feed, "Feed", "Your RSS feed, newest stories first", None),
            row(
                PageKind::Recordings,
                "Recordings",
                "Call recordings, playable in place",
                Some("Unavailable: no call recordings found yet. Turn on call recording in Phone → Settings."),
            ),
        ];
        self.sheet("add-page", "Add a page", rows, cx)
    }

    fn theme_picker(&self, target: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let current = match &target {
            None => self.config.theme.clone(),
            Some(ws) => self.layout.workspaces.iter().find(|w| &w.id == ws).map(|w| w.theme.clone()).unwrap_or_default(),
        };
        let mut rows: Vec<AnyElement> = vec![div().text_size(tang_ui::rem(12.0)).text_color(c(t.text_dim())).child("Colours, wallpaper and icons together").into_any_element()];
        if target.is_none() {
            // System wallpaper: home screen, lock screen or both
            // (WallpaperManager FLAG_SYSTEM = 1, FLAG_LOCK = 2).
            for (id, label, which) in [
                ("pick-syswall-home", "Hang it on home", 1),
                ("pick-syswall-lock", "Hang it on the lock screen", 2),
                ("pick-syswall-both", "Hang it on home + lock", 3),
            ] {
                rows.push(
                    self.edit_item(id, label)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            let (vw, vh): (f32, f32) = (w.viewport_size().width.into(), w.viewport_size().height.into());
                            let k = w.scale_factor();
                            v.set_system_wallpaper(which, (vw * k).round() as u32, (vh * k).round() as u32);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }
        if target.is_some() {
            let tg = target.clone();
            rows.push(
                self.edit_item("pick-same", "Same as default")
                    .border_2().border_color(tang_ui::enter::fade(c(t.accent()), self.tog(51, 0, current == "default").clamp(0.0, 1.0)))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.pick_bundle(tg.clone(), "default");
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        for (k, b) in self.bundles.list.iter().enumerate() {
            let on = b.id == current;
            let (tg, id, id2) = (target.clone(), b.id.clone(), b.id.clone());
            let thumb_th = b.theme_at(self.state.bundle_bg.get(&b.id).copied().unwrap_or(0) as usize).cloned().unwrap_or_else(|| t.clone());
            rows.push(
                div()
                    .id(("pick", k))
                    .p_2()
                    .rounded(px(14.0))
                    .bg(c(popup::muted(&t)))
                    .border_2().border_color(tang_ui::enter::fade(c(t.accent()), self.tog(52, super::tkey(&b.id), on).clamp(0.0, 1.0)))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().w(px(44.0)).h(px(72.0)).rounded(px(8.0)).bg(c(thumb_th.bg())).border_1().border_color(c(thumb_th.accent())))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_color(c(t.text())).child(b.name.clone()))
                            .child(div().text_size(tang_ui::rem(12.0)).text_color(c(t.text_dim())).child(b.subtitle()))
                            .child(div().flex().gap_2().items_center().child(swatches(b, self.state.bundle_bg.get(&b.id).copied().unwrap_or(0) as usize, &t)).child(tang_ui::tag(&t, b.icons.label().to_string()))),
                    )
                    .when(self.tog(53, super::tkey(&b.id), b.can_cycle() && on) > 0.0, |d| {
                        // Next background of this bundle (like Omarchy's cycling). A3: P8 in / out.
                        let lv = self.tog(53, super::tkey(&b.id), b.can_cycle() && on).clamp(0.0, 1.0);
                        d.child(self.edit_item(SharedString::from(format!("pick-next-{k}")), "Next background").opacity(lv).on_click(cx.listener(move |v, _, _w, cx| {
                            cx.stop_propagation();
                            if v.active_bundle().id == id2 {
                                v.theme_next();
                            }
                            cx.notify();
                        })))
                    })
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.pick_bundle(tg.clone(), &id);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if target.is_none() {
            rows.push(
                self.edit_item("pick-import", "Import…  (Omarchy theme folder)")
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.edit.picker = None;
                        launcher_android_bridge::theme::theme_import_pick();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        self.sheet("theme-picker", "Themes", rows, cx)
    }

    /// Picker selection applies instantly.
    pub(super) fn pick_bundle(&mut self, target: Option<String>, id: &str) {
        match target {
            None => self.set_default_bundle(id),
            Some(ws) => {
                if let Some(w) = self.layout.workspaces.iter_mut().find(|w| w.id == ws) {
                    w.theme = id.to_string();
                    self.layout_dirty = true;
                }
                self.apply_bundle();
            }
        }
    }

    fn confirm_sheet(&self, cf: Confirm, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let (title, body) = match &cf {
            Confirm::DeleteWorkspace(id) => {
                let name = self.layout.workspaces.iter().find(|w| &w.id == id).map(|w| w.name.clone()).unwrap_or_default();
                (format!("Delete {name}?"), "Its apps return to the drawer.".to_string())
            }
            Confirm::RemovePage(_, _, n) => ("Remove this page?".to_string(), format!("{n} apps and folders move to the drawer. Widgets on it are removed.")),
        };
        let rows = vec![
            div().text_color(c(t.text_dim())).child(body).into_any_element(),
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(self.edit_item("cf-cancel", "Cancel").on_click(cx.listener(|v, _, _w, cx| {
                    v.edit.confirm = None;
                    cx.notify();
                })))
                .child(self.edit_item("cf-ok", "Remove").bg(c(t.accent())).text_color(c(t.bg())).on_click(cx.listener(move |v, _, _w, cx| {
                    match v.edit.confirm.take() {
                        Some(Confirm::DeleteWorkspace(id)) => {
                            if v.layout.delete_workspace(&id).is_ok() {
                                v.ws = v.layout.default_workspace();
                                v.apply_bundle();
                                v.layout_dirty = true;
                            }
                        }
                        Some(Confirm::RemovePage(ws, p, _)) => v.remove_page_now(ws, &p),
                        None => {}
                    }
                    cx.notify();
                })))
                .into_any_element(),
        ];
        let _ = &cf;
        self.sheet("confirm", &title, rows, cx)
    }
}

/// 4 swatches (accent, accent2, muted, highlight) of a bundle.
fn swatches(b: &Bundle, bg: usize, t: &launcher_theme::Theme) -> AnyElement {
    let Some(th) = b.theme_at(bg) else {
        // Wallpaper (auto): colours come from the system wallpaper.
        return div().text_size(tang_ui::rem(11.0)).text_color(c(t.text_dim())).child(if b.backdrop == Backdrop::System { "auto" } else { "" }).into_any_element();
    };
    let g = launcher_theme::output_gamut();
    div()
        .flex()
        .gap_1()
        .children([th.accent(), th.palette.blue.to_rgb_in(g), th.palette.muted.to_rgb_in(g), th.highlight()].map(|col| div().size(px(12.0)).rounded(px(6.0)).bg(c(col)).border_1().border_color(c(t.text_dim()))))
        .into_any_element()
}
