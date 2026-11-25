//! Phase 5 home edit mode: "Edit workspaces" (add, rename, reorder, set
//! default, delete, per-workspace theme), "Edit pages" (page cards: reorder,
//! ✕ remove, ⌂ home page, + Add a page), and the theme picker sheet.
//! Reached from the home long-press menu only.

use gpui::{canvas, div, img, prelude::*, px, AnyElement, Context, LongPressEvent, MouseButton, MouseDownEvent, SharedString, TouchPhase};
use launcher_core::a11y as ax;
use launcher_core::pager::PageKind;
use launcher_theme::bundle::{Backdrop, Bundle};
use tang_ui::{c, ca, Type, TypeExt};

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
    /// The name is "selected" as when a rename starts: the first key replaces
    /// it and Backspace clears it (no appending to a prefilled name).
    pub rename_fresh: bool,
    pub add_page: bool,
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
                if std::mem::take(&mut self.edit.rename_fresh) {
                    self.edit.rename_text.clear();
                } else {
                    self.edit.rename_text.pop();
                }
            }
            "\n" => {
                // Empty reverts (rename_workspace refuses it).
                let _ = self.layout.rename_workspace(&id, &self.edit.rename_text);
                self.edit.renaming = None;
                self.edit.rename_fresh = false;
                self.layout_dirty = true;
                self.hide_keyboard();
            }
            t => {
                if std::mem::take(&mut self.edit.rename_fresh) {
                    self.edit.rename_text.clear();
                }
                if self.edit.rename_text.chars().count() < 20 {
                    self.edit.rename_text.push_str(t);
                }
            }
        }
        true
    }

    /// A pill control; its accessibility label is the visible `label`.
    fn edit_item(&self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> gpui::Stateful<gpui::Div> {
        let label = label.into();
        self.edit_item_ax(id, label.clone(), label.to_string())
    }

    /// [`Self::edit_item`] with a plain spoken label (glyphs, Tang copy).
    fn edit_item_ax(&self, id: impl Into<SharedString>, label: impl Into<SharedString>, spoken: impl Into<String>) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active();
        let id: SharedString = id.into();
        div()
            .id(id.clone())
            .relative()
            .children(self.a11y.mark_slop(id.to_string(), ax::Role::Button, spoken, ax::flag::CLICKABLE, 8.0))
            .px_3()
            .h(px(32.0))
            .rounded(px(16.0))
            .flex()
            .items_center()
            .ty(Type::P)
            .text_color(c(t.text()))
            .bg(c(popup::muted(t)))
            .child(label.into())
    }

    /// A small pill control (◀ ▶ ⌂) whose 48 dp hit and a11y node wrap the
    /// 32 dp pill: the hit is 48 tall (pulled back to 32 by negative margins)
    /// and at least 48 wide, pulled back sideways too so the pill row keeps
    /// its design width (the page grid keeps its columns). `fill`/`ink`
    /// colour the pill.
    fn edit_btn_ax(&self, id: impl Into<SharedString>, label: impl Into<SharedString>, spoken: impl Into<String>, fill: gpui::Rgba, ink: gpui::Rgba) -> gpui::Stateful<gpui::Div> {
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
            .children(self.a11y.mark(id.to_string(), ax::Role::Button, spoken, ax::flag::CLICKABLE))
            .child(
                div().h(px(32.0)).min_w(px(32.0)).px_3().rounded(px(16.0)).flex().items_center().justify_center()
                    .ty(Type::P).text_color(ink).bg(fill).child(label.into()),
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
    pub(super) fn edit_view(&self, vw: f32, vh: f32, top: f32, bottom: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        self.edit.cards.borrow_mut().clear();
        self.reveal_rename(vh - bottom - 16.0);
        if let Some(screen) = &self.edit.screen {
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
                            // The title gives way (ellipsizes) so Done keeps its
                            // whole 48 dp target on screen at any font scale.
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::H2).text_color(c(t.text())).child(title))
                            .child(self.edit_item("edit-done", "Done").flex_none().on_click(cx.listener(|v, _, _w, cx| {
                                v.edit.screen = None;
                                v.edit.renaming = None;
                                v.layout_dirty = true;
                                cx.notify();
                            }))),
                    )
                    .children(matches!(screen, Edit::Pages).then(|| self.workspace_bar(cx)).flatten())
                    .child(div().id("edit-body").flex_1().min_h_0().when(self.edit.drag.is_none(), |d| d.overflow_y_scroll()).track_scroll(&self.edit.scroll).px_3().child(body))
                    .child(card_tracker(cx.entity().downgrade()).absolute().inset_0())
                    .into_any_element(),
            );
        }
        if self.edit.add_page {
            out.push(self.add_page_sheet(cx));
        }
        if let Some(target) = &self.edit.picker {
            out.push(self.theme_picker(target.clone(), cx));
        }
        if let Some(cf) = &self.edit.confirm {
            out.push(self.confirm_sheet(cf.clone(), cx));
        }
        out
    }

    fn workspaces_editor(&self, _vw: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let order = self.layout.workspace_order();
        let n = order.len();
        let def = self.layout.default_workspace();
        let cards = order.into_iter().enumerate().map(|(pos, i)| {
            let w = &self.layout.workspaces[i];
            let id = w.id.clone();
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
                                .relative()
                                .when(renaming, |d| {
                                    let probe = self.edit.rename_probe.clone();
                                    d.child(canvas(move |b, _, _| probe.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
                                })
                                .children(if renaming {
                                    self.a11y.mark(format!("ws-name/{i}"), ax::Role::EditText, self.edit.rename_text.clone(), ax::flag::EDITABLE | ax::flag::FOCUSED)
                                } else {
                                    self.a11y.mark(format!("ws-name/{i}"), ax::Role::Button, ax::ws_action(ax::WsAction::Rename, &w.name, ""), ax::flag::CLICKABLE)
                                })
                                .flex_1()
                                .min_h(px(popup::ROW_HIT))
                                .flex()
                                .items_center()
                                .px_2()
                                .py_1()
                                .rounded(px(8.0))
                                .ty(Type::H4)
                                .text_color(c(t.text()))
                                .when(renaming, |d| d.bg(c(popup::muted(&t))).border_2().border_color(c(t.accent())))
                                // A fresh rename shows the name selected (highlight fill).
                                .child(div().when(renaming && self.edit.rename_fresh, |d| d.bg(c(t.highlight())).text_color(c(t.bg()))).child(name))
                                .on_click(cx.listener(move |v, _, _w, cx| {
                                    v.edit.rename_text = v.layout.workspaces.iter().find(|w| w.id == id_r).map(|w| w.name.clone()).unwrap_or_default();
                                    v.edit.renaming = Some(id_r.clone());
                                    v.edit.rename_fresh = true;
                                    v.show_keyboard();
                                    cx.notify();
                                })),
                        )
                        .when(i == def, |d| d.child(tang_ui::tag(&t, "default"))),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            // Label and swatches wrap inside the pill (it grows
                            // taller) so nothing passes the card edge at large scales.
                            self.edit_item_ax(SharedString::from(format!("ws-theme-{i}")), "", ax::ws_action(ax::WsAction::Theme, &w.name, &theme_label))
                                .h_auto()
                                .min_h(px(32.0))
                                .py_1()
                                .max_w_full()
                                .min_w_0()
                                .flex_wrap()
                                .gap_x_2()
                                .gap_y_1()
                                .child(div().min_w_0().child(format!("Theme ›  {theme_label}")))
                                .child(swatches(&bundle, self.state.bundle_bg.get(&bundle.id).copied().unwrap_or(0) as usize, &t))
                                .on_click(cx.listener(move |v, _, _w, cx| {
                                    v.edit.picker = Some(Some(id_t.clone()));
                                    cx.notify();
                                })),
                        )
                        .child(div().ty(Type::P).text_color(c(t.text_dim())).child(format!("Icons: {}", bundle.icons.label()))),
                )
                // Wraps so every button stays inside the card at large font
                // scales. 16 dp gaps (and 8 dp extra above) keep the 48 dp
                // hits (◀ ▶ slop 8 sideways and up/down, pill slop 8 up/down)
                // from overlapping each other or the Theme pill's hit.
                .child(
                    div()
                        .mt_2()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_4()
                        .when(pos > 0, |d| {
                            d.child(self.edit_btn_ax(SharedString::from(format!("ws-left-{i}")), "◀", ax::ws_action(ax::WsAction::Left, &w.name, ""), c(popup::muted(&t)), c(t.text())).on_click(cx.listener(move |v, _, _w, cx| {
                                let _ = v.layout.move_workspace(&id_l, pos - 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        })
                        .when(pos + 1 < n, |d| {
                            d.child(self.edit_btn_ax(SharedString::from(format!("ws-right-{i}")), "▶", ax::ws_action(ax::WsAction::Right, &w.name, ""), c(popup::muted(&t)), c(t.text())).on_click(cx.listener(move |v, _, _w, cx| {
                                let _ = v.layout.move_workspace(&id_rgt, pos + 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        })
                        .when(i != def, |d| {
                            d.child(self.edit_item_ax(SharedString::from(format!("ws-def-{i}")), "Set default", ax::ws_action(ax::WsAction::Default, &w.name, "")).on_click(cx.listener(move |v, _, _w, cx| {
                                let _ = v.layout.set_default_workspace(&id_def);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                            // The default workspace has no trash until another is default.
                            .child(self.edit_item_ax(SharedString::from(format!("ws-del-{i}")), "Delete…", ax::ws_action(ax::WsAction::Delete, &w.name, "")).text_color(c(t.accent())).on_click(cx.listener(move |v, _, _w, cx| {
                                v.edit.confirm = Some(Confirm::DeleteWorkspace(id_del.clone()));
                                cx.notify();
                            })))
                        }),
                );
            self.card_drag_style(pos, card)
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(cards)
            .child(self.edit_item_ax("ws-new", "+ New workspace", ax::NEW_WORKSPACE).h(px(48.0)).justify_center().on_click(cx.listener(|v, _, _w, cx| {
                let n = v.layout.workspaces.len() + 1;
                if let Ok(id) = v.layout.add_workspace(&format!("Workspace {n}")) {
                    v.edit.rename_text = v.layout.workspaces.iter().find(|w| w.id == id).map(|w| w.name.clone()).unwrap_or_default();
                    v.edit.renaming = Some(id);
                    v.edit.rename_fresh = true;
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
        let cards = w.pages.iter().enumerate().map(|(i, p)| {
            let kind = PageKind::parse(&p.kind);
            let is_home = i == home;
            let label = match kind {
                PageKind::Grid => format!("Icon grid · {}", p.cells.len()),
                PageKind::Feed => "Feed".to_string(),
                PageKind::Recordings => "Recordings".to_string(),
                PageKind::Unknown(ref k) => format!("{k} (newer Tang)"),
            };
            let (pid_x, pid_h, pid_l, pid_r) = (p.id.clone(), p.id.clone(), p.id.clone(), p.id.clone());
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    self.card_drag_style(i, div()
                        .id(("page-card", i))
                        .child(card_probe(self.edit.cards.clone(), i)))
                        .children(self.a11y.mark(format!("page-card/{i}"), ax::Role::View, ax::page_card(i + 1, n, &label, is_home), 0))
                        .relative()
                        .w(px(CARD_W))
                        .h(px(CARD_H))
                        .rounded(px(14.0))
                        .bg(c(t.surface()))
                        .when(!av.shows(&kind), |d| d.opacity(0.55))
                        .p_2()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(div().ty(Type::P).text_color(c(t.text())).child(label.clone()))
                        .when(!is_home, |d| {
                            d.child(
                                div()
                                    .id(("page-x", i))
                                    .children(self.a11y.mark(format!("page-x/{i}"), ax::Role::Button, ax::page_action(ax::PageAction::Remove, i + 1), ax::flag::CLICKABLE))
                                    // 48 dp hit in the card's corner, wholly inside the card so
                                    // the scroll area's clip can't shave it; the 28 dp disc sits
                                    // 4 dp in from the corner, where it always was.
                                    .absolute()
                                    .top_0()
                                    .right_0()
                                    .size(px(popup::ROW_HIT))
                                    .flex()
                                    .items_start()
                                    .justify_end()
                                    // Disc keeps its design spot (centre 18 dp from the corner).
                                    .pt_1()
                                    .pr_1()
                                    .child(
                                        div().size(px(28.0)).rounded(px(14.0)).bg(c(popup::muted(&t))).flex().items_center().justify_center()
                                            .text_color(c(t.text())).child("×"),
                                    )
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
                // 16 dp gaps: each pill's 48 dp hit reaches 8 dp past it on
                // both sides, so neighbouring hits meet at the midpoint.
                .child(
                    div()
                        .flex()
                        .gap_4()
                        .when(i > 0, |d| {
                            d.child(self.edit_btn_ax(SharedString::from(format!("pg-l-{i}")), "◀", ax::page_action(ax::PageAction::Left, i + 1), c(popup::muted(&t)), c(t.text())).on_click(cx.listener(move |v, _, _w, cx| {
                                let ws = v.current_ws();
                                let _ = v.layout.move_page(ws, &pid_l, i - 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        })
                        .child(
                            self.edit_btn_ax(
                                SharedString::from(format!("pg-h-{i}")),
                                if is_home { "⌂ home" } else { "⌂" },
                                if is_home { ax::page_card(i + 1, n, &label, true) } else { ax::page_action(ax::PageAction::Home, i + 1) },
                                if is_home { c(t.accent()) } else { c(popup::muted(&t)) },
                                if is_home { c(t.bg()) } else { c(t.text()) },
                            )
                                .on_click(cx.listener(move |v, _, _w, cx| {
                                    let ws = v.current_ws();
                                    let _ = v.layout.set_home_page(ws, &pid_h);
                                    v.layout_dirty = true;
                                    cx.notify();
                                })),
                        )
                        .when(i + 1 < n, |d| {
                            d.child(self.edit_btn_ax(SharedString::from(format!("pg-r-{i}")), "▶", ax::page_action(ax::PageAction::Right, i + 1), c(popup::muted(&t)), c(t.text())).on_click(cx.listener(move |v, _, _w, cx| {
                                let ws = v.current_ws();
                                let _ = v.layout.move_page(ws, &pid_r, i + 1);
                                v.layout_dirty = true;
                                cx.notify();
                            })))
                        }),
                )
                .into_any_element()
        });
        let plus = div()
            .id("page-add")
            .relative()
            .children(self.a11y.mark("page-add", ax::Role::Button, ax::ADD_PAGE, ax::flag::CLICKABLE))
            .w(px(CARD_W))
            .h(px(CARD_H))
            .rounded(px(14.0))
            .border_2()
            .border_dashed()
            .border_color(c(t.text_dim()))
            .flex()
            .items_center()
            .justify_center()
            .ty(Type::H2)
            .text_color(c(t.text_dim()))
            .child("+")
            .on_click(cx.listener(|v, _, _w, cx| {
                v.edit.add_page = true;
                cx.notify();
            }))
            .into_any_element();
        div().flex().flex_wrap().gap_3().justify_center().children(cards).child(plus).into_any_element()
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
            .children(self.a11y.mark(format!("cover/{id}"), ax::Role::Pane, title.to_string(), ax::flag::DISMISSABLE))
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
                    .child(div().ty(Type::H3).text_color(c(t.text())).child(title.to_string()))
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
                .relative()
                .children(self.a11y.mark(format!("add-{}", k.as_str()), ax::Role::Button, format!("{label}, {}", if enabled { desc } else { why.unwrap_or(desc) }), ax::flag::CLICKABLE | if enabled { 0 } else { ax::flag::DISABLED }))
                .p_3()
                .rounded(px(12.0))
                .bg(c(popup::muted(&t)))
                .when(!enabled, |d| d.opacity(0.55))
                .flex()
                .flex_col()
                .child(div().text_color(c(t.text())).child(label))
                .child(div().ty(Type::P).text_color(c(t.text_dim())).child(if enabled { desc } else { why.unwrap_or(desc) }))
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
        let mut rows: Vec<AnyElement> = vec![div().ty(Type::P).text_color(c(t.text_dim())).child("Colours, wallpaper and icons together").into_any_element()];
        if target.is_none() {
            // System wallpaper: home screen, lock screen or both
            // (WallpaperManager FLAG_SYSTEM = 1, FLAG_LOCK = 2).
            for (id, label, which) in [
                ("pick-syswall-home", "Hang it on home", 1),
                ("pick-syswall-lock", "Hang it on the lock screen", 2),
                ("pick-syswall-both", "Hang it on home + lock", 3),
            ] {
                rows.push(
                    self.edit_item_ax(id, label, ax::set_wallpaper(which as u32))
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
                    .when(current == "default", |d| d.border_2().border_color(c(t.accent())))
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
                    .relative()
                    .children(self.a11y.mark(format!("pick/{k}"), ax::Role::Button, format!("{} theme", b.name), ax::flag::CLICKABLE | if on { ax::flag::SELECTED } else { 0 }))
                    .p_2()
                    .rounded(px(14.0))
                    .bg(c(popup::muted(&t)))
                    .when(on, |d| d.border_2().border_color(c(t.accent())))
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
                            .child(div().ty(Type::P).text_color(c(t.text_dim())).child(b.subtitle()))
                            .child(div().flex().gap_2().items_center().child(swatches(b, self.state.bundle_bg.get(&b.id).copied().unwrap_or(0) as usize, &t)).child(tang_ui::tag(&t, b.icons.label().to_string()))),
                    )
                    .when(b.can_cycle() && on, |d| {
                        // Next background of this bundle (like Omarchy's cycling).
                        d.child(self.edit_item(SharedString::from(format!("pick-next-{k}")), "Next background").on_click(cx.listener(move |v, _, _w, cx| {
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
                self.edit_item_ax("pick-import", ax::IMPORT_THEME, ax::IMPORT_THEME)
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
        return div().ty(Type::Details).text_color(c(t.text_dim())).child(if b.backdrop == Backdrop::System { "auto" } else { "" }).into_any_element();
    };
    let g = launcher_theme::output_gamut();
    div()
        .flex()
        .gap_1()
        .children([th.accent(), th.palette.blue.to_rgb_in(g), th.palette.muted.to_rgb_in(g), th.highlight()].map(|col| div().size(px(12.0)).rounded(px(6.0)).bg(c(col)).border_1().border_color(c(t.text_dim()))))
        .into_any_element()
}
