//! Phase 5 command palette in the home pill: `>` (ABC) or a leading `#`
//! (T9 pad) turns the pill into commands (tang_core::command). The first
//! row is highlighted (`muted` fill) and Enter runs it. The drawer pill never
//! runs commands.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, MouseUpEvent, SharedString};
use tang_core::command::{self, Action, Row};
use tang_core::layout as lay;
use tang_core::KeyboardMode;
use tang_ui::{c, Type, TypeExt};

use super::{popup, row_h, LauncherView};

impl LauncherView {
    /// Command text when the home pill is in palette mode.
    pub(super) fn palette_text(&self) -> Option<&str> {
        if self.drawer_open() {
            return None;
        }
        command::command_text(self.search.text(), self.kb_mode == KeyboardMode::T9)
    }

    pub(super) fn palette_rows(&self) -> Vec<Row> {
        let Some(text) = self.palette_text() else { return vec![] };
        let themes: Vec<String> = self.bundles.list.iter().map(|b| b.id.clone()).collect();
        let ws: Vec<(usize, String)> = self.layout.workspace_order().into_iter().map(|i| (i, self.layout.workspaces[i].name.clone())).collect();
        let w = self.geo_width();
        let ctx = command::Ctx {
            themes: &themes,
            workspaces: &ws,
            max_cols: lay::fit_columns(w),
            max_dock: lay::fit_dock_icons(w),
            search: &self.config.search,
        };
        command::rows(text, self.kb_mode == KeyboardMode::T9, &ctx)
    }

    /// Run a palette row. Returns whether the pill should close.
    pub(super) fn run_palette(&mut self, a: Action, cx: &mut Context<Self>) {
        let lead = if self.kb_mode == KeyboardMode::T9 { '#' } else { '>' };
        match a {
            Action::Complete(name) => {
                self.search.set_text(&format!("{lead}{name} "));
                return;
            }
            Action::Search(text) => {
                self.search.set_text(&text);
                return;
            }
            // Like the picker: the shown workspace's own look (Home's is the default).
            Action::Theme(id) => self.apply_preset(None, &id),
            Action::ThemeNext => {
                if !self.theme_next() {
                    self.pill.miss_seq += 1;
                    return;
                }
            }
            Action::Settings(i) => {
                let id = tang_core::settings_catalog().entries[i].id.clone();
                self.launch_setting(&id);
            }
            Action::Tang { section, query } => {
                self.open_settings(section);
                self.settings_query = super::text_input::single(&query, super::text_input::cap::SEARCH);
            }
            Action::Ws(i) => self.switch_workspace(i),
            Action::Dock(n) => {
                let rows = self.layout.ws_dock(self.current_ws()).rows;
                self.set_dock(n, rows, cx);
            }
            Action::Cols(n) => self.set_columns(n, cx),
        }
        log::info!("palette: ran {:?}", self.search.text());
        self.search.set_text("");
        self.blur_field();
    }

    /// Palette rows for the results card, best (first) row nearest the pill.
    pub(super) fn palette_view(&self, rows: &[Row], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.themes.active().clone();
        // C26 (P4): as T9 narrows the commands, rows FLIP to their new slot
        // (fixed height: slot = index), new rows grow in, dropped rows close.
        let key = |r: &Row| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            r.title.hash(&mut h);
            h.finish()
        };
        let keys: Vec<u64> = rows.iter().map(key).collect();
        let (shown, moving) = self.palette_flip.frame(&keys, std::time::Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if moving {
            self.icons_moving.set(true);
        }
        for (d, (k, _)) in shown.iter().enumerate() {
            // Best row nearest the pill: slot d sits d rows above it.
            self.palette_flip.record(k, [0.0, -(d as f32) * row_h(), 0.0, row_h()]);
        }
        let by_key: std::collections::HashMap<u64, usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        shown.iter()
            .rev()
            .map(|(hk, fx)| {
                let Some(&k) = by_key.get(hk).filter(|_| !fx.leaving) else {
                    return div().flex_none().h(px(row_h() * fx.grow)).into_any_element();
                };
                let r = &rows[k];
                let swatches = r.swatches.as_ref().and_then(|id| self.bundles.list.iter().find(|b| &b.id == id)).and_then(|b| b.theme_at(0).cloned());
                let action = r.action.clone();
                let spoken = if r.desc.is_empty() { r.title.clone() } else { format!("{}, {}", r.title, r.desc) };
                div()
                    .id(SharedString::from(format!("cmd-{k}")))
                    .relative()
                    .children(self.a11y.mark(format!("cmd/{k}"), tang_core::a11y::Role::Button, spoken, if r.action.is_some() { tang_core::a11y::flag::CLICKABLE } else { 0 }))
                    .flex_none()
                    .h(px(row_h()))
                    .px_3()
                    .mx_1()
                    .rounded(px(tang_ui::tokens::RADIUS_TILE))
                    .when(k == 0 && r.action.is_some(), |d| d.bg(c(popup::muted(&t))))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_none()
                            .ty(Type::H4)
                            .text_color(c(if r.action.is_some() { t.text() } else { t.text_dim() }))
                            .child(r.title.clone()),
                    )
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().ty(Type::P).text_color(c(t.text_dim())).child(r.desc.clone()))
                    .children(swatches.map(|th| {
                        let g = tang_theme::output_gamut();
                        div().flex_none().flex().gap_1().children(
                            [th.accent(), th.palette.blue.to_rgb_in(g), th.palette.muted.to_rgb_in(g), th.highlight()]
                                .map(|col| div().size(px(12.0)).rounded(px(6.0)).bg(c(col)).border_1().border_color(c(t.text_dim()))),
                        )
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |v, _: &MouseUpEvent, _w, cx| {
                        if let Some(a) = action.clone() {
                            v.run_palette(a, cx);
                            cx.notify();
                        }
                    }))
                    .when(!fx.is_rest(), |d| d.relative().left(px(fx.dx)).top(px(fx.dy)).opacity(fx.alpha).max_h(px(row_h() * fx.grow)))
                    .into_any_element()
            })
            .collect()
    }
}
