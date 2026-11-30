//! Config export / import (Phase 8). Export shares one TOML file
//! ([`launcher_core::backup`]); import picks one through SAF, validates it,
//! shows what would change and applies only on "Hang it on".
use super::*;
use launcher_android_bridge::feed as br;
use launcher_core::backup::{self, Backup};

/// Import sheet: the parsed file and its diff against what's here now
/// (or the error that stopped it).
#[derive(Clone)]
pub(crate) struct ImportSheet {
    pub incoming: Option<Backup>,
    pub lines: Vec<String>,
    pub error: Option<String>,
}

const PICK_TAG: &str = "tang-config";

fn feed_file(files: &std::path::Path) -> std::path::PathBuf {
    br::dir(files).join(tang_feed::engine::SUBS_FILE)
}

impl LauncherView {
    fn files(&self) -> std::path::PathBuf {
        self.paths.config.parent().map(|p| p.to_path_buf()).unwrap_or_default()
    }

    /// Everything the export carries, read from disk as it is now.
    pub(super) fn backup_current(&self) -> Backup {
        let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_default();
        let mut themes = std::collections::BTreeMap::new();
        for e in std::fs::read_dir(&self.paths.themes).into_iter().flatten().flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            if id == launcher_theme::bundle::WALLPAPER || id.starts_with('.') {
                continue;
            }
            if let Ok(src) = std::fs::read_to_string(e.path().join("colors.toml")) {
                themes.insert(id, src);
            }
        }
        let workspace_themes = self
            .layout
            .workspaces
            .iter()
            .filter_map(|w| self.look_at(&launcher_core::look::ws_key(&w.id)).preset.map(|p| (w.name.clone(), p.id)))
            .collect();
        Backup { version: backup::VERSION, config: read(&self.paths.config), feeds: read(&feed_file(&self.files())), workspace_themes, themes }
    }

    pub(super) fn config_export(&self) {
        let text = self.backup_current().to_toml();
        // Desktop: also leave a copy next to config.toml to inspect.
        #[cfg(not(target_os = "android"))]
        let _ = std::fs::write(self.files().join(backup::FILE_NAME), &text);
        log::info!("config export: {} bytes", text.len());
        if !br::share_text(backup::FILE_NAME, &text) {
            actions::toast("Couldn't sling that thang. Dang.");
        }
    }

    pub(super) fn config_import_pick(&mut self) {
        // Desktop has no SAF: import the file Export left next to config.toml.
        #[cfg(not(target_os = "android"))]
        {
            let text = std::fs::read_to_string(self.files().join(backup::FILE_NAME)).unwrap_or_default();
            self.config_import_text(&text);
            return;
        }
        #[allow(unreachable_code)]
        {
            self.config_picking = true;
            br::pick_document(PICK_TAG);
        }
    }

    /// Called every frame while a pick is out.
    pub(super) fn config_poll_pick(&mut self) {
        if !self.config_picking {
            return;
        }
        if let Some((tag, text)) = br::take_document() {
            self.config_picking = false;
            if tag == PICK_TAG {
                self.config_import_text(&text);
            }
        }
    }

    /// Validate `text` and open the sheet with its diff (or the error).
    pub(super) fn config_import_text(&mut self, text: &str) {
        let check = |s: &str| tang_feed::model::Subscriptions::from_toml(s).map(|_| ()).map_err(|e| e.message().to_string());
        self.config_import = Some(match Backup::parse(text, check) {
            Ok(b) => {
                let lines = backup::diff(&self.backup_current(), &b);
                ImportSheet { incoming: Some(b), lines, error: None }
            }
            Err(e) => ImportSheet { incoming: None, lines: vec![], error: Some(e.to_string()) },
        });
    }

    fn config_import_apply(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.config_import.take().and_then(|s| s.incoming) else { return };
        let files = self.files();
        if let Err(e) = std::fs::write(&self.paths.config, &b.config) {
            log::error!("import config.toml: {e}");
        }
        // config.toml hot-reloads on its mtime.
        let feeds = feed_file(&files);
        if b.feeds.trim().is_empty() {
            let _ = std::fs::remove_file(&feeds);
        } else {
            let _ = std::fs::create_dir_all(feeds.parent().unwrap());
            let _ = std::fs::write(&feeds, &b.feeds);
        }
        self.feed_reopen();
        for (id, src) in &b.themes {
            let d = self.paths.themes.join(id);
            if std::fs::create_dir_all(&d).is_ok() {
                let _ = std::fs::write(d.join("colors.toml"), src);
            }
        }
        if !b.themes.is_empty() {
            self.bundles = bundle_view::Bundles { wall: std::mem::take(&mut self.bundles.wall), ..bundle_view::Bundles::load(&self.paths.themes, &self.paths.cache) };
        }
        let ws: Vec<(String, String)> = self.layout.workspaces.iter().map(|w| (w.name.clone(), w.id.clone())).collect();
        for (name, theme) in &b.workspace_themes {
            if let Some((_, id)) = ws.iter().find(|(n, _)| n == name) {
                self.apply_preset(Some(id), theme);
            }
        }
        log::info!("config import applied");
        actions::toast("Settings hung on. Bang!");
        cx.notify();
    }

    pub(super) fn config_import_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(s) = self.config_import.as_ref() else { return vec![] };
        let t = self.themes.active().clone();
        let w = (vw - 32.0).min(480.0);
        let title = if s.error.is_some() { "That file's a dud, dang" } else if s.lines.is_empty() { "Same old thang, nothin' to change" } else { "Hang these on?" };
        let mut list = div().id("cfg-import-list").max_h(px(360.0)).overflow_y_scroll().flex().flex_col();
        if let Some(e) = &s.error {
            list = list.child(div().px_4().py_2().ty(Type::P).text_color(c(t.text())).child(e.clone()));
        }
        for (i, l) in s.lines.iter().enumerate() {
            list = list.child(div().id(("cfg-line", i)).px_4().py_1().ty(Type::Details).text_color(c(t.text())).child(l.clone()));
        }
        let can_apply = s.incoming.is_some() && !s.lines.is_empty();
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div().id(id).relative().children(self.a11y.mark(id, launcher_core::a11y::Role::Button, label, launcher_core::a11y::flag::CLICKABLE)).min_h(px(48.0)).px_4().flex().items_center().justify_center().rounded(px(24.0))
                .when(primary, |d| d.bg(c(t.accent())).text_color(c(t.bg())))
                .when(!primary, |d| d.text_color(c(t.text())))
                .child(label)
        };
        vec![
            div().id("cfg-import-scrim").absolute().inset_0().occlude().bg(ca(t.bg(), 0x8c))
                .children(self.a11y.mark(format!("{}cfg-import", crate::a11y::COVER), launcher_core::a11y::Role::Button, launcher_core::a11y::CLOSE_SHEET, launcher_core::a11y::flag::DISMISSABLE))
                .on_click(cx.listener(|v, _, _w, cx| {
                    v.config_import = None;
                    cx.notify();
                }))
                .into_any_element(),
            tang_ui::card(&t)
                .id("cfg-import")
                .absolute()
                .left(px((vw - w) / 2.0))
                .top(px(96.0))
                .w(px(w))
                .py_4()
                .occlude()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().px_4().ty(Type::H2).text_color(c(t.text())).child(title))
                .child(list)
                .child(
                    div().px_4().flex().justify_end().gap_2()
                        .child(button("cfg-cancel", if can_apply { "Nah" } else { "OK" }, !can_apply).on_click(cx.listener(|v, _, _w, cx| {
                            v.config_import = None;
                            cx.notify();
                        })))
                        // motion: static (fixed for the sheet's life; the sheet animates as a whole)
                        .when(can_apply, |d| d.child(button("cfg-apply", "Hang it on", true).on_click(cx.listener(|v, _, _w, cx| v.config_import_apply(cx))))),
                )
                .into_any_element(),
        ]
    }
}
