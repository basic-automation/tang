//! Phase 5: Tang-drawn widgets. The wordmark, the workspace switcher and At
//! a Glance are widgets like any other (Widgets picker, placed / moved /
//! resized / removed, any page of any workspace), but Tang draws them, so they
//! keep the exact look and the live theme cross-fade. They live in
//! `Layout.widgets` with a negative id and a `tang:` provider; there is no
//! AppWidgetHost view behind them.

use gpui::{canvas, div, prelude::*, px, AnyElement, Context, LongPressEvent, TouchPhase};
use launcher_android_bridge::actions;
use launcher_core::layout::{self as lay, HostedWidget};
use tang_ui::c;

use super::{wordmark, LauncherView, WidgetEdit};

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
    /// Tang ones have none (the glance stops watching when its last one goes).
    pub(super) fn widget_removed(&mut self, id: i32, provider: &str) {
        if id >= 0 {
            launcher_android_bridge::widgets::remove(id);
        }
        if provider == lay::TANG_GLANCE && !self.layout.widgets.iter().any(|w| w.provider == lay::TANG_GLANCE) {
            self.layout.home.glance = false;
            launcher_android_bridge::glance::watch(false);
            self.refresh_glance();
        }
    }

    /// Widgets picker "Tang" group → place a Tang widget on the shown page.
    pub(super) fn add_tang_widget(&mut self, provider: &str) {
        let Some(&(_, _, cols, rows, _, _)) = lay::TANG_WIDGETS.iter().find(|w| w.0 == provider) else { return };
        let id = self.layout.next_tang_id();
        self.place_new_widget(id, provider.to_string(), rows, cols);
        if provider == lay::TANG_GLANCE && !self.layout.home.glance {
            self.layout.home.glance = true;
            launcher_android_bridge::glance::watch(true);
            launcher_android_bridge::glance::request_calendar();
            self.refresh_glance();
        }
        self.buzz(actions::Haptic::Confirm);
        self.layout_dirty = true;
    }

    /// One-time: the built-in wordmark row and glance slot become Tang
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
        if self.layout.home.glance && !self.layout.widgets.iter().any(|w| w.provider == lay::TANG_GLANCE) {
            add.push((lay::TANG_GLANCE, 1));
        }
        for (k, (provider, rows)) in add.into_iter().enumerate() {
            let id = self.layout.next_tang_id();
            self.layout.widgets.insert(k, HostedWidget { id, provider: provider.into(), rows, min_rows: 1, at: None, cols: 0, page: page.clone(), ws: None });
            log::info!("migrated built-in {provider} → Tang widget {id}");
            self.layout_dirty = true;
        }
    }

    /// Tang widgets on screen this frame, drawn at their slots (window px).
    pub(super) fn tang_widget_views(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ids: Vec<i32> = self.widget_rects.iter().map(|(id, _)| *id).collect();
        ids.into_iter().filter_map(|id| self.tang_widget_view(id, cx)).collect()
    }

    /// One Tang widget at its slot (also redrawn above the menu scrim while
    /// its long-press menu is open).
    pub(super) fn tang_widget_view(&self, id: i32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.themes.active().clone();
        let &(_, r) = self.widget_rects.iter().find(|(w, _)| *w == id)?;
        {
            {
                let w = self.layout.widgets.iter().find(|w| w.id == id && w.is_tang())?;
                let content: AnyElement = match w.provider.as_str() {
                    lay::TANG_WORDMARK => wordmark(&t, r[3], &self.wordmark_label(), r[2] + 24.0),
                    lay::TANG_WORKSPACES => self.workspace_chips(r[2], cx),
                    lay::TANG_GLANCE => self.glance_view(&t, r[2], r[3], cx),
                    _ => div().into_any_element(),
                };
                let on = (self.widget_menu.is_some() && self.widget_target == Some(id)) || self.widget_edit.as_ref().is_some_and(|e| e.id == id);
                Some(
                    div()
                        .absolute()
                        .left(px(r[0]))
                        .top(px(r[1]))
                        .w(px(r[2]))
                        .h(px(r[3]))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .overflow_hidden()
                        .when(on, |d| d.rounded(px(20.0)).border_2().border_color(c(t.accent())))
                        .child(content)
                        .child(self.tang_widget_press(id, cx))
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
                        if v.edit_open() || v.menu_open() || v.drag.is_some() || v.drawer_open() || v.home_menu.is_some() || v.widget_menu.is_some() || v.rec.open {
                            return false;
                        }
                        v.widget_long_press(id);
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
