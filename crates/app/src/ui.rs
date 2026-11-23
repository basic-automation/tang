//! The search screen: home stays clean; typing shows results growing upward
//! from the search box at the bottom (layout from crates/preview).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    div, img, prelude::*, px, rgb, rgba, App, Context, HighlightStyle, MouseButton, MouseDownEvent, MouseUpEvent,
    RenderImage, ScrollHandle, SharedString, StyledText, Window, WindowBackgroundAppearance, WindowOptions,
};
use launcher_android_bridge::events::{self, BridgeEvent};
use launcher_android_bridge::icons::{IconKey, IconStamp, IconWorker, Handle as IconHandle, IconRgba};
use launcher_android_bridge::{actions, apps as bridge_apps, build_apps, AppsCache, RawApp, RawMeta};
use launcher_core::{search, App as LApp, AppId, Config, Hit, State};
use launcher_theme::{Rgb, ThemeStore};

use crate::persist::{self, Paths};

/// Text from the soft keyboard, drained on the next render.
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

const ROW_H: f32 = 56.0;
/// Search box: fixed height so a row's position is known without measuring.
const SEARCH_H: f32 = 48.0;
/// Space under the search box (mb_4), above it (mt_2), and the results panel's py_1.
const SEARCH_MB: f32 = 16.0;
const SEARCH_MT: f32 = 8.0;
const PANEL_PY: f32 = 4.0;
const ICON: f32 = 40.0;
const LONG_PRESS: Duration = Duration::from_millis(450);
const STALE_LIST: Duration = Duration::from_secs(300);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn c(x: Rgb) -> gpui::Rgba {
    rgb(x.0)
}

fn ca(x: Rgb, alpha: u8) -> gpui::Rgba {
    rgba((x.0 << 8) | alpha as u32)
}

pub fn launch(cx: &mut App) {
    let opts = WindowOptions { window_background: WindowBackgroundAppearance::Transparent, ..Default::default() };
    if let Err(e) = cx.open_window(opts, |_w, cx| cx.new(LauncherView::new)) {
        log::error!("open_window: {e:#}");
    }
}

struct LauncherView {
    paths: Paths,
    config: Config,
    config_mtime: SystemTime,
    state: State,
    state_dirty: bool,
    themes: ThemeStore,
    state_writer: persist::Writer,
    cache_writer: persist::Writer,

    raw: Vec<RawApp>,
    meta: Vec<RawMeta>,
    apps: Vec<LApp>,
    by_id: HashMap<AppId, usize>,
    icons: HashMap<AppId, (IconStamp, Arc<RenderImage>)>,
    icon_px: u32,
    worker: IconHandle,

    query: String,
    /// Results scroller; snapped to the bottom (best hit) whenever the query changes.
    scroll: ScrollHandle,
    /// (query, available height, menu open) the scroller was last anchored for.
    scrolled_for: Option<(String, i32, bool)>,
    keyboard: bool,
    /// Physical px: top, bottom, left, right, ime.
    insets: [f32; 5],
    apps_dirty: bool,
    listed_at: Option<Instant>,
    listing: bool,
    press: Option<(AppId, Instant)>,
    menu: Option<AppId>,
    last_icon_query: Option<String>,
    /// Hash of the Monet ints + dark flag the wallpaper theme was made from.
    wallpaper_key: Option<u64>,
    /// Bumped per ThemeChanged; only the newest delayed re-check runs.
    theme_gen: u64,
}

impl LauncherView {
    fn new(cx: &mut Context<Self>) -> Self {
        let t0 = Instant::now();
        let paths = Paths::new();
        let config = persist::load_config(&paths);
        let state = persist::load_state(&paths);
        let mut themes = ThemeStore::new(Some(paths.themes.clone()));
        if !config.wants_wallpaper() {
            if let Err(e) = themes.set(&config.theme) {
                log::error!("theme {}: {e}", config.theme);
            }
        }
        let (worker, icon_rx) = IconWorker::spawn(paths.cache.clone());

        let mut this = Self {
            config_mtime: persist::mtime(&paths.config),
            paths,
            config,
            state,
            state_dirty: false,
            themes,
            state_writer: persist::Writer::default(),
            cache_writer: persist::Writer::default(),
            raw: vec![],
            meta: vec![],
            apps: vec![],
            by_id: HashMap::new(),
            icons: HashMap::new(),
            icon_px: 0,
            worker,
            query: String::new(),
            scroll: ScrollHandle::new(),
            scrolled_for: None,
            keyboard: false,
            insets: *events::INSETS.lock().unwrap(),
            apps_dirty: true,
            listed_at: None,
            listing: false,
            press: None,
            menu: None,
            last_icon_query: None,
            wallpaper_key: None,
            theme_gen: 0,
        };
        this.refresh_wallpaper();

        // Instant first frame from the last good listing.
        if let Some(cache) = AppsCache::load(&this.paths.apps_cache) {
            log::info!("apps.cache: {} apps, {} meta", cache.apps.len(), cache.meta.len());
            this.raw = cache.apps;
            this.meta = cache.meta;
            this.rebuild(false);
        }
        log::info!("launcher view ready in {:?}", t0.elapsed());

        // Loop A: bridge events (drained and merged).
        let rx = events::receiver();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut evs = vec![first];
                while let Ok(e) = rx.try_recv() {
                    evs.push(e);
                }
                let apps_changed = evs.contains(&BridgeEvent::AppsChanged);
                if apps_changed {
                    // Debounce bursts (install = removed + added + changed).
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    while let Ok(e) = rx.try_recv() {
                        evs.push(e);
                    }
                }
                let ok = this.update(cx, |v, cx| {
                    let mut seen_apps = false;
                    for e in evs {
                        if e == BridgeEvent::AppsChanged {
                            if seen_apps {
                                continue;
                            }
                            seen_apps = true;
                        }
                        v.on_event(e, cx);
                    }
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Loop B: decoded icons → GPU images.
        cx.spawn(async move |this, cx| {
            while let Ok((id, icon)) = icon_rx.recv().await {
                let mut batch = vec![(id, icon)];
                while let Ok(more) = icon_rx.try_recv() {
                    batch.push(more);
                }
                let ok = this.update(cx, |v, cx| {
                    for (id, icon) in batch {
                        let stamp = icon.stamp;
                        // Drop a late result for an icon that has since changed.
                        let current = v.by_id.get(&id).map(|&i| (v.raw[i].updated_ms, v.raw[i].flags));
                        if current.is_some_and(|c| c != stamp) {
                            continue;
                        }
                        if let Some(img) = to_render_image(icon) {
                            v.icons.insert(id, (stamp, img));
                        }
                    }
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        this.relist(cx);
        this
    }

    fn on_event(&mut self, e: BridgeEvent, cx: &mut Context<Self>) {
        match e {
            BridgeEvent::AppsChanged => {
                self.apps_dirty = true;
                self.relist(cx);
            }
            BridgeEvent::Home => {
                self.query.clear();
                self.menu = None;
                self.hide_keyboard();
            }
            BridgeEvent::Back => {
                if self.menu.take().is_none() && !self.query.is_empty() {
                    self.query.clear();
                }
            }
            BridgeEvent::ThemeChanged => {
                self.refresh_wallpaper();
                self.theme_gen += 1;
                let gen = self.theme_gen;
                // The Monet overlay can be applied a moment after the colours
                // callback; check once more shortly after (one-shot, not a poll).
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1500)).await;
                    let _ = this.update(cx, |v, cx| {
                        if v.theme_gen == gen && v.refresh_wallpaper() {
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            BridgeEvent::Resumed => {
                self.reload_config_if_changed();
                self.refresh_wallpaper();
                match self.themes.reload_if_changed() {
                    Ok(true) => log::info!("theme reloaded"),
                    Err(e) => log::error!("theme: {e}"),
                    Ok(false) => {}
                }
                let stale = self.listed_at.is_none_or(|t| t.elapsed() > STALE_LIST);
                if self.apps_dirty || stale {
                    self.relist(cx);
                }
            }
            BridgeEvent::Paused => {
                self.menu = None;
                if self.state_dirty {
                    self.save_state(cx);
                }
            }
            BridgeEvent::Insets(v) => self.insets = v,
            BridgeEvent::Recreated => {
                log::info!("activity recreated; GPUI app survived");
                self.insets = *events::INSETS.lock().unwrap();
                self.refresh_wallpaper();
            }
        }
    }

    fn reload_config_if_changed(&mut self) {
        let m = persist::mtime(&self.paths.config);
        if m == self.config_mtime {
            return;
        }
        self.config_mtime = m;
        match Config::load(&self.paths.config) {
            Ok(c) => {
                log::info!("config.toml reloaded");
                let theme_changed = c.theme != self.config.theme || c.palette_mode != self.config.palette_mode;
                if theme_changed && !c.wants_wallpaper() {
                    if let Err(e) = self.themes.set(&c.theme) {
                        log::error!("theme {}: {e}", c.theme);
                        // Don't leave a stale, no-longer-updating wallpaper theme up.
                        if self.themes.active().name == launcher_core::WALLPAPER_THEME {
                            let _ = self.themes.set(launcher_core::FALLBACK_THEME);
                        }
                    }
                }
                if theme_changed {
                    self.wallpaper_key = None;
                }
                self.config = c;
                self.refresh_wallpaper();
                self.rebuild(true);
            }
            Err(e) => log::error!("config.toml: {e} — keeping previous config"),
        }
    }

    /// If `theme = "wallpaper"`, read the system Monet palettes and night mode
    /// and regenerate the theme when they changed. Writes the result to
    /// `themes/wallpaper/colors.toml` for inspection. Returns true if the
    /// active theme changed.
    fn refresh_wallpaper(&mut self) -> bool {
        if !self.config.wants_wallpaper() {
            self.wallpaper_key = None;
            return false;
        }
        let argb = match launcher_android_bridge::theme::monet_argb() {
            Ok(v) => v,
            Err(e) => return self.wallpaper_fallback(&e),
        };
        let Some(monet) = tang_palette::MonetPalettes::from_argb(&argb) else {
            return self.wallpaper_fallback(&format!("expected {} colours, got {}", tang_palette::MONET_LEN, argb.len()));
        };
        let system_dark = launcher_android_bridge::theme::night_mode().unwrap_or_else(|e| {
            log::error!("nightMode: {e}");
            true
        });
        let dark = self.config.palette_mode.is_dark(system_dark);
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            argb.hash(&mut h);
            dark.hash(&mut h);
            h.finish()
        };
        if self.wallpaper_key == Some(key) {
            return false;
        }
        self.wallpaper_key = Some(key);
        let mode = if dark { launcher_theme::Mode::Dark } else { launcher_theme::Mode::Light };
        let t0 = Instant::now();
        let report = tang_palette::generate_report(&monet, mode);
        let theme = launcher_theme::Theme { name: launcher_core::WALLPAPER_THEME.into(), palette: report.palette };
        log::info!(
            "wallpaper palette generated in {:?}: mode={mode:?} (system dark={system_dark}, palette_mode={:?}) key={key:016x} \
             accent1_500=#{:06x} neutral1_900=#{:06x} -> bg={} surface={} text={} text_dim={} accent={} highlight={} ({} contrast fixes)",
            t0.elapsed(),
            self.config.palette_mode,
            monet.accent1.0[7] & 0xffffff,
            monet.neutral1.0[11] & 0xffffff,
            theme.bg(),
            theme.surface(),
            theme.text(),
            theme.text_dim(),
            theme.accent(),
            theme.highlight(),
            report.adjustments.len(),
        );
        let toml = tang_palette::to_toml(&theme.palette);
        let dir = self.paths.themes.join(launcher_core::WALLPAPER_THEME);
        let write = std::fs::create_dir_all(&dir).and_then(|_| {
            let tmp = dir.join("colors.toml.tmp");
            std::fs::write(&tmp, toml.as_bytes())?;
            std::fs::rename(&tmp, dir.join("colors.toml"))
        });
        if let Err(e) = write {
            log::error!("write themes/wallpaper/colors.toml: {e}");
        }
        self.themes.set_generated(theme);
        true
    }

    fn wallpaper_fallback(&mut self, why: &str) -> bool {
        self.wallpaper_key = None;
        if self.themes.active().name == launcher_core::FALLBACK_THEME {
            // Already showing the fallback: don't spam logcat on every resume.
            log::debug!("wallpaper theme unavailable ({why}); fallback already active");
            return false;
        }
        log::error!("wallpaper theme unavailable ({why}); using {}", launcher_core::FALLBACK_THEME);
        match self.themes.set(launcher_core::FALLBACK_THEME) {
            Ok(_) => true,
            Err(e) => {
                log::error!("fallback theme: {e}");
                false
            }
        }
    }

    /// Re-list apps and metadata on the background pool.
    fn relist(&mut self, cx: &mut Context<Self>) {
        if self.listing {
            self.apps_dirty = true;
            return;
        }
        self.listing = true;
        self.apps_dirty = false;
        let task = cx.background_executor().spawn(async {
            let t = Instant::now();
            let apps = bridge_apps::list_apps();
            let t_apps = t.elapsed();
            let meta = bridge_apps::metadata();
            log::info!("listing took {:?} (apps) + {:?} (metadata)", t_apps, t.elapsed() - t_apps);
            (apps, meta)
        });
        cx.spawn(async move |this, cx| {
            let (apps, meta) = task.await;
            let _ = this.update(cx, |v, cx| {
                v.listing = false;
                match apps {
                    Ok(apps) => {
                        v.raw = apps;
                        match meta {
                            Ok(m) => v.meta = m,
                            Err(e) => log::error!("metadata: {e}"),
                        }
                        v.listed_at = Some(Instant::now());
                        v.rebuild(true);
                        let cache = AppsCache { apps: v.raw.clone(), meta: v.meta.clone() };
                        let path = v.paths.apps_cache.clone();
                        let (w, gen) = (v.cache_writer.clone(), v.cache_writer.ticket());
                        cx.background_executor().spawn(async move { w.write(gen, "apps.cache", || cache.save(&path)) }).detach();
                    }
                    Err(e) => log::error!("listApps: {e}"),
                }
                if v.apps_dirty {
                    v.relist(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Rebuild searchable apps from raw data + config; evict stale icons.
    fn rebuild(&mut self, log_coverage: bool) {
        let (apps, cov) = build_apps(&self.raw, &self.meta, &self.config.search);
        if log_coverage {
            let total: usize = cov.values().sum();
            let per: Vec<String> = cov.iter().map(|(s, n)| format!("{s:?}={n}")).collect();
            log::info!("search coverage: {} apps, {} keywords: {}", apps.len(), total, per.join(" "));
        }
        self.by_id = apps.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect();
        // Keep an icon only while the app and what it was drawn from (update
        // time, quiet/work flags) are unchanged; stale ones are re-requested.
        let (by_id, raw) = (&self.by_id, &self.raw);
        self.icons.retain(|id, (stamp, _)| by_id.get(id).is_some_and(|&i| (raw[i].updated_ms, raw[i].flags) == *stamp));
        self.last_icon_query = None;
        // Usage is pruned only for real uninstalls, never for an app that is
        // just missing from this listing (locked profile, unmounted storage).
        let removed = events::take_removed();
        if !removed.is_empty() {
            let my = actions::my_serial();
            let before = self.state.clone();
            self.state.usage.retain(|id| {
                let serial = id.user_serial().unwrap_or(my);
                let gone = removed.iter().any(|(s, p)| *s == serial && p == id.package());
                !gone || by_id.contains_key(id)
            });
            if self.state != before {
                self.state_dirty = true;
            }
        }
        self.apps = apps;
        // Prefetch: most-used first.
        if self.icon_px > 0 {
            let now = now();
            let mut order: Vec<usize> = (0..self.raw.len()).collect();
            order.sort_by(|a, b| {
                let (sa, sb) = (self.state.usage.score(&self.apps[*a].id, now), self.state.usage.score(&self.apps[*b].id, now));
                sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
            });
            let keys: Vec<IconKey> = order.iter().take(30).map(|i| IconKey::new(&self.raw[*i], self.icon_px)).collect();
            self.worker.request(keys, false);
        }
    }

    fn hits(&self) -> Vec<Hit> {
        if self.query.trim().is_empty() {
            return vec![];
        }
        let mut h = search(&self.apps, &self.query, &self.state.usage, now(), &self.config.search);
        h.truncate(self.config.search.max_results);
        h
    }

    fn show_keyboard(&mut self) {
        self.keyboard = true;
        gpui_mobile::set_text_input_callback(Some(Box::new(|t: &str| PENDING.lock().unwrap().push(t.to_string()))));
        gpui_mobile::show_keyboard();
    }

    fn hide_keyboard(&mut self) {
        if self.keyboard {
            self.keyboard = false;
            gpui_mobile::hide_keyboard();
        }
    }

    fn save_state(&mut self, cx: &mut Context<Self>) {
        self.state_dirty = false;
        let state = self.state.clone();
        let path = self.paths.state.clone();
        let (w, gen) = (self.state_writer.clone(), self.state_writer.ticket());
        cx.background_executor().spawn(async move { w.write(gen, "state.toml", || state.save(&path)) }).detach();
    }

    /// Launch by id (never by a row index captured before a relist), with the
    /// row's centre `y_logical` as the animation source.
    fn launch_id(&mut self, id: &AppId, y_logical: f32, scale: f32, width: f32, cx: &mut Context<Self>) {
        let Some(&i) = self.by_id.get(id) else {
            log::info!("launch {}: no longer listed", id.0);
            return;
        };
        let raw = self.raw[i].clone();
        let top = ((y_logical - ROW_H / 2.0) * scale) as i32;
        let bounds = [0, top, (width * scale) as i32, top + (ROW_H * scale) as i32];
        if actions::launch(&raw, bounds) {
            log::info!("launch {}", id.0);
            self.state.usage.record(id, now());
            self.save_state(cx);
            self.query.clear();
            self.menu = None;
            self.hide_keyboard();
        } else {
            log::warn!("launch {} failed", id.0);
        }
    }

    /// Centre y (logical px) of the best hit's row, which sits directly above
    /// the search box (see `render`'s layout).
    fn first_row_y(&self, window: &Window) -> f32 {
        let vh: f32 = window.viewport_size().height.into();
        let bottom = self.bottom_inset(window.scale_factor());
        vh - bottom - SEARCH_MB - SEARCH_H - SEARCH_MT - PANEL_PY - ROW_H / 2.0
    }

    fn bottom_inset(&self, scale: f32) -> f32 {
        let [_, mut bottom, _, _, ime] = self.insets.map(|v| v / scale);
        if self.insets[0] == 0.0 && bottom == 0.0 {
            if let Some(w) = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()) {
                bottom = w.safe_area_insets_logical().bottom;
            }
        }
        bottom.max(ime)
    }

    fn drain_input(&mut self, window: &Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let width: f32 = window.viewport_size().width.into();
        let pending: Vec<String> = PENDING.lock().unwrap().drain(..).collect();
        for t in pending {
            match t.as_str() {
                "\x08" => {
                    self.query.pop();
                }
                "\n" => {
                    if let Some(h) = self.hits().first() {
                        let id = self.apps[h.index].id.clone();
                        let y = if self.menu.is_some() { self.first_row_y(window) - ROW_H } else { self.first_row_y(window) };
                        self.launch_id(&id, y, scale, width, cx);
                    }
                }
                s => {
                    self.query.push_str(s);
                    self.menu = None;
                }
            }
        }
    }

    fn request_visible_icons(&mut self, hits: &[Hit]) {
        if self.icon_px == 0 || self.last_icon_query.as_deref() == Some(self.query.as_str()) {
            return;
        }
        self.last_icon_query = Some(self.query.clone());
        let keys: Vec<IconKey> = hits
            .iter()
            .filter(|h| !self.icons.contains_key(&self.apps[h.index].id))
            .map(|h| IconKey::new(&self.raw[h.index], self.icon_px))
            .collect();
        if !keys.is_empty() {
            self.worker.request(keys, true);
        }
    }

    fn row(&self, hit: &Hit, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let i = hit.index;
        let app = &self.apps[i];
        let label: SharedString = app.label.clone().into();
        let highlights = label
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| hit.indices.contains(&(*ci as u32)))
            .map(|(_, (b, ch))| (b..b + ch.len_utf8(), HighlightStyle { color: Some(c(t.highlight()).into()), ..Default::default() }))
            .collect::<Vec<_>>();
        let icon = match self.icons.get(&app.id) {
            Some((_, image)) => div().size(px(ICON)).child(img(image.clone()).size(px(ICON))).into_any_element(),
            None => div()
                .size(px(ICON))
                .rounded(px(12.))
                .bg(c(t.accent()))
                .flex()
                .items_center()
                .justify_center()
                .text_color(c(t.bg()))
                .child(app.label.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default())
                .into_any_element(),
        };
        div()
            .id(("row", i))
            .h(px(ROW_H))
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .child(icon)
            .child(div().text_color(c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            .children(app.work.then(|| div().text_xs().text_color(c(t.accent())).child("work")))
            .children(
                hit.reason
                    .as_ref()
                    .filter(|k| self.config.search.shows_reason(k))
                    .map(|k| div().text_sm().text_color(c(t.text_dim())).child(format!("· {}", k.text))),
            )
            .on_mouse_down(MouseButton::Left, cx.listener({
                let id = app.id.clone();
                move |v, _: &MouseDownEvent, _w, _cx| {
                    v.press = Some((id.clone(), Instant::now()));
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener({
                let id = app.id.clone();
                move |v, e: &MouseUpEvent, w, cx| {
                    let Some((pid, at)) = v.press.take() else { return };
                    if pid != id {
                        return;
                    }
                    if at.elapsed() >= LONG_PRESS {
                        v.menu = Some(id.clone());
                    } else {
                        let scale = w.scale_factor();
                        let width: f32 = w.viewport_size().width.into();
                        v.launch_id(&id, e.position.y.into(), scale, width, cx);
                    }
                    cx.notify();
                }
            }))
    }

    fn menu_view(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let label = self.apps[i].label.clone();
        let id = self.apps[i].id.clone();
        let id2 = id.clone();
        let item = |id: &'static str, text: &'static str| {
            div().id(id).px_4().py_3().rounded(px(12.)).bg(c(t.surface())).text_color(c(t.text())).child(text)
        };
        div()
            .mx_4()
            .mb_2()
            .p_2()
            .rounded(px(16.))
            .bg(ca(t.bg(), 0xee))
            .flex()
            .flex_col()
            .gap_2()
            .child(div().px_2().text_sm().text_color(c(t.text_dim())).child(label))
            .child(item("info", "App info").on_click(cx.listener(move |v, _, _, cx| {
                if let Some(r) = v.by_id.get(&id).map(|&i| &v.raw[i]) {
                    actions::app_info(r);
                }
                v.menu = None;
                cx.notify();
            })))
            .child(item("uninstall", "Uninstall").on_click(cx.listener(move |v, _, _, cx| {
                if let Some(r) = v.by_id.get(&id2).map(|&i| &v.raw[i]) {
                    actions::uninstall(r);
                }
                v.menu = None;
                cx.notify();
            })))
            .child(item("cancel", "Cancel").on_click(cx.listener(|v, _, _, cx| {
                v.menu = None;
                cx.notify();
            })))
    }
}

fn to_render_image(icon: IconRgba) -> Option<Arc<RenderImage>> {
    let buf = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(icon.w, icon.h, icon.bgra)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])))
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        if self.icon_px == 0 {
            self.icon_px = (ICON * scale).round() as u32;
            self.rebuild(false);
        }
        self.drain_input(window, cx);
        let hits = self.hits();
        self.request_visible_icons(&hits);

        let t = self.themes.active().clone();
        // Insets: Java's listener, else gpui-mobile's view of the window.
        let [mut top, bottom, left, right, _] = self.insets.map(|v| v / scale);
        if top == 0.0 && bottom == 0.0 {
            if let Some(w) = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()) {
                top = w.safe_area_insets_logical().top;
            }
        }
        let bottom = self.bottom_inset(scale);
        let shown = if self.query.is_empty() { "Search apps…".to_string() } else { format!("{}▏", self.query) };
        let menu = self.menu.as_ref().and_then(|id| self.by_id.get(id).copied());

        // Results live strictly in [top inset, search box): min_h_0 lets the
        // flex item shrink below its content, and overflow scrolls (touch drags
        // arrive as scroll-wheel events with momentum) instead of running under
        // the status bar. When everything fits, rows hug the search box.
        let vh: f32 = window.viewport_size().height.into();
        // Re-anchor on the best hit whenever the query or the results area
        // changes (keyboard, rotation, menu), not only on a new query.
        let avail = vh - top - bottom - SEARCH_MB - SEARCH_H - SEARCH_MT;
        let anchor = (self.query.clone(), avail.round() as i32, menu.is_some());
        if self.scrolled_for.as_ref() != Some(&anchor) {
            self.scrolled_for = Some(anchor);
            self.scroll.scroll_to_bottom();
        }
        let results = div()
            .id("results")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .when(!hits.is_empty(), |d| {
                d.child(
                    // mt_auto bottom-aligns rows when they fit and resolves to
                    // 0 when they overflow, so every row stays scrollable.
                    div()
                        .flex_none()
                        .mt_auto()
                        .mx_2()
                        .py_1()
                        .rounded(px(20.))
                        .bg(ca(t.bg(), 0xd8))
                        .flex()
                        .flex_col()
                        .children(hits.iter().rev().map(|h| self.row(h, cx)).collect::<Vec<_>>()),
                )
            });

        div()
            .id("root")
            .size_full()
            .flex()
            .flex_col()
            .pt(px(top))
            .pb(px(bottom))
            .pl(px(left))
            .pr(px(right))
            .child(results)
            .children(menu.map(|i| self.menu_view(i, cx)))
            .child(
                div()
                    .id("search")
                    .mx_4()
                    .mt(px(SEARCH_MT))
                    .mb(px(SEARCH_MB))
                    .px_4()
                    .h(px(SEARCH_H))
                    .flex()
                    .items_center()
                    .rounded(px(24.))
                    .bg(ca(t.surface(), 0xf0))
                    .text_color(c(if self.query.is_empty() { t.text_dim() } else { t.text() }))
                    .child(shown)
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                        v.show_keyboard();
                        cx.notify();
                    })),
            )
    }
}
