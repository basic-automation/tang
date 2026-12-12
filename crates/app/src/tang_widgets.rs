//! Phase 5: Tang-drawn widgets. The wordmark, the workspace switcher and At
//! the Lowdown are widgets like any other (Widgets picker, placed / moved /
//! resized / removed, any page of any workspace), but Tang draws them, so they
//! keep the exact look and the live theme cross-fade. They live in
//! `Layout.widgets` with a negative id and a `tang:` provider; there is no
//! AppWidgetHost view behind them.

use gpui::{canvas, div, prelude::*, px, AnyElement, Context, LongPressEvent, TouchPhase};
use tang_android_bridge::actions;
use tang_core::layout::{self as lay, HostedWidget};
use tang_ui::c;

use super::{LauncherView, WidgetEdit};

impl LauncherView {
    /// Long-press on a widget (Tang-drawn or an Android Frame): placed ones
    /// enter edit mode (move / resize / remove), stacked ones get the menu.
    pub(super) fn widget_long_press(&mut self, id: i32) {
        let placed = self.layout.widgets.iter().any(|w| w.id == id && w.at.is_some());
        if placed {
            self.buzz(actions::Haptic::LongPress);
            self.widget_edit = Some(WidgetEdit { id, pan: None, cand: None, done: None, last: std::time::Instant::now() });
        } else if let Some((_, r)) = self.widget_rects.iter().find(|(w, _)| *w == id) {
            self.buzz(actions::Haptic::LongPress);
            self.widget_menu = Some(gpui::point(px(r[0] + r[2] / 2.0), px(r[1] + r[3] / 2.0)));
            self.widget_target = Some(id);
        }
    }

    /// Remove a widget's host side: Android ones free their AppWidgetHost id;
    /// Tang ones have none (the lowdown stops watching when its last one goes).
    pub(super) fn widget_removed(&mut self, id: i32, provider: &str) {
        if id >= 0 {
            tang_android_bridge::widgets::remove(id);
        }
        if provider == lay::TANG_LOWDOWN && !self.layout.widgets.iter().any(|w| w.provider == lay::TANG_LOWDOWN) {
            self.layout.home.lowdown = false;
            tang_android_bridge::lowdown::watch(false);
            self.refresh_lowdown();
        }
    }

    /// Widgets picker "Tang" group → place a Tang widget on the shown page.
    pub(super) fn add_tang_widget(&mut self, provider: &str) {
        let Some(sp) = lay::tang_spans(provider, self.geo.cols.max(1)) else { return };
        let id = self.layout.next_tang_id();
        if !self.place_new_widget(id, provider.to_string(), sp) {
            return;
        }
        self.tang_widget_added(provider);
        self.buzz(actions::Haptic::Confirm);
        self.layout_dirty = true;
    }

    /// A Tang widget landed (tap-add or drop): the lowdown starts watching.
    pub(super) fn tang_widget_added(&mut self, provider: &str) {
        if provider == lay::TANG_LOWDOWN && !self.layout.home.lowdown {
            self.layout.home.lowdown = true;
            tang_android_bridge::lowdown::watch(true);
            tang_android_bridge::lowdown::request_calendar();
            self.refresh_lowdown();
        }
    }

    /// One-time: the built-in wordmark row and lowdown slot become Tang
    /// widgets in the same spots (top region of the default workspace).
    pub(super) fn migrate_tang_widgets(&mut self) {
        if self.layout.read_only {
            return;
        }
        let ws = self.layout.default_workspace();
        let page = self.layout.workspaces.get(ws).and_then(|w| w.home_grid().map(|i| w.pages[i].id.clone())).unwrap_or_else(|| "home".into());
        let mut add = Vec::new();
        let rows = self.layout.home.wordmark_rows;
        if rows > 0 {
            add.push((lay::TANG_WORDMARK, rows));
            self.layout.home.wordmark_rows = 0;
        }
        if self.layout.home.lowdown && !self.layout.widgets.iter().any(|w| w.provider == lay::TANG_LOWDOWN) {
            add.push((lay::TANG_LOWDOWN, 1));
        }
        for (k, (provider, rows)) in add.into_iter().enumerate() {
            let id = self.layout.next_tang_id();
            self.layout.widgets.insert(k, HostedWidget { id, provider: provider.into(), rows, min_rows: 1, at: None, cols: 0, page: page.clone(), ws: None, min_cols: 0, max_cols: 0, max_rows: 0 });
            log::info!("migrated built-in {provider} → Tang widget {id}");
            self.layout_dirty = true;
        }
    }

    /// Tang widgets on screen this frame, drawn at their slots (window px).
    /// C21 (P4 grid + GROW): a new widget fades and rises in, a resized or
    /// moved one springs its rect (GROW), a removed one fades out in place.
    pub(super) fn tang_widget_views(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = std::time::Instant::now();
        let (k, rm) = (self.motion_k_raw(), tang_ui::pill::reduce_motion());
        let scope = (self.current_ws(), self.layout.grid_page_id(self.current_ws()));
        let live: Vec<(i32, String, [f32; 4])> = self
            .widget_rects
            .iter()
            .filter_map(|(id, r)| self.layout.widgets.iter().find(|w| w.id == *id && w.is_tang()).map(|w| (*id, w.provider.clone(), *r)))
            .collect();
        let shown = self.tang_rects.borrow_mut().frame(&scope, &live, now, k, rm);
        if shown.iter().any(|s| s.moving) {
            self.icons_moving.set(true);
        }
        shown.into_iter().filter_map(|s| self.tang_widget_at(s.id, &s.provider, s.rect, s.alpha, s.dy, s.leaving, cx)).collect()
    }

    /// Placed widgets of the neighbouring grid pages, `tang` or app ones, at
    /// their slot one page-width away (no swipe offset: app widget frames get
    /// it from WidgetHost's translation, Tang ones add it themselves).
    pub(super) fn neighbour_widget_rects(&self, vw: f32, tang: bool) -> Vec<(i32, String, [f32; 4])> {
        use tang_core::pager::{PageKind, Swipe};
        let ws = self.current_ws();
        let g = self.geo;
        let rows = self.home_dims.1;
        let full_top = g.dock_top - rows as f32 * g.cell_h;
        let mut out = vec![];
        for (s, sign) in [(Swipe::Left, 1.0f32), (Swipe::Right, -1.0)] {
            let Some((pid, kind)) = self.page_neighbour(s) else { continue };
            if kind != PageKind::Grid {
                continue;
            }
            let x = vw * self.page_dir() * sign;
            for w in self.layout.widgets.iter().filter(|w| w.is_tang() == tang && w.at.is_some() && self.layout.widget_on(w, ws, &pid)) {
                let at = w.at.unwrap();
                let (sw, sh) = w.span(g.cols);
                if at.row + sh > rows {
                    continue;
                }
                out.push((w.id, w.provider.clone(), [g.x0 + at.col as f32 * g.cell_w + x, full_top + at.row as f32 * g.cell_h, sw as f32 * g.cell_w, sh as f32 * g.cell_h]));
            }
        }
        out
    }

    /// Tang widgets of the neighbouring grid pages during a page swipe, each
    /// shifted by its page's offset, so they slide in with that page's icons
    /// and app widgets instead of popping in when the swipe commits.
    pub(super) fn tang_widget_neighbours(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let off = self.page_offset_px(vw);
        if off == 0.0 {
            return vec![];
        }
        self.neighbour_widget_rects(vw, true)
            .into_iter()
            .filter_map(|(id, provider, r)| self.tang_widget_at(id, &provider, [r[0] + off, r[1], r[2], r[3]], 1.0, 0.0, false, cx))
            .collect()
    }

    /// One Tang widget at its slot (also redrawn above the menu scrim while
    /// its long-press menu is open).
    pub(super) fn tang_widget_view(&self, id: i32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let &(_, r) = self.widget_rects.iter().find(|(w, _)| *w == id)?;
        let w = self.layout.widgets.iter().find(|w| w.id == id && w.is_tang())?;
        self.tang_widget_at(id, &w.provider.clone(), r, 1.0, 0.0, false, cx)
    }

    fn tang_widget_at(&self, id: i32, provider: &str, r: [f32; 4], alpha: f32, dy: f32, leaving: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.themes.active().clone();
        // Lifted (moving to a new spot): its old slot fades back to a trace.
        let lifted = self.wdrag.as_ref().is_some_and(|d| d.lifted && d.kind == super::widget_drag::WKind::Existing(id));
        let alpha = alpha * (1.0 - 0.75 * self.tog(161, id as u64, lifted));
        {
            {
                let content: AnyElement = match provider {
                    lay::TANG_WORDMARK => super::wordmark_ex(&t, r[3], &self.wordmark_label(), r[2], self.wordmark_field_el(cx), true),
                    lay::TANG_WORKSPACES => self.workspace_chips(r[2], cx),
                    lay::TANG_LOWDOWN => self.lowdown_view(&t, r[2], r[3], cx),
                    _ => div().into_any_element(),
                };
                // C22: the selection ring fades with the widget menu's presence.
                let ring = if self.widget_edit.as_ref().is_some_and(|e| e.id == id) {
                    1.0
                } else if self.widget_target == Some(id) && self.fx.widget_menu.mounted() {
                    self.fx.widget_menu.progress(&self.fx.a).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let on = ring > 0.0;
                Some(
                    div()
                        .absolute()
                        .left(px(r[0]))
                        .top(px(r[1] + dy))
                        .opacity(alpha)
                        .w(px(r[2]))
                        .h(px(r[3]))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .overflow_hidden()
                        .when(on, |d| d.rounded(px(20.0)).border_2().border_color(tang_ui::enter::fade(c(t.accent()), ring)))
                        .child(content)
                        .child(if leaving { div().absolute().inset_0().occlude().into_any_element() } else { self.tang_widget_press(id, cx) })
                        .into_any_element(),
                )
            }
        }
    }

    /// Long-press over a Tang widget behaves like the Java Frame's long-press.
    fn tang_widget_press(&self, id: i32, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !bounds.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let took = entity.update(cx, |v, cx| {
                        // Second long-press on the widget already in edit: lift it.
                        if v.widget_edit.as_ref().is_some_and(|ed| ed.id == id) && v.wdrag.is_none() && v.widget_picker.is_none() {
                            v.arm_widget_lift(id, e.position);
                            cx.notify();
                            return true;
                        }
                        if v.widget_edit.is_some() || v.wdrag.is_some() || v.widget_picker.is_some() || v.edit_open() || v.menu_open() || v.drag.is_some() || v.drawer_open() || v.home_menu.is_some() || v.widget_menu.is_some() || v.rec.open {
                            return false;
                        }
                        v.widget_long_press(id);
                        // Held on: past the touch slop it lifts and moves like any widget.
                        if v.widget_edit.is_some() {
                            v.arm_widget_lift(id, e.position);
                        }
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
}

/// C21: displayed rects of the Tang widgets (closed form, `&self`-friendly).
#[derive(Default)]
pub(super) struct TangRects {
    scope: Option<(usize, String)>,
    rows: Vec<TangRect>,
}

struct TangRect {
    id: i32,
    provider: String,
    from: [f32; 4],
    to: [f32; 4],
    at: Option<std::time::Instant>,
    enter_at: Option<std::time::Instant>,
    leave_at: Option<std::time::Instant>,
}

pub(super) struct ShownWidget {
    pub id: i32,
    pub provider: String,
    pub rect: [f32; 4],
    pub alpha: f32,
    pub dy: f32,
    pub leaving: bool,
    pub moving: bool,
}

impl TangRects {
    pub fn frame(&mut self, scope: &(usize, String), live: &[(i32, String, [f32; 4])], now: std::time::Instant, k: f32, rm: bool) -> Vec<ShownWidget> {
        use tang_motion::{sampled, tokens};
        let k = k.max(tang_motion::env::MIN_TIME_SCALE);
        let el = |t: std::time::Instant| now.saturating_duration_since(t).as_secs_f32();
        if self.scope.as_ref() != Some(scope) {
            // Another page / workspace: no motion.
            self.scope = Some(scope.clone());
            self.rows = live.iter().map(|(id, p, r)| TangRect { id: *id, provider: p.clone(), from: *r, to: *r, at: None, enter_at: None, leave_at: None }).collect();
        }
        let grow = |row: &TangRect| -> ([f32; 4], bool) {
            let Some(at) = row.at else { return (row.to, false) };
            let (e, mv) = if rm { ((el(at) / k / 0.12).min(1.0), el(at) / k < 0.12) } else { sampled::since(tokens::GROW, el(at), k) };
            let l = |a: f32, b: f32| a + (b - a) * e;
            ([l(row.from[0], row.to[0]), l(row.from[1], row.to[1]), l(row.from[2], row.to[2]), l(row.from[3], row.to[3])], mv)
        };
        for row in self.rows.iter_mut() {
            if !live.iter().any(|(id, _, _)| *id == row.id) && row.leave_at.is_none() {
                row.leave_at = Some(now);
            }
        }
        for (id, p, r) in live {
            match self.rows.iter().position(|row| row.id == *id) {
                Some(i) => {
                    let cur = grow(&self.rows[i]).0;
                    let row = &mut self.rows[i];
                    if row.leave_at.take().is_some() {
                        row.enter_at = Some(now);
                    }
                    row.provider = p.clone();
                    if row.to != *r {
                        row.from = cur;
                        row.to = *r;
                        row.at = Some(now);
                    }
                }
                None => self.rows.push(TangRect { id: *id, provider: p.clone(), from: *r, to: *r, at: None, enter_at: Some(now), leave_at: None }),
            }
        }
        let mut out = Vec::with_capacity(self.rows.len());
        self.rows.retain(|row| {
            let (rect, mut moving) = grow(row);
            let (mut alpha, mut dy, mut leaving) = (1.0, 0.0, false);
            if let Some(t) = row.leave_at {
                leaving = true;
                let (c, mv) = if rm { ((el(t) / k / 0.08).min(1.0), el(t) / k < 0.08) } else { sampled::since(tokens::CLOSE.faster(0.5), el(t), k) };
                alpha = 1.0 - c.clamp(0.0, 1.0);
                dy = if rm { 0.0 } else { -8.0 * c };
                if !mv {
                    return false;
                }
                moving = true;
            } else if let Some(t) = row.enter_at {
                let (a, mv) = if rm { ((el(t) / k / 0.12).min(1.0), el(t) / k < 0.12) } else { sampled::since(tokens::FADE, el(t), k) };
                alpha = a.clamp(0.0, 1.0);
                dy = if rm { 0.0 } else { 8.0 * (1.0 - a) };
                moving |= mv;
            }
            out.push(ShownWidget { id: row.id, provider: row.provider.clone(), rect, alpha, dy, leaving, moving });
            true
        });
        for row in self.rows.iter_mut() {
            if row.at.is_some_and(|t| el(t) / k > 1.0) {
                row.at = None;
                row.from = row.to;
            }
            if row.enter_at.is_some_and(|t| el(t) / k > 1.0) {
                row.enter_at = None;
            }
        }
        out
    }
}
