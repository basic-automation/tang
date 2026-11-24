//! The search screen: home stays clean; typing shows results growing upward
//! from the search box at the bottom (layout from crates/preview).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    div, img, prelude::*, px, AnyElement, App, Context, HighlightStyle, MouseButton, MouseDownEvent, MouseUpEvent,
    canvas, LongPressEvent, RenderImage, ScrollHandle, ScrollWheelEvent, TouchPhase, SharedString, StyledText, Window, WindowBackgroundAppearance, WindowOptions,
};
use launcher_android_bridge::events::{self, BridgeEvent};
use launcher_android_bridge::icons::{IconKey, IconStamp, IconWorker, Handle as IconHandle, IconRgba};
use launcher_android_bridge::{actions, apps as bridge_apps, build_apps, AppsCache, RawApp, RawMeta, RawShortcut};
use launcher_core::menu::{menu_items, MenuFacts, MenuItem};
use launcher_core::layout::{self as lay, Cell, Item, Label, Layout};
use launcher_core::drawer as drw;
use launcher_core::motion::{self, Spring};
use launcher_core::{search_all_with, settings_catalog, ActionHit, AnyHit, ProfileAction, ProfileFacts, App as LApp, AppId, Config, Hit, KeyboardMode, SettingHit, Shell, State};
use launcher_theme::{Gamut, ThemeStore};
use tang_ui::{c, ca};

use crate::popup;

#[path = "rec_view.rs"]
mod rec_view;

use crate::persist::{self, Paths};

/// Text from the soft keyboard, drained on the next render.
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

const ROW_H: f32 = 48.0;
/// Search box: fixed height so a row's position is known without measuring.
const SEARCH_H: f32 = 48.0;
/// Space under the search box (mb_4), above it (mt_2), and the results panel's py_1.
const SEARCH_MB: f32 = 16.0;
const SEARCH_MT: f32 = 8.0;
const PANEL_PY: f32 = 4.0;
const ICON: f32 = 32.0;
/// Icons are rasterised once at the largest size any surface draws (home grid).
const ICON_MAX: f32 = 48.0;
fn launch_from(v: &mut LauncherView, id: &AppId, p: gpui::Point<gpui::Pixels>, cx: &mut Context<LauncherView>) {
    let scale = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()).map(|w| w.scale_factor()).unwrap_or(1.0);
    let width = v.geo.x0 * 2.0 + v.geo.cell_w * v.geo.cols as f32;
    v.launch_id(id, p.y.into(), scale, width, cx);
}

/// Window-wide follower for a long press that may become a drag: moves and
/// ends arrive here wherever the finger goes.
fn drag_tracker(entity: gpui::WeakEntity<LauncherView>) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let entity = entity.clone();
            window.on_mouse_event(move |e: &LongPressEvent, phase, _window, cx| {
                if !phase.bubble() || e.phase == TouchPhase::Started {
                    return;
                }
                let Some(entity) = entity.upgrade() else { return };
                entity.update(cx, |v, cx| match e.phase {
                    _ if v.preview.is_some() => {
                        v.preview_at(e.position, e.phase == TouchPhase::Ended, e.phase == TouchPhase::Cancelled, cx);
                        cx.notify();
                    }
                    TouchPhase::Moved => {
                        if v.drag_move(e.position) {
                            cx.notify();
                        }
                    }
                    TouchPhase::Ended => {
                        v.drag_end(Some(e.position), cx);
                        cx.notify();
                    }
                    _ => {
                        v.drag_end(None, cx);
                        cx.notify();
                    }
                });
            });
        },
    )
}

/// Static wordmark region until the Phase 6 widget host.
const WORDMARK_H: f32 = 112.0;
const LABEL_H: f32 = 20.0;
const DOCK_GAP: f32 = 8.0;
/// Room above the dock (between the home grid and the top dock row).
const DOCK_PAD_TOP: f32 = 16.0;
/// Room under the dock; with SEARCH_MT (8, the pill body's top margin) this
/// leaves 16 dp between the dock icons and the pill body.
const DOCK_PAD_BOTTOM: f32 = 8.0;
const LONG_PRESS: Duration = Duration::from_millis(450);
const STALE_LIST: Duration = Duration::from_secs(300);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}


/// Wordmark face (SIL OFL 1.1, Google Fonts). Bundled so the static
/// wordmark matches the mockup on every device.
static SHRIKHAND: &[u8] = include_bytes!("../assets/fonts/Shrikhand-Regular.ttf");

pub fn launch(cx: &mut App) {
    if let Err(e) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(SHRIKHAND)]) {
        log::error!("load Shrikhand: {e:#}");
    }
    let opts = WindowOptions { window_background: WindowBackgroundAppearance::Transparent, ..Default::default() };
    if let Err(e) = cx.open_window(opts, |_w, cx| cx.new(LauncherView::new)) {
        log::error!("open_window: {e:#}");
    }
}

/// The open long-press menu.
struct Menu {
    id: AppId,
    /// Centre y (logical px) of the pressed row; the menu is anchored to it.
    y: f32,
    /// Centre x of a home / dock / drawer tile; None for full-width result rows.
    x: Option<f32>,
    items: Vec<MenuItem>,
    shortcuts: Vec<RawShortcut>,
    /// Shortcut icons, parallel to `shortcuts`.
    icons: Vec<Option<Arc<RenderImage>>>,
    opened: Instant,
    /// Results-area height it was anchored in; a change (keyboard shown or
    /// hidden, rotation) moves the row, so the menu is dropped.
    layout: Option<i32>,
    /// Set when dismissed; the menu is dropped once the close animation ends.
    closing: Option<Instant>,
    /// Permissions tab shown instead of Actions.
    perms_tab: bool,
}

/// Where home and dock were laid out in the last frame (logical px), for
/// hit-testing a drag.
#[derive(Debug, Clone, Copy, Default)]
struct Geo {
    x0: f32,
    grid_y0: f32,
    cell_w: f32,
    cell_h: f32,
    cols: u32,
    rows: u32,
    /// Top of the search pill; dock row 0 sits right above it.
    pill_top: f32,
    /// Bottom of the bottom dock row (pill_top minus the room under the dock).
    dock_bottom: f32,
    dock_top: f32,
    slot_w: f32,
    dock_row_h: f32,
}

/// A long-pressed icon that may turn into a drag.
struct Drag {
    item: Item,
    from: lay::Source,
    start: gpui::Point<gpui::Pixels>,
    pos: gpui::Point<gpui::Pixels>,
    /// Past the touch slop: menu closed, icon follows the finger.
    lifted: bool,
}

/// A finger tracking the drawer sheet (open from home, or close from the top).
struct SheetTrack {
    start: gpui::Point<gpui::Pixels>,
    /// Sheet position when the finger went down.
    base: f32,
    accum: f32,
    samples: std::collections::VecDeque<(Instant, f32)>,
}

/// Rail scrub in progress: pan start (pans report their start position) + travel.
struct Scrub {
    start_y: f32,
    accum: f32,
    letter: char,
}

/// Long-press on empty home: Home settings · Wallpaper & theme (later
/// phases append Edit workspaces, Add At a Glance, Add Tang wordmark).
struct HomeMenu {
    at: gpui::Point<gpui::Pixels>,
}

/// Columns change waiting on "Unpin N apps?".
struct PendingColumns {
    cols: u32,
    overflow: lay::Overflow,
}

/// Pixel-style targets along the top while an icon is lifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropTarget {
    Remove,
    AppInfo,
    Uninstall,
}

/// Scaled touch slop (ViewConfiguration default 8 dp).
const TOUCH_SLOP: f32 = 8.0;

struct LauncherView {
    paths: Paths,
    config: Config,
    config_mtime: SystemTime,
    state: State,
    state_dirty: bool,
    layout: Layout,
    layout_writer: persist::Writer,
    layout_dirty: bool,
    /// Home grid (columns, rows) as last laid out, for pinning from menus.
    home_dims: (u32, u32),
    geo: Geo,
    drag: Option<Drag>,
    /// Dense home grid: press-and-hold preview (app under the finger, finger pos).
    preview: Option<(AppId, gpui::Point<gpui::Pixels>)>,
    drop_targets: Vec<DropTarget>,
    /// Drawer grid offset held fixed while a sheet pan (and its momentum) runs.
    pinned_grid: Option<gpui::Point<gpui::Pixels>>,
    /// Momentum of a finished rail scrub (same start position): ignored.
    rail_ignore: Option<gpui::Point<gpui::Pixels>>,
    /// Rows above the A–Z grid in the drawer (suggestions + divider).
    suggest_rows: usize,
    /// App tiles painted this frame (for the dense preview's hit-test).
    tile_bounds: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Bounds<gpui::Pixels>, AppId)>>>,
    /// Drawer sheet: 0 closed, 1 open.
    drawer: Spring,
    home_menu: Option<HomeMenu>,
    /// Crash-loop guard tripped: plain app list only.
    safe_mode: bool,
    settings_open: bool,
    shape_picker: bool,
    pending_cols: Option<PendingColumns>,
    settings_scroll: ScrollHandle,
    sheet: Option<SheetTrack>,
    /// Momentum of a released sheet pan still arrives with this start position; ignore it.
    sheet_ignore: Option<gpui::Point<gpui::Pixels>>,
    drawer_scroll: ScrollHandle,
    scrub: Option<Scrub>,
    /// Rail rect (logical) as last laid out: x, top, bottom.
    rail: (f32, f32, f32),
    rail_excluded: bool,
    rail_rect: [i32; 4],
    drawer_icons_requested: bool,
    last_tick: Instant,
    /// Animator duration scale (0 = reduce motion), refreshed on resume.
    anim_scale: f32,
    /// ViewConfiguration min fling velocity, logical px/s.
    fling: f32,
    /// Mandatory bottom gesture inset, logical px.
    gesture_bottom: f32,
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
    /// (query, available height) the scroller was last anchored for.
    scrolled_for: Option<(String, i32)>,
    keyboard: bool,
    kb_mode: KeyboardMode,
    /// Search pill motion (tang_ui::pill): moment counters, per-character
    /// typing times, and the last edit (for the noodle caret).
    pill: tang_ui::PillMotion,
    typed_at: Vec<Instant>,
    shown_query: String,
    last_edit: Option<(Instant, String)>,
    /// Physical px: top, bottom, left, right, ime.
    insets: [f32; 5],
    apps_dirty: bool,
    listed_at: Option<Instant>,
    listing: bool,
    /// Row pressed: id, when, row centre y (logical px).
    press: Option<(AppId, Instant, f32)>,
    menu: Option<Menu>,
    last_icon_query: Option<String>,
    /// Hash of the Monet ints + dark flag the wallpaper theme was made from.
    wallpaper_key: Option<u64>,
    /// Last seen `actions::profile_state_hash()`; a change forces a relist.
    profile_hash: Option<i64>,
    /// Private Space / secondary-user state for the profile action results.
    profile_facts: ProfileFacts,
    /// Bumped per ThemeChanged; only the newest delayed re-check runs.
    theme_gen: u64,
    /// Call recordings screen (rec_view.rs).
    rec: rec_view::Rec,
}

impl LauncherView {
    fn new(cx: &mut Context<Self>) -> Self {
        let t0 = Instant::now();
        let paths = Paths::new();
        let config = persist::load_config(&paths);
        let state = persist::load_state(&paths);
        let layout = persist::load_layout(&paths, &config);
        let mut guard: launcher_core::guard::Guard = launcher_core::config::load(&paths.guard).unwrap_or_default();
        let safe_mode = guard.on_start(now());
        if safe_mode {
            log::error!("tang: crash-loop guard fallback: {} unstable starts", guard.starts.len());
        }
        if let Err(e) = launcher_core::config::save(&paths.guard, &guard) {
            log::error!("guard.toml: {e}");
        }
        {
            let path = paths.guard.clone();
            cx.spawn(async move |_this, cx| {
                cx.background_executor().timer(Duration::from_secs(launcher_core::guard::STABLE_AFTER)).await;
                let mut g: launcher_core::guard::Guard = launcher_core::config::load(&path).unwrap_or_default();
                g.on_stable();
                let _ = launcher_core::config::save(&path, &g);
                log::info!("crash guard: stable");
            })
            .detach();
        }
        let kb_mode = state.keyboard.unwrap_or(config.search.default_keyboard);
        let display_wide = launcher_android_bridge::theme::wide_color_gamut().unwrap_or_else(|e| {
            log::warn!("display gamut: isWideColorGamut unavailable ({e}); assuming sRGB display");
            false
        });
        let p3_wanted = config.display_gamut.wants_p3(display_wide);
        log::info!(
            "display gamut: config={:?} display_wide={display_wide} -> {}",
            config.display_gamut,
            if p3_wanted { "display-p3" } else { "srgb" }
        );
        gpui_mobile::request_display_p3(p3_wanted);
        // Optimistic: theme bytes and icons are encoded P3 from the first frame;
        // `render` drops back to sRGB if tagging the surface fails.
        launcher_theme::set_output_gamut(if p3_wanted { Gamut::DisplayP3 } else { Gamut::Srgb });
        let mut themes = ThemeStore::new(Some(paths.themes.clone()));
        if !config.wants_wallpaper() {
            if let Err(e) = themes.set(&config.theme) {
                log::error!("theme {}: {e}", config.theme);
            }
        }
        actions::set_icon_shape(layout.home.icon_shape);
        let (worker, icon_rx) = IconWorker::spawn(paths.cache.clone());

        let mut this = Self {
            config_mtime: persist::mtime(&paths.config),
            paths,
            config,
            state,
            state_dirty: false,
            layout,
            layout_writer: persist::Writer::default(),
            layout_dirty: false,
            home_dims: (0, 0),
            geo: Geo::default(),
            drag: None,
            preview: None,
            drop_targets: vec![],
            pinned_grid: None,
            rail_ignore: None,
            suggest_rows: 0,
            tile_bounds: Default::default(),
            drawer: Spring::new(0.0, 0.0, 0.0),
            home_menu: None,
            safe_mode,
            settings_open: false,
            shape_picker: false,
            pending_cols: None,
            settings_scroll: ScrollHandle::new(),
            sheet: None,
            sheet_ignore: None,
            drawer_scroll: ScrollHandle::new(),
            scrub: None,
            rail: (0.0, 0.0, 0.0),
            rail_excluded: false,
            rail_rect: [0; 4],
            drawer_icons_requested: false,
            last_tick: Instant::now(),
            anim_scale: actions::animator_scale(),
            fling: 0.0,
            gesture_bottom: 0.0,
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
            kb_mode,
            pill: tang_ui::PillMotion::default(),
            typed_at: Vec::new(),
            shown_query: String::new(),
            last_edit: None,
            insets: *events::INSETS.lock().unwrap(),
            apps_dirty: true,
            listed_at: None,
            listing: false,
            press: None,
            menu: None,
            last_icon_query: None,
            wallpaper_key: None,
            profile_hash: None,
            profile_facts: ProfileFacts::default(),
            theme_gen: 0,
            rec: Default::default(),
        };
        popup::ANIM_SCALE.store(this.anim_scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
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
                // Rows may move; the menu is anchored to a row's y.
                self.menu = None;
                self.relist(cx);
            }
            BridgeEvent::Home => {
                // HOME press contract (launcher_core::shell): overlays, query,
                // default workspace, keyboard — in that order.
                let mut shell = Shell {
                    popup_open: self.menu.is_some(),
                    drawer_open: self.drawer_open(),
                    query: std::mem::take(&mut self.query),
                    keyboard_shown: self.keyboard,
                    ..Default::default()
                };
                let fx = shell.on_home(self.layout.default_workspace(), self.config.search_on_home);
                self.menu = None;
                self.drag = None;
                self.home_menu = None;
                self.settings_open = false;
                self.rec_close();
                self.shape_picker = false;
                self.pending_cols = None;
                if fx.closed_overlays {
                    self.close_drawer();
                }
                self.query = shell.query;
                match fx.keyboard {
                    Some(true) => self.show_keyboard(),
                    Some(false) => self.hide_keyboard(),
                    None => {}
                }
            }
            BridgeEvent::Back => {
                if self.close_menu() {
                } else if self.rec_back() {
                } else if self.pending_cols.is_some() {
                    self.pending_cols = None;
                } else if self.shape_picker {
                    self.shape_picker = false;
                } else if self.settings_open {
                    self.settings_open = false;
                } else if self.home_menu.take().is_some() {
                } else if self.drawer_open() {
                    if !self.query.is_empty() {
                        self.query.clear();
                    } else {
                        self.close_drawer();
                        self.hide_keyboard();
                    }
                } else if !self.query.is_empty() {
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
                self.anim_scale = actions::animator_scale();
                popup::ANIM_SCALE.store(self.anim_scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
                self.reload_config_if_changed();
                self.refresh_wallpaper();
                match self.themes.reload_if_changed() {
                    Ok(true) => log::info!("theme reloaded"),
                    Err(e) => log::error!("theme: {e}"),
                    Ok(false) => {}
                }
                // A stopped profile or a permission change sends no broadcast we
                // can receive: compare profile + permission state, relist on change.
                // permStateHash is one binder call per package: hash off the UI thread.
                let task = cx.background_executor().spawn(async {
                    actions::profile_state_hash().map(|h| h ^ actions::perm_state_hash().unwrap_or(0).rotate_left(17))
                });
                cx.spawn(async move |this, cx| {
                    let h = task.await;
                    let _ = this.update(cx, |v, cx| {
                        if let Some(h) = h {
                            if v.profile_hash.replace(h).is_some_and(|old| old != h) {
                                log::info!("profile state changed; relisting");
                                v.apps_dirty = true;
                            }
                        }
                        let stale = v.listed_at.is_none_or(|t| t.elapsed() > STALE_LIST);
                        if v.apps_dirty || stale {
                            v.relist(cx);
                        }
                    });
                })
                .detach();
            }
            BridgeEvent::Paused => {
                self.menu = None;
                // Private call audio must not keep playing behind the lock
                // screen or another app.
                self.rec_pause_for_background();
                // A gesture cut off by lock / app switch never gets its end
                // event; drop its state so the first tap after resume works.
                self.drag = None;
                self.preview = None;
                self.press = None;
                self.home_menu = None;
                self.scrub = None;
                self.drop_targets.clear();
                if self.sheet.take().is_some() {
                    let pos = self.drawer.pos;
                    self.drawer = Spring::new(pos, 0.0, if pos > 0.5 { 1.0 } else { 0.0 });
                }
                self.sheet_ignore = None;
                self.rail_ignore = None;
                self.pinned_grid = None;
                if self.state_dirty {
                    self.save_state(cx);
                }
            }
            BridgeEvent::Insets(v) => self.insets = v,
            BridgeEvent::Recordings(k) => self.rec_event(k, cx),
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
                let theme_changed = c.theme != self.config.theme || c.palette_mode != self.config.palette_mode
                    || c.palette != self.config.palette;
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
        let wallpaper_dark = launcher_android_bridge::theme::wallpaper_dark().unwrap_or_else(|e| {
            log::error!("wallpaperDark: {e}");
            None
        });
        let dark = self.config.palette_mode.is_dark(system_dark, wallpaper_dark);
        let [p1, p2, p3] = launcher_android_bridge::theme::wallpaper_seeds().unwrap_or_else(|e| {
            log::error!("wallpaperSeeds: {e}");
            [None; 3]
        });
        let seed = p1;
        let seeds = tang_palette::WallpaperSeeds { primary: p1, secondary: p2, tertiary: p3 };
        let pc = self.config.palette;
        let opts = tang_palette::Options {
            vibrance: match pc.vibrance {
                launcher_core::PaletteVibrance::Auto => tang_palette::Vibrance::Auto,
                launcher_core::PaletteVibrance::Fixed(v) => tang_palette::Vibrance::Fixed(v),
            },
            hue_shift: pc.hue_shift,
            // Palette chroma follows the surface gamut. Theme colours stay Oklch
            // and are encoded once by `to_rgb_in(output_gamut())`, so a P3
            // palette is never converted twice.
            gamut: launcher_theme::output_gamut(),
        };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            argb.hash(&mut h);
            dark.hash(&mut h);
            [p1, p2, p3].hash(&mut h);
            format!("{pc:?}").hash(&mut h);
            (opts.gamut == Gamut::DisplayP3).hash(&mut h);
            h.finish()
        };
        if self.wallpaper_key == Some(key) {
            return false;
        }
        self.wallpaper_key = Some(key);
        let mode = if dark { launcher_theme::Mode::Dark } else { launcher_theme::Mode::Light };
        let t0 = Instant::now();
        let report = tang_palette::generate_report_seeds(&monet, mode, &opts, &seeds);
        let theme = launcher_theme::Theme { name: launcher_core::WALLPAPER_THEME.into(), palette: report.palette };
        log::info!(
            "wallpaper palette generated in {:?}: mode={mode:?} (system dark={system_dark}, wallpaper dark={wallpaper_dark:?}, palette_mode={:?}) key={key:016x} \
             seeds={:?} seed={} vibrance={:.2} ({:?}) hue_shift={} gamut={:?} \
             accent1_500=#{:06x} neutral1_900=#{:06x} -> bg={} surface={} text={} text_dim={} accent={} highlight={} ({} contrast fixes)",
            t0.elapsed(),
            self.config.palette_mode,
            [p1, p2, p3].map(|c| c.map(|s| format!("#{s:06x}"))),
            seed.map_or_else(|| "none".to_string(), |s| format!("#{s:06x}")),
            report.vibrance,
            pc.vibrance,
            pc.hue_shift,
            opts.gamut,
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
            let facts = ProfileFacts { private: actions::private_space_state(), secondary_user: actions::is_secondary_user() };
            (apps, meta, facts)
        });
        cx.spawn(async move |this, cx| {
            let (apps, meta, facts) = task.await;
            let _ = this.update(cx, |v, cx| {
                v.listing = false;
                v.profile_facts = facts;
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
        let before: std::collections::HashSet<AppId> = self.by_id.keys().cloned().collect();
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
        if self.layout.home.add_new_apps && self.layout.seeded && !before.is_empty() {
            // Pixel's "Add app icons to Home screen": newly installed apps get a
            // home cell. A burst (profile unlocked, storage mounted) is not an install.
            let fresh: Vec<AppId> = self.apps.iter().map(|a| a.id.clone()).filter(|id| !before.contains(id)).collect();
            if (1..=3).contains(&fresh.len()) {
                let (cols, rows) = if self.home_dims.0 > 0 { self.home_dims } else { (self.layout.columns.min(lay::DEFAULT_COLUMNS), 4) };
                for id in fresh {
                    if !self.layout.on_home(&id) && !self.layout.in_dock(&id) && self.layout.pin_home(&id, cols, rows) {
                        log::info!("new app on home: {}", id.0);
                        self.layout_dirty = true;
                    }
                }
            }
        }
        if !self.layout.seeded && !self.apps.is_empty() {
            // First run with Phase 4: fill home + dock from usage (else A–Z).
            let now = now();
            let mut ranked: Vec<&LApp> = self.apps.iter().filter(|a| !self.config.search.is_hidden(&a.id)).collect();
            ranked.sort_by(|a, b| {
                let (sa, sb) = (self.state.usage.score(&a.id, now), self.state.usage.score(&b.id, now));
                sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            });
            let ids: Vec<AppId> = ranked.iter().map(|a| a.id.clone()).collect();
            let (cols, rows) = if self.home_dims.0 > 0 { self.home_dims } else { (self.layout.columns.min(lay::DEFAULT_COLUMNS), 4) };
            if self.layout.seed(&ids, cols, rows) {
                log::info!("layout: seeded dock {} + home {}", self.layout.dock.slots.len(), self.layout.workspaces.first().map_or(0, |w| w.cells.len()));
                self.layout_dirty = true;
            }
        }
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
            // Everything on home and in the dock is visible without typing.
            let pinned: Vec<IconKey> = self
                .pinned()
                .filter_map(|id| self.by_id.get(id).map(|&i| IconKey::new(&self.raw[i], self.icon_px)))
                .collect();
            self.worker.request(pinned, true);
        }
    }

    fn pinned(&self) -> impl Iterator<Item = &AppId> {
        let ws = self.layout.workspaces.get(self.layout.default_workspace());
        ws.into_iter()
            .flat_map(|w| w.cells.iter().map(|c| &c.item))
            .chain(self.layout.dock.slots.iter())
            .filter_map(|i| match i {
                Item::App(id) => Some(id),
                Item::Shortcut(sc) => Some(&sc.app),
                Item::Folder(_) => None,
            })
    }

    fn save_layout(&mut self, cx: &mut Context<Self>) {
        let layout = self.layout.clone();
        let path = self.paths.layout.clone();
        let (w, gen) = (self.layout_writer.clone(), self.layout_writer.ticket());
        cx.background_executor().spawn(async move { w.write(gen, "layout.toml", || layout.save(&path)) }).detach();
    }

    /// One home / dock icon: tap launches, label per the grid rule.
    fn tile(&self, key: (&'static str, usize), item: &Item, from: lay::Source, icon: f32, cell_w: f32, label: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        if let Item::Shortcut(sc) = item {
            return self.shortcut_tile(key, sc, from, icon, cell_w, label, cx);
        }
        let Item::App(id) = item else {
            return div().w(px(cell_w)).into_any_element();
        };
        let Some(&i) = self.by_id.get(id) else {
            // Pinned but not listed (uninstalled, locked profile): keep the cell.
            return div().w(px(cell_w)).into_any_element();
        };
        let app = &self.apps[i];
        let paused = app.paused;
        let img_el = match self.icons.get(id) {
            Some((_, image)) => img(image.clone()).size(px(icon)).into_any_element(),
            None => tang_ui::letter_tile(t, icon, &app.label).into_any_element(),
        };
        // ~7 px per character at text_xs; chip padding 8.
        let fits = |s: &str| s.chars().count() as f32 * 6.0 + 8.0 <= cell_w;
        let text = if label {
            match lay::grid_label(&app.label, cell_w, fits) {
                Label::Full(s) | Label::FirstWord(s) => Some(s),
                Label::None => None,
            }
        } else {
            None
        };
        let id = id.clone();
        // Same touch long-press as result rows: opens the popup on this tile.
        let entity = cx.entity().downgrade();
        let lp_id = id.clone();
        let dragged = self.drag.as_ref().is_some_and(|d| d.lifted && d.from == from);
        let painted = self.tile_bounds.clone();
        let dense = cell_w < 40.0 && !matches!(from, lay::Source::Dock(_));
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                painted.borrow_mut().push((visible, lp_id.clone()));
                let (entity, id, from) = (entity.clone(), lp_id.clone(), from.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let opened = entity.update(cx, |v, cx| {
                        if v.menu_open() || v.drag.is_some() || v.preview.is_some() {
                            return false;
                        }
                        if v.drawer_open() && !matches!(from, lay::Source::External) {
                            // Home under the drawer: raw listeners ignore occlusion.
                            return false;
                        }
                        if dense {
                            // Dense grid: preview bubble instead of the popup.
                            v.buzz(actions::Haptic::LongPress);
                            v.preview = Some((id.clone(), e.position));
                            cx.notify();
                            return true;
                        }
                        v.drag = Some(Drag { item: Item::App(id.clone()), from: from.clone(), start: e.position, pos: e.position, lifted: false });
                        v.open_menu(id.clone(), bounds.center().y.into(), cx);
                        if let Some(m) = &mut v.menu {
                            // Point at this tile, not the left edge of a result row.
                            m.x = Some(bounds.center().x.into());
                        }
                        cx.notify();
                        true
                    });
                    if opened {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id(key)
            .relative()
            .child(long_press)
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .when(dragged, |d| d.opacity(0.25))
            // Paused work profile: greyed like Pixel; a tap asks to unpause.
            .when(paused && !dragged, |d| d.opacity(0.45))
            .child(img_el)
            .children(text.map(|s| {
                div().px_1().rounded(px(6.0)).bg(ca(t.bg(), 200)).text_size(px(10.0)).text_color(c(t.text())).child(s)
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, w, cx| {
                if v.menu_open() || v.drag.is_some() {
                    return;
                }
                let scale = w.scale_factor();
                let width: f32 = w.viewport_size().width.into();
                v.launch_id(&id, e.position.y.into(), scale, width, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    /// A pinned app shortcut: the app's icon with a shortcut badge; tap starts
    /// it, long-press drags it (drop it outside the grid to remove it).
    fn shortcut_tile(&self, key: (&'static str, usize), sc: &lay::PinnedShortcut, from: lay::Source, icon: f32, cell_w: f32, label: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active();
        let img_el = match self.icons.get(&sc.app) {
            Some((_, image)) => img(image.clone()).size(px(icon)).into_any_element(),
            None => tang_ui::letter_tile(t, icon, &sc.label).into_any_element(),
        };
        let fits = |s: &str| s.chars().count() as f32 * 6.0 + 8.0 <= cell_w;
        let text = label.then(|| lay::grid_label(&sc.label, cell_w, fits)).and_then(|l| match l {
            Label::Full(s) | Label::FirstWord(s) => Some(s),
            Label::None => None,
        });
        let entity = cx.entity().downgrade();
        let item = Item::Shortcut(sc.clone());
        let lp_item = item.clone();
        let dragged = self.drag.as_ref().is_some_and(|d| d.lifted && d.from == from);
        let lp_from = from.clone();
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                let (entity, item, from) = (entity.clone(), lp_item.clone(), lp_from.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let took = entity.update(cx, |v, cx| {
                        if v.menu_open() || v.drag.is_some() || (v.drawer_open() && !matches!(from, lay::Source::External)) {
                            return false;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.drag = Some(Drag { item: item.clone(), from: from.clone(), start: e.position, pos: e.position, lifted: false });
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
        .inset_0();
        let sc2 = sc.clone();
        let badge = lay::snap_size(icon * 0.36);
        div()
            .id(key)
            .relative()
            .child(long_press)
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .when(dragged, |d| d.opacity(0.25))
            .child(
                div().relative().size(px(icon)).child(img_el).child(
                    div().absolute().right(px(-2.0)).bottom(px(-2.0)).size(px(badge)).rounded(px(badge)).bg(c(t.accent()))
                        .border_2().border_color(c(t.surface())).flex().items_center().justify_center()
                        .text_size(px(badge * 0.6)).text_color(c(t.bg())).child("↗"),
                ),
            )
            .children(text.map(|s| div().px_1().rounded(px(6.0)).bg(ca(t.bg(), 200)).text_size(px(10.0)).text_color(c(t.text())).child(s)))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, w, cx| {
                if v.menu_open() || v.drag.is_some() {
                    return;
                }
                let Some(r) = v.by_id.get(&sc2.app).map(|&i| v.raw[i].clone()) else { return };
                let scale = w.scale_factor();
                let y: f32 = e.position.y.into();
                let top = ((y - 30.0) * scale) as i32;
                let width: f32 = w.viewport_size().width.into();
                if actions::start_shortcut(&r, &sc2.id, [0, top, (width * scale) as i32, top + (60.0 * scale) as i32]) {
                    v.state.usage.record(&sc2.app, now());
                    v.save_state(cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// Home: wordmark, the pinned grid of the default workspace, then the
    /// dock (no background or labels, thin divider above its top row).
    fn home_view(&mut self, vw: f32, avail: f32, (left, top): (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let cols = lay::clamp_columns(self.layout.columns, vw);
        let cell_w = lay::cell_width(vw, cols);
        let icon = lay::grid_icon(cell_w);
        let labels = cell_w >= 40.0;
        let cell_h = icon + if labels { LABEL_H + 4.0 } else { 0.0 } + 8.0;
        let dock = self.layout.dock.clone();
        let slot_w = (vw - 24.0) / dock.icons_per_row as f32;
        let dock_icon = lay::dock_icon(slot_w);
        let dock_h = dock.rows as f32 * (dock_icon + DOCK_GAP) + DOCK_PAD_TOP + DOCK_PAD_BOTTOM;
        let rows = lay::home_rows(WORDMARK_H, avail - dock_h, cell_h);
        let ws = self.layout.default_workspace();
        let cells: Vec<Cell> = self.layout.workspaces.get(ws).map(|w| w.cells.clone()).unwrap_or_default();
        self.home_dims = (cols, rows);
        // Offsets from the home area's top-left; render adds the insets.
        // Window coordinates (insets included) so target_at works mid-build.
        self.geo = Geo {
            x0: 12.0 + left,
            grid_y0: WORDMARK_H + top,
            cell_w,
            cell_h,
            cols,
            rows,
            pill_top: avail + top,
            dock_bottom: avail + top - DOCK_PAD_BOTTOM,
            dock_top: avail - dock_h + top,
            slot_w,
            dock_row_h: dock_icon + DOCK_GAP,
        };
        let hidden = lay::out_of_bounds(&cells, cols, rows);
        if !hidden.is_empty() {
            log::warn!("home: {} pinned apps outside {cols}x{rows}; reflow needs confirm", hidden.len());
        }
        let mut grid = div().flex().flex_col().px_3();
        for r in 0..rows {
            let mut row = div().h(px(cell_h)).flex().items_start();
            for col in 0..cols {
                let el = match cells.iter().find(|c| c.row == r && c.col == col) {
                    Some(c) => self.tile(("home", (r * cols + col) as usize), &c.item, lay::Source::Home(lay::Pos { row: r, col }), icon, cell_w, labels, cx),
                    None => div().w(px(cell_w)).into_any_element(),
                };
                row = row.child(el);
            }
            grid = grid.child(row);
        }
        // Dock rows stack upward from the pill: slot 0 is bottom-left.
        let mut dock_el = div().flex().flex_col_reverse().px_3().gap(px(DOCK_GAP)).pt(px(DOCK_PAD_TOP)).pb(px(DOCK_PAD_BOTTOM));
        // While a drag hovers a dock with room, a gap opens at the target slot.
        let mut shown: Vec<Option<usize>> = (0..dock.slots.len()).map(Some).collect();
        if let Some(d) = self.drag.as_ref().filter(|d| d.lifted) {
            if let lay::Target::Dock(i) = self.target_at(d.pos) {
                if let lay::Source::Dock(j) = d.from {
                    shown.retain(|s| *s != Some(j));
                }
                if shown.len() < dock.capacity() {
                    shown.insert(i.min(shown.len()), None);
                }
            }
        }
        for r in 0..dock.rows {
            let mut row = div().flex();
            for k in 0..dock.icons_per_row {
                let pos = (r * dock.icons_per_row + k) as usize;
                row = row.child(match shown.get(pos).copied().flatten() {
                    Some(idx) => self.tile(("dock", idx), &dock.slots[idx], lay::Source::Dock(idx), dock_icon, slot_w, false, cx),
                    None => div().w(px(slot_w)).into_any_element(),
                });
            }
            dock_el = dock_el.child(row);
        }
        // Long-press on empty home (tiles claim their own presses first).
        let entity = cx.entity().downgrade();
        let bg_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !bounds.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let opened = entity.update(cx, |v, cx| {
                        if v.menu_open() || v.drag.is_some() || v.drawer_open() || v.home_menu.is_some() {
                            return false;
                        }
                        v.buzz(actions::Haptic::LongPress);
                        v.home_menu = Some(HomeMenu { at: e.position });
                        cx.notify();
                        true
                    });
                    if opened {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bg_press)
            .child(wordmark(&t))
            .child(grid)
            .child(div().flex_1())
            .child(dock_el)
            .into_any_element()
    }

    /// Drop target under `p` (window logical px).
    fn target_at(&self, p: gpui::Point<gpui::Pixels>) -> lay::Target {
        let g = self.geo;
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        if y >= g.dock_top && y < g.pill_top {
            let r = (((g.dock_bottom - y).max(0.0) / g.dock_row_h).floor() as u32).min(self.layout.dock.rows.saturating_sub(1));
            let k = (((x - g.x0) / g.slot_w).floor().max(0.0) as u32).min(self.layout.dock.icons_per_row - 1);
            return lay::Target::Dock(((r * self.layout.dock.icons_per_row + k) as usize).min(self.layout.dock.slots.len()));
        }
        if y >= g.grid_y0 && y < g.dock_top && g.rows > 0 {
            let row = (((y - g.grid_y0) / g.cell_h).floor() as u32).min(g.rows - 1);
            let col = (((x - g.x0) / g.cell_w).floor().max(0.0) as u32).min(g.cols - 1);
            return lay::Target::Home(lay::Pos { row, col });
        }
        lay::Target::Outside
    }

    fn drag_move(&mut self, p: gpui::Point<gpui::Pixels>) -> bool {
        let Some(d) = &mut self.drag else { return false };
        d.pos = p;
        if !d.lifted {
            let (dx, dy): (f32, f32) = ((p.x - d.start.x).into(), (p.y - d.start.y).into());
            if dx * dx + dy * dy < TOUCH_SLOP * TOUCH_SLOP {
                return false;
            }
            // Past the slop: the popup closes and the icon lifts.
            d.lifted = true;
            let (lift_item, lift_from) = (d.item.clone(), d.from.clone());
            self.menu = None;
            if self.drawer.pos > 0.0 || self.drawer.target > 0.0 {
                // Dragged out of the drawer: drop onto home.
                self.drawer = Spring::new(0.0, 0.0, 0.0);
                self.query.clear();
            }
            if !self.query.is_empty() || self.keyboard {
                // Dragged out of search results: show home to drop onto.
                self.query.clear();
                self.hide_keyboard();
            }
            self.buzz(actions::Haptic::LongPress);
            self.drop_targets = self.targets_for(&lift_item, &lift_from);
        }
        true
    }

    fn targets_for(&self, item: &Item, from: &lay::Source) -> Vec<DropTarget> {
        let mut v = vec![];
        if !matches!(from, lay::Source::External) {
            v.push(DropTarget::Remove);
        }
        if let Item::App(id) = item {
            if let Some(&i) = self.by_id.get(id) {
                let r = &self.raw[i];
                v.push(DropTarget::AppInfo);
                if r.flags & launcher_android_bridge::raw::FLAG_SYSTEM == 0 && actions::can_uninstall(r) {
                    v.push(DropTarget::Uninstall);
                }
            }
        }
        v
    }

    /// Bar of drop targets: (top, bottom) in window px.
    fn bar_span(&self) -> (f32, f32) {
        let top = self.geo.grid_y0 - WORDMARK_H;
        (top, top + 64.0)
    }

    fn bar_target_at(&self, p: gpui::Point<gpui::Pixels>, vw: f32) -> Option<DropTarget> {
        let (t, b) = self.bar_span();
        let (x, y): (f32, f32) = (p.x.into(), p.y.into());
        if self.drop_targets.is_empty() || y < t || y >= b {
            return None;
        }
        let n = self.drop_targets.len();
        let k = ((x / vw) * n as f32).floor().clamp(0.0, (n - 1) as f32) as usize;
        Some(self.drop_targets[k])
    }

    fn drop_bar_view(&self, vw: f32) -> Option<AnyElement> {
        let d = self.drag.as_ref().filter(|d| d.lifted)?;
        if self.drop_targets.is_empty() {
            return None;
        }
        let t = self.themes.active();
        let (top, bottom) = self.bar_span();
        let hover = self.bar_target_at(d.pos, vw);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(top))
                .h(px(bottom - top))
                .flex()
                .children(self.drop_targets.iter().map(|k| {
                    let on = hover == Some(*k);
                    let label = match k {
                        DropTarget::Remove => "Remove",
                        DropTarget::AppInfo => "App info",
                        DropTarget::Uninstall => "Uninstall",
                    };
                    div()
                        .flex_1()
                        .m_2()
                        .rounded(px(20.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(c(if on { t.bg() } else { t.text() }))
                        .bg(if on { c(if *k == DropTarget::Uninstall { t.accent() } else { t.text() }) } else { ca(t.surface(), 0xd0) })
                        .child(label)
                }))
                .into_any_element(),
        )
    }

    fn drag_end(&mut self, p: Option<gpui::Point<gpui::Pixels>>, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        let Some(p) = p.filter(|_| d.lifted) else { return };
        let vw = self.geo.x0 * 2.0 + self.geo.cell_w * self.geo.cols as f32;
        if let Some(k) = self.bar_target_at(p, vw) {
            let ws = self.layout.default_workspace();
            match k {
                DropTarget::Remove => {
                    match &d.from {
                        lay::Source::Home(pos) => self.layout.workspaces[ws].cells.retain(|c| c.pos() != *pos),
                        lay::Source::Dock(i) if *i < self.layout.dock.slots.len() => {
                            self.layout.dock.slots.remove(*i);
                        }
                        _ => {}
                    }
                    self.save_layout(cx);
                }
                DropTarget::AppInfo | DropTarget::Uninstall => {
                    if let Item::App(id) = &d.item {
                        if let Some(r) = self.by_id.get(id).map(|&i| self.raw[i].clone()) {
                            if k == DropTarget::AppInfo {
                                actions::app_info(&r);
                            } else {
                                actions::uninstall(&r);
                            }
                        }
                    }
                }
            }
            self.drop_targets.clear();
            self.buzz(actions::Haptic::Confirm);
            return;
        }
        self.drop_targets.clear();
        let (cols, rows) = (self.geo.cols.max(1), self.geo.rows);
        let mut from = d.from.clone();
        // From search: an app already on home moves rather than duplicates.
        if from == lay::Source::External {
            let ws = self.layout.default_workspace();
            if let Some(c) = self.layout.workspaces[ws].cells.iter().find(|c| c.item == d.item) {
                from = lay::Source::Home(c.pos());
            } else if let Some(i) = self.layout.dock.slots.iter().position(|s| *s == d.item) {
                from = lay::Source::Dock(i);
            }
        }
        let to = self.target_at(p);
        let ws = self.layout.default_workspace();
        if to == lay::Target::Outside && matches!(d.item, Item::Shortcut(_)) {
            // Shortcuts have no menu: dropping one off the grid removes it.
            if let lay::Source::Home(pos) = &from {
                self.layout.workspaces[ws].cells.retain(|c| c.pos() != *pos);
            } else if let lay::Source::Dock(i) = &from {
                if *i < self.layout.dock.slots.len() {
                    self.layout.dock.slots.remove(*i);
                }
            }
            if from != lay::Source::External {
                self.buzz(actions::Haptic::Confirm);
                self.save_layout(cx);
                return;
            }
        }
        let mut cells = std::mem::take(&mut self.layout.workspaces[ws].cells);
        let fb = lay::drop_item(&mut cells, &mut self.layout.dock, cols, rows, d.item.clone(), from, to.clone());
        self.layout.workspaces[ws].cells = cells;
        log::info!("drop {:?} -> {to:?}: {fb:?}", d.item);
        match fb {
            lay::Feedback::Confirm => {
                self.buzz(actions::Haptic::Confirm);
                self.save_layout(cx);
            }
            lay::Feedback::Reject => self.buzz(actions::Haptic::Reject),
        }
    }

    /// Haptic feedback unless turned off in Home settings.
    fn buzz(&self, k: actions::Haptic) {
        if self.layout.home.haptics {
            actions::haptic_kind(k);
        }
    }

    /// Apply a Grid columns change; asks first when pins would be dropped.
    fn set_columns(&mut self, cols: u32, cx: &mut Context<Self>) {
        let ws = self.layout.default_workspace();
        let rows = self.geo.rows.max(1);
        match lay::reflow(&self.layout.workspaces[ws].cells, cols, rows) {
            Ok(cells) => {
                self.layout.workspaces[ws].cells = cells;
                self.layout.columns = cols;
                self.save_layout(cx);
            }
            Err(overflow) => self.pending_cols = Some(PendingColumns { cols, overflow }),
        }
    }

    fn set_dock(&mut self, icons: u32, rows: u32, cx: &mut Context<Self>) {
        let ws = self.layout.default_workspace();
        let (cols, hrows) = (self.geo.cols.max(1), self.geo.rows.max(1));
        let mut dock = self.layout.dock.clone();
        let mut cells = self.layout.workspaces[ws].cells.clone();
        match lay::set_dock_density(&mut dock, &mut cells, cols, hrows, icons, rows) {
            Ok(()) => {
                self.layout.dock = dock;
                self.layout.workspaces[ws].cells = cells;
                self.save_layout(cx);
            }
            Err(lay::DensityError::HomeFull) => actions::toast("Home is full: make room before shrinking the dock"),
        }
    }

    fn unhide(&mut self, entry: &str) {
        let path = self.paths.config.clone();
        let Ok(text) = std::fs::read_to_string(&path) else { return actions::toast("Couldn't read config.toml") };
        match launcher_core::menu::remove_hidden(&text, entry) {
            Ok(Some(new)) => {
                let tmp = launcher_core::config_tmp(&path);
                if std::fs::write(&tmp, new).and_then(|_| std::fs::rename(&tmp, &path)).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                    return actions::toast("Couldn't write config.toml");
                }
                log::info!("unhidden: {entry}");
                self.reload_config_if_changed();
                self.rebuild(false);
            }
            Ok(None) => {}
            Err(_) => actions::toast("Couldn't unhide: edit search.hidden in config.toml by hand"),
        }
    }

    fn home_menu_view(&self, vw: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(m) = &self.home_menu else { return vec![] };
        let t = self.themes.active();
        let w = 256.0;
        let x = (f32::from(m.at.x) - w / 2.0).clamp(12.0, vw - w - 12.0);
        let y = (f32::from(m.at.y) - 128.0).max(40.0);
        let item = |id: &'static str, label: &'static str| {
            div().id(id).h(px(48.0)).px_4().flex().items_center().text_color(c(t.text())).active(|d| d.bg(c(popup::muted(t)))).child(label)
        };
        vec![
            div()
                .id("home-menu-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.home_menu = None;
                    cx.notify();
                }))
                .into_any_element(),
            tang_ui::card(t)
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .py_1()
                .flex()
                .flex_col()
                .occlude()
                .child(item("hm-wallpaper", "Wallpaper & style").on_click(cx.listener(|v, _, _w, cx| {
                    v.home_menu = None;
                    actions::open_wallpaper();
                    cx.notify();
                })))
                .child(item("hm-shape", "Icon shape").on_click(cx.listener(|v, _, _w, cx| {
                    v.home_menu = None;
                    v.shape_picker = true;
                    cx.notify();
                })))
                .child(item("hm-settings", "Home settings").on_click(cx.listener(|v, _, _w, cx| {
                    v.home_menu = None;
                    v.settings_open = true;
                    cx.notify();
                })))
                .into_any_element(),
        ]
    }

    /// Home settings (Phase 8 merges this into one searchable screen).
    fn settings_view(&self, vw: f32, top: f32, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let fit = lay::fit_columns(vw);
        let cols = lay::clamp_columns(self.layout.columns, vw);
        let dock = self.layout.dock.clone();
        let prefs = self.layout.home;
        let default_home = actions::is_default_home();
        let header = |s: &'static str| div().px_4().pt_4().pb_1().text_size(px(10.0)).text_color(c(t.accent())).child(s);
        let row = |id: &'static str, title: String, value: String| {
            div()
                .id(id)
                .min_h(px(48.0))
                .px_4()
                .flex()
                .items_center()
                .gap_3()
                .active(|d| d.bg(c(popup::muted(&t))))
                .child(div().flex_1().overflow_hidden().whitespace_nowrap().text_color(c(t.text())).child(title))
                .child(div().text_color(c(t.text_dim())).child(value))
        };
        let step = |id: &'static str, label: &'static str| {
            div().id(id).size(px(48.0)).flex().items_center().justify_center().text_size(px(24.0)).text_color(c(t.text())).child(label)
        };
        let stepper = |idt: &'static str, title: &'static str, val: String, minus: &'static str, plus: &'static str| {
            div().min_h(px(48.0)).px_4().flex().items_center().gap_1()
                .child(div().flex_1().text_color(c(t.text())).child(title))
                .child(step(minus, "−"))
                .child(div().id(idt).w(px(48.0)).flex().justify_center().text_color(c(t.text())).child(val))
                .child(step(plus, "+"))
        };
        let toggle = |b: bool| if b { "On".to_string() } else { "Off".to_string() };
        let hidden = self.config.search.hidden.clone();
        let label_of = |h: &str| {
            self.apps.iter().find(|a| a.id.0 == h || a.id.package() == h).map(|a| a.label.clone()).unwrap_or_else(|| h.to_string())
        };
        let mut list = div()
            .id("settings-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .child(header("GRID"))
            .child({
                let s = stepper("cols-val", "Grid columns", if cols == fit { format!("{cols} (Fit)") } else { cols.to_string() }, "cols-", "cols+");
                s.on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, w, cx| {
                    let vw: f32 = w.viewport_size().width.into();
                    let x: f32 = e.position.x.into();
                    let cur = lay::clamp_columns(v.layout.columns, vw);
                    // Left button (−) vs right button (+) by tap position.
                    let want = if x > vw - 64.0 { cur + 1 } else if x > vw - 160.0 && x < vw - 112.0 { cur.saturating_sub(1) } else { return };
                    let want = lay::clamp_columns(want, vw);
                    if want != cur {
                        v.set_columns(want, cx);
                        cx.notify();
                    }
                }))
            })
            .child(header("DOCK"))
            .child(
                stepper("dock-i-val", "Icons per row", dock.icons_per_row.to_string(), "dock-i-", "dock-i+").on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |v, e: &MouseUpEvent, w, cx| {
                        let vw: f32 = w.viewport_size().width.into();
                        let x: f32 = e.position.x.into();
                        let d = v.layout.dock.clone();
                        let want = if x > vw - 64.0 { (d.icons_per_row + 1).min(lay::fit_dock_icons(vw)) } else if x > vw - 160.0 && x < vw - 112.0 { d.icons_per_row.saturating_sub(1).max(lay::MIN_DOCK_ICONS) } else { return };
                        if want != d.icons_per_row {
                            v.set_dock(want, d.rows, cx);
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                stepper("dock-r-val", "Rows", dock.rows.to_string(), "dock-r-", "dock-r+").on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |v, e: &MouseUpEvent, w, cx| {
                        let vw: f32 = w.viewport_size().width.into();
                        let x: f32 = e.position.x.into();
                        let d = v.layout.dock.clone();
                        let want = if x > vw - 64.0 { (d.rows + 1).min(*lay::DOCK_ROWS.end()) } else if x > vw - 160.0 && x < vw - 112.0 { d.rows.saturating_sub(1).max(*lay::DOCK_ROWS.start()) } else { return };
                        if want != d.rows {
                            v.set_dock(d.icons_per_row, want, cx);
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(header("GESTURES & FEEDBACK"))
            .child(row("set-haptics", "Haptics".into(), toggle(prefs.haptics)).on_click(cx.listener(|v, _, _w, cx| {
                v.layout.home.haptics = !v.layout.home.haptics;
                v.save_layout(cx);
                cx.notify();
            })))
            .child(row("set-swipe", "Swipe up for app drawer".into(), toggle(prefs.swipe_drawer)).on_click(cx.listener(|v, _, _w, cx| {
                v.layout.home.swipe_drawer = !v.layout.home.swipe_drawer;
                v.save_layout(cx);
                cx.notify();
            })))
            .child(row("set-rail", "A–Z rail in drawer".into(), toggle(prefs.rail)).on_click(cx.listener(|v, _, _w, cx| {
                v.layout.home.rail = !v.layout.home.rail;
                v.save_layout(cx);
                cx.notify();
            })))
            .child(row("set-notif", "Swipe down for notifications".into(), toggle(prefs.swipe_down_notifications)).on_click(cx.listener(|v, _, _w, cx| {
                v.layout.home.swipe_down_notifications = !v.layout.home.swipe_down_notifications;
                v.save_layout(cx);
                cx.notify();
            })))
            .child(row("set-newapps", "Add new apps to Home screen".into(), toggle(prefs.add_new_apps)).on_click(cx.listener(|v, _, _w, cx| {
                v.layout.home.add_new_apps = !v.layout.home.add_new_apps;
                v.save_layout(cx);
                cx.notify();
            })))
            .child(row("set-shape", "Icon shape".into(), ["System", "Circle", "Squircle", "Rounded", "Square", "Teardrop"][prefs.icon_shape.min(5) as usize].into()).on_click(cx.listener(|v, _, _w, cx| {
                v.shape_picker = true;
                cx.notify();
            })))
            .child(header("GRAPHENEOS"))
            .child(row("set-recordings", "Call recordings".into(), "›".into()).on_click(cx.listener(|v, _, _w, cx| {
                v.settings_open = false;
                v.rec_open(cx);
                v.rec_from_settings();
                cx.notify();
            })))
            .child(header("DEFAULT HOME"))
            .child(
                row("set-default", "Set Tang as default home".into(), if default_home { "✓ Default".into() } else { "Set…".into() })
                    .on_click(cx.listener(|_v, _, _w, cx| {
                        actions::request_default_home();
                        cx.notify();
                    })),
            )
            .child(header("HIDDEN APPS"));
        if hidden.is_empty() {
            list = list.child(div().px_4().py_3().text_size(px(12.0)).text_color(c(t.text_dim())).child("No hidden apps. Long-press an app → Hide."));
        }
        for (n, h) in hidden.iter().enumerate() {
            let entry = h.clone();
            list = list.child(
                div().id(("hidden", n)).min_h(px(48.0)).px_4().flex().items_center().gap_3()
                    .child(div().flex_1().overflow_hidden().whitespace_nowrap().text_color(c(t.text())).child(label_of(h)))
                    .child(
                        div().id(("unhide", n)).px_3().py_2().rounded(px(16.0)).bg(c(popup::muted(&t))).text_color(c(t.text())).child("Unhide")
                            .on_click(cx.listener(move |v, _, _w, cx| {
                                v.unhide(&entry);
                                cx.notify();
                            })),
                    ),
            );
        }
        list = list.child(div().h(px(24.0 + bottom)).flex_none());
        div()
            .id("settings")
            .absolute()
            .inset_0()
            .occlude()
            .bg(c(t.surface()))
            .pt(px(top))
            .flex()
            .flex_col()
            .child(
                div().h(px(48.0)).px_2().flex().items_center().gap_2().flex_none()
                    .child(
                        div().id("settings-back").size(px(48.0)).flex().items_center().justify_center().text_size(px(24.0)).text_color(c(t.text())).child("←")
                            .on_click(cx.listener(|v, _, _w, cx| {
                                v.settings_open = false;
                                cx.notify();
                            })),
                    )
                    .child(div().text_size(px(20.0)).text_color(c(t.text())).child("Home settings")),
            )
            .child(list)
            .into_any_element()
    }

    fn confirm_columns_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.pending_cols.as_ref()?;
        let t = self.themes.active();
        let n = p.overflow.dropped.len();
        let names: Vec<String> = p
            .overflow
            .dropped
            .iter()
            .filter_map(|it| match it {
                Item::App(id) => self.by_id.get(id).map(|&i| self.apps[i].label.clone()),
                Item::Folder(f) => Some(f.clone()),
                Item::Shortcut(sc) => Some(sc.label.clone()),
            })
            .collect();
        Some(
            div()
                .id("confirm-cols")
                .absolute()
                .inset_0()
                .occlude()
                .bg(ca(launcher_theme::Rgb(0), 0x80))
                .flex()
                .flex_col()
                .justify_end()
                .child(
                    tang_ui::card(t)
                        .m_3()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(div().text_size(px(18.0)).text_color(c(t.text())).child(format!("Unpin {n} app{}?", if n == 1 { "" } else { "s" })))
                        .child(div().text_size(px(12.0)).text_color(c(t.text_dim())).child(format!("They stay in the drawer. {}", names.join(", "))))
                        .child(
                            div().flex().justify_end().gap_2()
                                .child(div().id("cols-cancel").px_4().py_2().text_color(c(t.text())).child("Cancel").on_click(cx.listener(|v, _, _w, cx| {
                                    v.pending_cols = None;
                                    cx.notify();
                                })))
                                .child(
                                    div().id("cols-ok").px_4().py_2().rounded(px(16.0)).bg(c(t.accent())).text_color(c(t.bg())).child("Unpin")
                                        .on_click(cx.listener(|v, _, _w, cx| {
                                            if let Some(p) = v.pending_cols.take() {
                                                let ws = v.layout.default_workspace();
                                                v.layout.workspaces[ws].cells = p.overflow.kept;
                                                v.layout.columns = p.cols;
                                                v.save_layout(cx);
                                            }
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Crash-loop fallback: an alphabetical list that only launches apps.
    fn safe_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.themes.active().clone();
        let scale = window.scale_factor();
        let [top, _, _, _, _] = self.insets.map(|v| v / scale);
        let bottom = self.bottom_inset(scale);
        let entries = drw::entries(&self.apps, "", false, |a| self.config.search.is_hidden(&a.id));
        let rows: Vec<AnyElement> = entries
            .iter()
            .map(|&i| {
                let id = self.apps[i].id.clone();
                div()
                    .id(("safe", i))
                    .h(px(ROW_H))
                    .px_4()
                    .flex()
                    .items_center()
                    .text_color(c(t.text()))
                    .child(self.apps[i].label.clone())
                    .on_click(cx.listener(move |v, e: &gpui::ClickEvent, w, cx| {
                        let width: f32 = w.viewport_size().width.into();
                        v.launch_id(&id, e.position().y.into(), w.scale_factor(), width, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .id("root")
            .size_full()
            .bg(c(t.bg()))
            .pt(px(top))
            .pb(px(bottom))
            .flex()
            .flex_col()
            .child(
                div().p_4().flex().flex_col().gap_2().text_color(c(t.text()))
                    .child("Tang hit a crash loop, so this is the plain app list.")
                    .child(
                        div().id("safe-retry").px_4().py_2().rounded(px(16.0)).bg(c(t.accent())).text_color(c(t.bg())).child("Try the normal home")
                            .on_click(cx.listener(|v, _, _w, cx| {
                                v.safe_mode = false;
                                let _ = launcher_core::config::save(&v.paths.guard, &launcher_core::guard::Guard::default());
                                cx.notify();
                            })),
                    ),
            )
            .child(div().id("safe-list").flex_1().min_h_0().overflow_y_scroll().children(rows))
    }

    fn apply_icon_shape(&mut self, shape: u8, cx: &mut Context<Self>) {
        if self.layout.home.icon_shape == shape {
            return;
        }
        self.layout.home.icon_shape = shape;
        self.save_layout(cx);
        actions::set_icon_shape(shape);
        // Redraw every icon with the new mask (the cache key includes it).
        self.icons.clear();
        self.last_icon_query = None;
        self.drawer_icons_requested = false;
        self.rebuild(false);
    }

    /// Icon shape picker (Pixel: Wallpaper & style → Icon shape).
    fn shape_picker_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shape_picker {
            return None;
        }
        let t = self.themes.active();
        const SHAPES: [(&str, f32); 6] = [("System", -1.0), ("Circle", 0.5), ("Squircle", 0.36), ("Rounded", 0.22), ("Square", 0.06), ("Teardrop", -2.0)];
        let cur = self.layout.home.icon_shape;
        let opts: Vec<AnyElement> = SHAPES
            .iter()
            .enumerate()
            .map(|(n, (name, r))| {
                let s = 48.0;
                let swatch = div().size(px(s)).bg(c(t.accent()));
                let swatch = match *r {
                    x if x == -2.0 => swatch.rounded_tl(px(s / 2.0)).rounded_tr(px(s / 2.0)).rounded_bl(px(s / 2.0)).rounded_br(px(s * 0.12)),
                    x if x < 0.0 => swatch.rounded(px(s * 0.3)).opacity(0.6),
                    x => swatch.rounded(px(s * x)),
                };
                let on = cur as usize == n;
                div()
                    .id(("shape", n))
                    .w(px(96.0))
                    .py_2()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .rounded(px(12.0))
                    .when(on, |d| d.bg(c(popup::muted(t))))
                    .child(swatch)
                    .child(div().text_size(px(10.0)).text_color(c(t.text())).child(*name))
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        v.apply_icon_shape(n as u8, cx);
                        v.shape_picker = false;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .id("shape-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .bg(ca(launcher_theme::Rgb(0), 0x60))
                .flex()
                .flex_col()
                .justify_end()
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    v.shape_picker = false;
                    cx.notify();
                }))
                .child(
                    tang_ui::card(t)
                        .id("shape-card")
                        .m_3()
                        .p_3()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().px_2().text_color(c(t.text())).child("Icon shape"))
                        .child(div().flex().flex_wrap().justify_center().children(opts)),
                )
                .into_any_element(),
        )
    }

    fn drawer_open(&self) -> bool {
        self.drawer.pos > 0.001 || self.drawer.target > 0.0
    }

    /// Closing keeps the query: the pill carries it back to search.
    fn close_drawer(&mut self) {
        self.drawer = Spring::new(self.drawer.pos, self.drawer.vel, 0.0);
        self.pinned_grid = None;
        self.scrub = None;
        self.sheet = None;
    }

    fn drawer_entries(&self) -> Vec<usize> {
        let cfg = &self.config.search;
        drw::entries(&self.apps, &self.query, cfg.t9, |a| cfg.is_hidden(&a.id) || a.locked_away())
    }

    /// One pan step on the sheet (opening from home or closing from the top).
    /// Returns whether the event was consumed.
    fn sheet_pan(&mut self, e: &ScrollWheelEvent, vh: f32, opening: bool) -> bool {
        if self.sheet_ignore == Some(e.position) {
            // Post-release momentum of the pan that already decided; the grid
            // under it must not scroll either.
            if let Some(o) = self.pinned_grid {
                self.drawer_scroll.set_offset(o);
            }
            if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.sheet_ignore = None;
                self.pinned_grid = None;
            }
            return true;
        }
        self.sheet_ignore = None;
        let dy: f32 = e.delta.pixel_delta(px(16.0)).y.into();
        if self.sheet.is_none() {
            // A new pan: opening needs a start above the gesture inset and a
            // first move upward; closing a first move downward.
            let y: f32 = e.position.y.into();
            if (opening && (dy >= 0.0 || y > vh - self.gesture_bottom)) || (!opening && dy <= 0.0) {
                return false;
            }
            self.sheet = Some(SheetTrack { start: e.position, base: self.drawer.pos, accum: 0.0, samples: Default::default() });
            self.pinned_grid = Some(if opening { gpui::Point::default() } else { self.drawer_scroll.offset() });
        }
        if let Some(o) = self.pinned_grid {
            // Pan steps landing on the drawer also reach its grid first.
            self.drawer_scroll.set_offset(o);
        }
        let Some(t) = &mut self.sheet else { return false };
        if t.start != e.position {
            // A different pan: settle this one where it is closest.
            let pos = self.drawer.pos;
            self.drawer = Spring::new(pos, 0.0, if pos > 0.5 { 1.0 } else { 0.0 });
            self.sheet = None;
            self.pinned_grid = None;
            return false;
        }
        let now = Instant::now();
        t.accum += dy;
        t.samples.push_back((now, dy));
        while t.samples.front().is_some_and(|(at, _)| now.duration_since(*at) > Duration::from_millis(100)) {
            t.samples.pop_front();
        }
        // Finger up (dy < 0) opens: the sheet tracks it 1:1.
        let pos = (t.base - t.accum / vh).clamp(0.0, 1.0);
        self.drawer = Spring::new(pos, 0.0, pos);
        if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            let span = t.samples.front().map(|(at, _)| now.duration_since(*at).as_secs_f32()).unwrap_or(0.0).max(0.016);
            let v_px = -t.samples.iter().map(|(_, d)| d).sum::<f32>() / span;
            let open = motion::should_open(pos, v_px, self.fling.max(50.0));
            self.drawer = Spring::new(pos, v_px / vh, if open { 1.0 } else { 0.0 });
            if open {
                self.buzz(actions::Haptic::ClockTick);
            }
            self.sheet = None;
            self.sheet_ignore = Some(e.position);
        }
        true
    }

    fn rail_scrub(&mut self, y: f32, sections: &[(char, usize)], cols: usize) {
        let (_, top, bottom) = self.rail;
        let c = drw::rail_letter(y - top, (bottom - top).max(1.0));
        if self.scrub.as_ref().is_some_and(|s| s.letter == c) {
            return;
        }
        if let Some(s) = &mut self.scrub {
            s.letter = c;
        }
        if let Some(k) = drw::scroll_target(sections, c) {
            self.drawer_scroll.scroll_to_top_of_item(k / cols.max(1) + self.suggest_rows);
        }
        self.buzz(actions::Haptic::ClockTick);
    }

    /// The drawer sheet: filter pill, A–Z grid, rail. `p` = open progress.
    fn drawer_view(&mut self, vw: f32, vh: f32, top: f32, bottom: f32, left: f32, right: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        const RAIL_W: f32 = 32.0;
        let gw = vw - left - right - RAIL_W;
        let cols = lay::clamp_columns(self.layout.columns, gw + 24.0);
        let cell_w = (gw - 12.0) / cols as f32;
        let icon = lay::grid_icon(cell_w);
        let labels = cell_w >= 40.0;
        let entries = self.drawer_entries();
        let sections = drw::sections(&self.apps, &entries);
        if !self.drawer_icons_requested && self.icon_px > 0 {
            self.drawer_icons_requested = true;
            let keys: Vec<IconKey> = entries
                .iter()
                .filter(|&&i| !self.icons.contains_key(&self.apps[i].id))
                .map(|&i| IconKey::new(&self.raw[i], self.icon_px))
                .collect();
            self.worker.request(keys, true);
        }
        let first_of: std::collections::HashMap<usize, char> = sections.iter().map(|(c, k)| (*k, *c)).collect();
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.query.is_empty() {
            // Pixel's suggested-apps row: most used right now.
            let now = now();
            let mut top: Vec<usize> = entries.iter().copied().filter(|&i| self.state.usage.score(&self.apps[i].id, now) > 0.0).collect();
            top.sort_by(|a, b| {
                let (sa, sb) = (self.state.usage.score(&self.apps[*a].id, now), self.state.usage.score(&self.apps[*b].id, now));
                sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
            });
            top.truncate(cols as usize);
            if !top.is_empty() {
                let mut row = div().flex().flex_none().pb_2();
                for (j, &i) in top.iter().enumerate() {
                    let item = Item::App(self.apps[i].id.clone());
                    row = row.child(
                        div().w(px(cell_w)).flex().flex_col().items_center().child(div().h(px(16.0)))
                            .child(self.tile(("suggest", j), &item, lay::Source::External, icon, cell_w, labels, cx)),
                    );
                }
                rows.push(row.into_any_element());
                rows.push(div().mx_3().mb_2().h(px(1.0)).flex_none().bg(ca(t.text(), 0x30)).into_any_element());
            }
        }
        self.suggest_rows = rows.len();
        for (r, chunk) in entries.chunks(cols as usize).enumerate() {
            let mut row = div().flex().flex_none().pb_2();
            for (j, &i) in chunk.iter().enumerate() {
                let k = r * cols as usize + j;
                let letter = first_of.get(&k).copied();
                let item = Item::App(self.apps[i].id.clone());
                row = row.child(
                    div()
                        .w(px(cell_w))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div().h(px(16.0)).text_size(px(10.0)).font_weight(gpui::FontWeight::BOLD).text_color(c(t.accent()))
                                .children(letter.map(|l| l.to_string())),
                        )
                        .child(self.tile(("drawer", k), &item, lay::Source::External, icon, cell_w, labels, cx)),
                );
            }
            rows.push(row.into_any_element());
        }
        let pill_h = SEARCH_H + SEARCH_MT + 8.0;
        let grid_top = top + pill_h;
        self.rail = (vw - right - RAIL_W, grid_top + 8.0, vh - bottom - 16.0);
        let present: std::collections::HashSet<char> = sections.iter().map(|(c, _)| *c).collect();
        let scrub_letter = self.scrub.as_ref().map(|s| s.letter);
        let fade = |a: u8| ca(t.surface(), a);
        let empty = entries.is_empty();
        let filter_q = self.query.clone();
        let sections_rail = sections.clone();
        let sections_tap = sections.clone();
        let cols_u = cols as usize;
        let rail_top = self.rail.1;
        div()
            .id("drawer")
            .absolute()
            .left_0()
            .right_0()
            .top(px(vh * (1.0 - self.drawer.pos)))
            .h(px(vh))
            .bg(c(t.surface()))
            .rounded_t(px(24.0 * (1.0 - self.drawer.pos)))
            .occlude()
            .pt(px(top))
            .pl(px(left))
            .pr(px(right))
            .flex()
            .flex_col()
            // Swipe down at the top of the grid (or on the pill) closes.
            .on_scroll_wheel(cx.listener(move |v, e: &ScrollWheelEvent, w, cx| {
                let vh: f32 = w.viewport_size().height.into();
                let at_top = f32::from(v.drawer_scroll.offset().y) >= -0.5;
                if (v.sheet.is_some() || v.sheet_ignore == Some(e.position) || at_top) && v.scrub.is_none() && v.sheet_pan(e, vh, false) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            // Slot for the shared search pill, which is drawn above the drawer
            // (render, "search") and rides this slot once the sheet catches it.
            .child(div().id("drawer-pill-slot").flex_none().mt(px(SEARCH_MT)).mb_2().h(px(SEARCH_H)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("drawer-grid")
                            .size_full()
                            .pl_3()
                            .pr(px(RAIL_W))
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&self.drawer_scroll)
                            .children(rows)
                            .child(div().h(px(48.0 + bottom)).flex_none()),
                    )
                    .when(empty, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(48.0))
                                .left_0()
                                .right_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_3()
                                .text_color(c(t.text()))
                                .child("No apps match")
                                .child(
                                    div()
                                        .id("drawer-web")
                                        .px_4()
                                        .py_2()
                                        .rounded(px(18.0))
                                        .bg(c(t.accent()))
                                        .text_color(c(t.bg()))
                                        .child("Search the web ↗")
                                        .on_click(cx.listener(move |v, _, _w, cx| {
                                            actions::web_search(&filter_q);
                                            v.hide_keyboard();
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    // Smooth bottom fade.
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .flex()
                            .flex_col()
                            .children([0x10u8, 0x30, 0x60, 0x90, 0xc0, 0xe8].map(|a| div().h(px(6.0)).bg(fade(a)))),
                    )
                    // A–Z rail in its own gutter.
                    .when(self.layout.home.rail, |d| d.child(
                        div()
                            .id("drawer-rail")
                            .absolute()
                            .top_2()
                            .bottom(px(16.0 + bottom))
                            .right_0()
                            .w(px(RAIL_W))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .items_center()
                            .text_size(px(10.0))
                            .children(drw::RAIL.iter().map(|l| {
                                let on = present.contains(l);
                                div().text_color(if on { c(t.text()) } else { ca(t.text(), 0x50) }).child(l.to_string())
                            }))
                            .on_scroll_wheel(cx.listener(move |v, e: &ScrollWheelEvent, _w, cx| {
                                if v.sheet.is_some() || v.sheet_ignore == Some(e.position) {
                                    // A sheet pan that slid under the rail: not a scrub.
                                    return;
                                }
                                cx.stop_propagation();
                                if v.rail_ignore == Some(e.position) {
                                    if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                                        v.rail_ignore = None;
                                    }
                                    return;
                                }
                                let dy: f32 = e.delta.pixel_delta(px(16.0)).y.into();
                                let y0: f32 = e.position.y.into();
                                let s = v.scrub.get_or_insert(Scrub { start_y: y0, accum: 0.0, letter: ' ' });
                                // Pans report their start; a scroll *down* of content is a finger moving down.
                                s.accum += dy;
                                let y = s.start_y + s.accum;
                                v.rail_scrub(y, &sections_rail, cols_u);
                                if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                                    v.scrub = None;
                                    v.rail_ignore = Some(e.position);
                                }
                                cx.notify();
                            }))
                            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, _w, cx| {
                                v.scrub = Some(Scrub { start_y: 0.0, accum: 0.0, letter: ' ' });
                                v.rail_scrub(e.position.y.into(), &sections_tap, cols_u);
                                v.scrub = None;
                                cx.notify();
                            })),
                    ))
                    .children(scrub_letter.map(|l| {
                        div()
                            .absolute()
                            .right(px(RAIL_W + 12.0))
                            .top(px(((self.scrub.as_ref().map_or(0.0, |s| s.start_y + s.accum)) - rail_top).max(0.0)))
                            .size(px(48.0))
                            .rounded(px(24.0))
                            .bg(c(t.accent()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(24.0))
                            .text_color(c(t.bg()))
                            .child(l.to_string())
                    })),
            )
            .into_any_element()
    }

    /// Dense-grid preview follows the finger between apps; lift opens.
    fn preview_at(&mut self, p: gpui::Point<gpui::Pixels>, lift: bool, cancel: bool, cx: &mut Context<Self>) {
        if cancel {
            self.preview = None;
            return;
        }
        let under = self.tile_bounds.borrow().iter().rev().find(|(b, _)| b.contains(&p)).map(|(_, id)| id.clone());
        let Some((cur, _)) = self.preview.clone() else { return };
        let now = under.unwrap_or(cur.clone());
        if now != cur {
            self.buzz(actions::Haptic::ClockTick);
        }
        if lift {
            self.preview = None;
            launch_from(self, &now, p, cx);
        } else {
            self.preview = Some((now, p));
        }
    }

    fn preview_view(&self) -> Option<AnyElement> {
        let (id, p) = self.preview.as_ref()?;
        let t = self.themes.active();
        let &i = self.by_id.get(id)?;
        let size = 48.0;
        let icon = match self.icons.get(id) {
            Some((_, image)) => img(image.clone()).size(px(size)).into_any_element(),
            None => tang_ui::letter_tile(t, size, &self.apps[i].label).into_any_element(),
        };
        Some(
            tang_ui::card(t)
                .absolute()
                .left(p.x - px(80.0))
                .top(p.y - px(144.0))
                .w(px(160.0))
                .p_3()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(icon)
                .child(div().text_size(px(12.0)).text_color(c(t.text())).child(self.apps[i].label.clone()))
                .into_any_element(),
        )
    }

    /// Outline of where the lifted icon would land (cell or dock slot).
    fn drop_hint(&self) -> Option<AnyElement> {
        let d = self.drag.as_ref().filter(|d| d.lifted)?;
        let t = self.themes.active();
        let g = self.geo;
        let (x, y, w, h) = match self.target_at(d.pos) {
            lay::Target::Home(p) => {
                let ws = self.layout.default_workspace();
                let mut cells = self.layout.workspaces[ws].cells.clone();
                if let lay::Source::Home(from) = &d.from {
                    cells.retain(|c| c.pos() != *from);
                }
                let free = lay::nearest_free(&cells, g.cols, g.rows, p)?;
                (g.x0 + free.col as f32 * g.cell_w, g.grid_y0 + free.row as f32 * g.cell_h, g.cell_w, g.cell_h)
            }
            lay::Target::Dock(i) => {
                let ipr = self.layout.dock.icons_per_row as usize;
                let (r, k) = (i / ipr, i % ipr);
                (g.x0 + k as f32 * g.slot_w, g.dock_bottom - (r as f32 + 1.0) * g.dock_row_h, g.slot_w, g.dock_row_h)
            }
            lay::Target::Outside => return None,
        };
        Some(
            div()
                .absolute()
                .left(px(x + 2.0))
                .top(px(y + 2.0))
                .w(px(w - 4.0))
                .h(px(h - 4.0))
                .rounded(px(16.0))
                .border_2()
                .border_color(ca(t.accent(), 0xc0))
                .bg(ca(t.accent(), 0x30))
                .into_any_element(),
        )
    }

    /// The lifted icon under the finger.
    fn drag_overlay(&self) -> Option<AnyElement> {
        let d = self.drag.as_ref().filter(|d| d.lifted)?;
        let id = match &d.item {
            Item::App(id) => id,
            Item::Shortcut(sc) => &sc.app,
            Item::Folder(_) => return None,
        };
        let size = lay::snap_size(lay::grid_icon(self.geo.cell_w.max(48.0)) * 1.2);
        let el = match self.icons.get(id) {
            Some((_, image)) => img(image.clone()).size(px(size)).into_any_element(),
            None => {
                let label = self.by_id.get(id).map(|&i| self.apps[i].label.clone()).unwrap_or_default();
                tang_ui::letter_tile(self.themes.active(), size, &label).into_any_element()
            }
        };
        Some(
            div()
                .absolute()
                .left(d.pos.x - px(size / 2.0))
                .top(d.pos.y - px(size * 0.9))
                .size(px(size))
                .opacity(0.9)
                .child(el)
                .into_any_element(),
        )
    }

    fn hits(&self) -> Vec<AnyHit> {
        if self.query.trim().is_empty() {
            return vec![];
        }
        let mut h = search_all_with(&self.apps, &self.query, &self.state.usage, now(), &self.config.search, self.profile_facts);
        h.truncate(self.config.search.max_results);
        h
    }

    fn show_keyboard(&mut self) {
        self.keyboard = true;
        gpui_mobile::set_text_input_callback(Some(Box::new(|t: &str| PENDING.lock().unwrap().push(t.to_string()))));
        gpui_mobile::show_keyboard_with_type(match self.kb_mode {
            KeyboardMode::Text => gpui_mobile::KeyboardType::Default,
            KeyboardMode::T9 => gpui_mobile::KeyboardType::Phone,
        });
    }

    /// Switch text keyboard <-> phone keypad; remembered in state.toml.
    fn toggle_keyboard(&mut self, cx: &mut Context<Self>) {
        self.kb_mode = self.kb_mode.toggled();
        self.pill.mode_seq += 1;
        self.state.keyboard = Some(self.kb_mode);
        self.save_state(cx);
        self.show_keyboard();
    }

    /// Start the close animation. Returns whether a menu was open.
    fn close_menu(&mut self) -> bool {
        match &mut self.menu {
            Some(m) if m.closing.is_none() => {
                m.closing = Some(Instant::now());
                true
            }
            _ => false,
        }
    }

    fn menu_open(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| m.closing.is_none())
    }

    fn open_menu(&mut self, id: AppId, y: f32, cx: &mut Context<Self>) {
        let Some(&i) = self.by_id.get(&id) else { return };
        // Feedback first: the binder calls below can be slow when system_server is busy.
        self.buzz(actions::Haptic::LongPress);
        let raw = self.raw[i].clone();
        let mut shortcuts = actions::shortcuts(&raw);
        shortcuts.truncate(launcher_core::menu::MAX_SHORTCUTS);
        let facts = MenuFacts {
            system: raw.flags & launcher_android_bridge::raw::FLAG_SYSTEM != 0,
            can_uninstall: actions::can_uninstall(&raw),
            shortcuts: shortcuts.len(),
        };
        log::info!("menu {}: {facts:?}", id.0);
        let opened = Instant::now();
        let icons = vec![None; shortcuts.len()];
        if !shortcuts.is_empty() {
            // Shortcut icons (several IPCs + bitmap draws each) load off the UI thread.
            let icon_px = (popup::SHORTCUT_ICON * self.icon_px as f32 / ICON).round().max(1.0) as u32;
            let ids: Vec<String> = shortcuts.iter().map(|s| s.id.clone()).collect();
            let task = cx.background_executor().spawn(async move {
                ids.iter().map(|s| actions::shortcut_icon(&raw, s, icon_px)).collect::<Vec<_>>()
            });
            let menu_id = id.clone();
            cx.spawn(async move |this, cx| {
                let loaded = task.await;
                let _ = this.update(cx, |v, cx| {
                    let Some(m) = v.menu.as_mut().filter(|m| m.id == menu_id && m.opened == opened) else { return };
                    m.icons = loaded.into_iter().map(|i| i.and_then(to_render_image)).collect();
                    cx.notify();
                });
            })
            .detach();
        }
        let mut items = menu_items(facts);
        // Pin rows go right after Open / shortcuts.
        let at = items.iter().take_while(|i| i.is_row()).count();
        let mut pins = vec![];
        if self.layout.on_home(&id) || self.layout.in_dock(&id) {
            pins.push(MenuItem::Unpin);
        }
        if !self.layout.on_home(&id) {
            pins.push(MenuItem::AddHome);
        }
        if !self.layout.in_dock(&id) && self.layout.dock.has_room() {
            pins.push(MenuItem::AddDock);
        }
        items.splice(at..at, pins);
        self.menu = Some(Menu { id, y, x: None, items, shortcuts, icons, opened, layout: None, closing: None, perms_tab: false });
    }

    /// Add the app to `search.hidden`, editing config.toml in place.
    fn hide_app(&mut self, id: &AppId) {
        let path = self.paths.config.clone();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                log::error!("hide {}: read config.toml: {e}", id.0);
                return actions::toast("Couldn't hide: config.toml can't be read");
            }
        };
        match launcher_core::menu::add_hidden(&text, &id.0) {
            Ok(Some(new)) => {
                let tmp = launcher_core::config_tmp(&path);
                let r = std::fs::write(&tmp, new).and_then(|_| std::fs::rename(&tmp, &path));
                if let Err(e) = r {
                    let _ = std::fs::remove_file(&tmp);
                    log::error!("hide {}: write config.toml: {e}", id.0);
                    return actions::toast("Couldn't hide: config.toml can't be written");
                }
                log::info!("hidden from search: {}", id.0);
                self.reload_config_if_changed();
            }
            Ok(None) => {}
            Err(e) => {
                log::error!("hide {}: {e}", id.0);
                actions::toast(match e {
                    launcher_core::menu::HideError::Parse(_) => "Couldn't hide: fix the error in config.toml first",
                    launcher_core::menu::HideError::Unsafe => "Couldn't hide: add it to search.hidden in config.toml by hand",
                });
            }
        }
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
        // Paused / stopped profile: launching would fail. Every launch path
        // (results, home, dock, drawer) comes through here, so ask the system
        // to turn the profile back on instead; the app list refreshes when the
        // profile becomes available.
        // Listed as paused, or the profile stopped since the last listing
        // (live check; no broadcast covers that case).
        let live_paused = !raw.primary && !actions::profile_available(raw.serial);
        if live_paused && raw.flags & launcher_android_bridge::raw::FLAG_QUIET == 0 {
            self.apps_dirty = true;
            self.relist(cx);
        }
        if live_paused || raw.flags & launcher_android_bridge::raw::FLAG_QUIET != 0 {
            let ok = actions::unpause_profile(raw.serial);
            log::info!("launch {}: profile paused, requested unpause (accepted={ok})", id.0);
            self.menu = None;
            cx.notify();
            return;
        }
        let top = ((y_logical - ROW_H / 2.0) * scale) as i32;
        let bounds = [0, top, (width * scale) as i32, top + (ROW_H * scale) as i32];
        if actions::launch(&raw, bounds) {
            log::info!("launch {}", id.0);
            self.state.usage.record(id, now());
            self.save_state(cx);
            self.query.clear();
            self.pill.launch_seq += 1;
            self.menu = None;
            self.hide_keyboard();
            if self.drawer_open() {
                self.drawer = Spring::new(0.0, 0.0, 0.0);
                self.query.clear();
            }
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
            if self.rec_input(&t, cx) {
                continue;
            }
            if self.drawer_open() {
                let before = self.query.clone();
                match t.as_str() {
                    "\x08" => {
                        self.query.pop();
                    }
                    "\n" => {
                        if !self.query.is_empty() && self.drawer_entries().is_empty() {
                            self.pill.miss_seq += 1;
                        }
                        if let Some(&i) = self.drawer_entries().first() {
                            let id = self.apps[i].id.clone();
                            let y = self.first_row_y(window);
                            self.launch_id(&id, y, scale, width, cx);
                        }
                    }
                    s => self.query.push_str(s),
                }
                if self.query != before {
                    self.pill.key_seq += 1;
                    // Shake once, on the key that leaves the drawer empty.
                    if !self.query.is_empty() && self.drawer_entries().is_empty() {
                        let cfg = &self.config.search;
                        if before.is_empty() || !drw::entries(&self.apps, &before, cfg.t9, |a| cfg.is_hidden(&a.id)).is_empty() {
                            self.pill.miss_seq += 1;
                        }
                    }
                }
                self.drawer_scroll.set_offset(gpui::Point::default());
                continue;
            }
            let before = self.query.clone();
            match t.as_str() {
                "\x08" => {
                    self.query.pop();
                    self.close_menu();
                }
                "\n" => {
                    if !self.query.is_empty() && self.hits().is_empty() {
                        self.pill.miss_seq += 1;
                    }
                    match self.hits().first() {
                        Some(AnyHit::App(h)) => {
                            let id = self.apps[h.index].id.clone();
                            let y = self.first_row_y(window);
                            self.launch_id(&id, y, scale, width, cx);
                        }
                        Some(AnyHit::Setting(h)) => {
                            let id = settings_catalog().entries[h.index].id.clone();
                            self.launch_setting(&id);
                        }
                        Some(AnyHit::Action(h)) => self.run_profile_action(h.action),
                        None => {}
                    }
                }
                s => {
                    self.query.push_str(s);
                    self.close_menu();
                }
            }
            if self.query != before && !self.query.is_empty() {
                self.pill.key_seq += 1;
                // Shake once, on the key that leaves nothing to show.
                if self.hits().is_empty() {
                    let had = before.is_empty() || {
                        let now_q = std::mem::replace(&mut self.query, before.clone());
                        let had = !self.hits().is_empty();
                        self.query = now_q;
                        had
                    };
                    if had {
                        self.pill.miss_seq += 1;
                    }
                }
            } else if self.query != before {
                self.pill.key_seq += 1;
            }
        }
    }

    fn request_visible_icons(&mut self, hits: &[AnyHit]) {
        if self.icon_px == 0 || self.last_icon_query.as_deref() == Some(self.query.as_str()) {
            return;
        }
        self.last_icon_query = Some(self.query.clone());
        let keys: Vec<IconKey> = hits
            .iter()
            .filter_map(|h| match h {
                AnyHit::App(h) => Some(h),
                AnyHit::Setting(_) | AnyHit::Action(_) => None,
            })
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
            None => tang_ui::letter_tile(t, ICON, &app.label).into_any_element(),
        };
        // Touch long press is a GPUI gesture (LongPressEvent), not a timed
        // mouse press: listen for it over this row's visible bounds and claim it.
        let entity = cx.entity().downgrade();
        let lp_id = app.id.clone();
        let long_press = canvas(
            |_, _, _| {},
            move |bounds, _, window, _cx| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                let (entity, id) = (entity.clone(), lp_id.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    let opened = entity.update(cx, |v, cx| {
                        if v.menu_open() {
                            return false;
                        }
                        v.press = None;
                        if v.drag.is_none() {
                            v.drag = Some(Drag { item: Item::App(id.clone()), from: lay::Source::External, start: e.position, pos: e.position, lifted: false });
                        }
                        v.open_menu(id.clone(), bounds.center().y.into(), cx);
                        cx.notify();
                        true
                    });
                    if opened {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let pressed = self.menu.as_ref().is_some_and(|m| m.id == app.id);
        div()
            .id(("row", i))
            .relative()
            .h(px(ROW_H))
            .when(pressed, |d| d.mx_1().rounded(px(12.0)).bg(c(popup::muted(t))))
            .child(long_press)
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .text_size(px(16.0))
            .child(icon)
            .child(div().text_color(c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            .when(app.paused, |d| d.opacity(0.5))
            .children(app.work.then(|| tang_ui::tag(t, "work")))
            .children(app.paused.then(|| tang_ui::tag(t, "paused")))
            // Depends on Play services, which this profile doesn't have.
            .children(app.play_missing().then(|| tang_ui::tag(t, "needs Play")))
            .children(
                hit.reason
                    .as_ref()
                    .filter(|k| self.config.search.shows_reason(k))
                    // The profile is already shown as a tag; don't repeat it as the reason.
                    .filter(|k| k.source != launcher_core::Source::Profile)
                    .map(|k| div().min_w_0().overflow_hidden().whitespace_nowrap().text_size(px(12.0)).text_color(c(t.text_dim())).child(format!("· {}", k.text))),
            )
            // No Network: wifi-off at the right edge; its space is kept, the reason shrinks first.
            .children(app.offline().then(|| div().flex_none().ml_auto().size(px(16.0)).child(popup::glyph_at(popup::Glyph::WifiOff, c(t.text_dim()), 16.0))))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let id = app.id.clone();
                move |v, e: &MouseDownEvent, _w, _cx| {
                    // Touch taps arrive as a synthesized down/up on release;
                    // a held mouse (desktop) still opens the menu on release.
                    v.press = Some((id.clone(), Instant::now(), e.position.y.into()));
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener({
                let id = app.id.clone();
                move |v, e: &MouseUpEvent, w, cx| {
                    let Some((pid, at, y)) = v.press.take() else { return };
                    if pid != id {
                        return;
                    }
                    if at.elapsed() >= LONG_PRESS {
                        v.open_menu(id.clone(), y, cx);
                    } else {
                        let scale = w.scale_factor();
                        let width: f32 = w.viewport_size().width.into();
                        v.launch_id(&id, e.position.y.into(), scale, width, cx);
                    }
                    cx.notify();
                }
            }))
    }

    /// Open a catalog setting (with its fallback chain) and reset like an app launch.
    fn launch_setting(&mut self, id: &str) {
        match actions::launch_setting(id) {
            Some(opened) => {
                log::info!("launch setting {id} -> {opened}");
                self.query.clear();
                self.menu = None;
                self.press = None;
                self.hide_keyboard();
            }
            None => log::warn!("launch setting {id} failed"),
        }
    }

    /// Lock / unlock Private Space (quiet mode, allowed for the default
    /// launcher) or End session. No unprivileged logout API exists
    /// (`DevicePolicyManager.logoutUser` needs a device owner), so End session
    /// opens Settings → Multiple users, where the user switches / removes.
    fn run_profile_action(&mut self, a: ProfileAction) {
        match a {
            ProfileAction::LockPrivate | ProfileAction::UnlockPrivate => {
                let lock = a == ProfileAction::LockPrivate;
                let ok = actions::set_private_locked(lock);
                log::info!("private space lock={lock}: accepted={ok}");
                if ok && lock {
                    // Hide right away; the profile broadcast relists for real. An
                    // unlock waits for the credential prompt: PROFILE_AVAILABLE relists.
                    self.profile_facts.private = Some(lock);
                    for app in self.apps.iter_mut().filter(|a| a.private) {
                        app.paused = lock;
                    }
                    self.apps_dirty = true;
                }
                self.query.clear();
                self.menu = None;
                self.press = None;
                self.hide_keyboard();
            }
            ProfileAction::EndSession => {
                log::info!("end session: no unprivileged logout API; opening user settings");
                self.launch_setting("users");
            }
        }
    }

    /// A profile action result: lock glyph-free tile with the action's
    /// initial, title, and a "Settings ›" breadcrumb for End session.
    fn action_row(&self, hit: &ActionHit, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let action = hit.action;
        let label: SharedString = action.title().into();
        let highlights = label
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| hit.indices.contains(&(*ci as u32)))
            .map(|(_, (b, ch))| (b..b + ch.len_utf8(), HighlightStyle { color: Some(c(t.highlight()).into()), ..Default::default() }))
            .collect::<Vec<_>>();
        let tile = div()
            .size(px(ICON))
            .flex_none()
            .rounded(px(tang_ui::tokens::RADIUS_TILE))
            .bg(c(popup::muted(t)))
            .shadow(tang_ui::hard_shadow(t.text(), 2.0, 2.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(16.0))
            .text_color(c(t.text()))
            .child(if action == ProfileAction::EndSession { "⏻" } else { "P" });
        let key = format!("action:{action:?}");
        div()
            .id(SharedString::from(key.clone()))
            .relative()
            .h(px(ROW_H))
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .text_size(px(16.0))
            .child(tile)
            .children((action == ProfileAction::EndSession).then(|| div().flex_none().text_size(px(12.0)).text_color(c(t.text_dim())).child("Users ›")))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_color(c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let key = key.clone();
                move |v, e: &MouseDownEvent, _w, _cx| v.press = Some((launcher_core::AppId(key.clone()), Instant::now(), e.position.y.into()))
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, _: &MouseUpEvent, _w, cx| {
                let Some((pid, at, _)) = v.press.take() else { return };
                if v.menu_open() || pid.0 != key || at.elapsed() >= LONG_PRESS {
                    return;
                }
                v.run_profile_action(action);
                cx.notify();
            }))
    }

    /// A Settings-screen result: gear tile, title, dim "Parent ›" breadcrumb
    /// when it opens a parent screen, and a GrapheneOS tag. Tap opens it; no
    /// long-press menu.
    fn setting_row(&self, hit: &SettingHit, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let cat = settings_catalog();
        let e = &cat.entries[hit.index];
        let label: SharedString = e.title.clone().into();
        let highlights = label
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| hit.indices.contains(&(*ci as u32)))
            .map(|(_, (b, ch))| (b..b + ch.len_utf8(), HighlightStyle { color: Some(c(t.highlight()).into()), ..Default::default() }))
            .collect::<Vec<_>>();
        let tile = div()
            .size(px(ICON))
            .flex_none()
            .rounded(px(tang_ui::tokens::RADIUS_TILE))
            .bg(c(popup::muted(t)))
            .shadow(tang_ui::hard_shadow(t.text(), 2.0, 2.0))
            .flex()
            .items_center()
            .justify_center()
            .child(gear_glyph(c(t.text())));
        let id = e.id.clone();
        div()
            .id(SharedString::from(format!("setting-{}", e.id)))
            .relative()
            .h(px(ROW_H))
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .text_size(px(16.0))
            .child(tile)
            .children(cat.parent_label(e).map(|p| div().flex_none().text_size(px(12.0)).text_color(c(t.text_dim())).child(format!("{p} ›"))))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_color(c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            .children(e.grapheneos.then(|| tang_ui::tag(t, "GrapheneOS")))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let key = format!("setting:{id}");
                move |v, e: &MouseDownEvent, _w, _cx| v.press = Some((launcher_core::AppId(key.clone()), Instant::now(), e.position.y.into()))
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, _: &MouseUpEvent, _w, cx| {
                // Pair with this row's own mouse-down (like app rows): a scroll
                // or a press that started elsewhere clears/mismatches `press`.
                let Some((pid, at, _)) = v.press.take() else { return };
                if v.menu_open() || pid.0 != format!("setting:{id}") || at.elapsed() >= LONG_PRESS {
                    return;
                }
                v.launch_setting(&id);
                cx.notify();
            }))
    }

    /// Long-press popup for `m` (Pixel layout, Tang styling); `p` = open progress (0..1).
    /// Returns the card and the notch.
    fn menu_view(&self, m: &Menu, p: f32, vw: f32, vh: f32, top: f32, bottom: f32, inset_l: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.themes.active();
        let Some(&ai) = self.by_id.get(&m.id) else { return vec![] };
        let app_label = self.apps[ai].label.clone();
        let rows: Vec<&MenuItem> = m.items.iter().filter(|it| it.is_row()).collect();
        let width = (vw - 32.0 - inset_l).min(popup::MAX_W);
        let row_top = m.y - ROW_H / 2.0;
        let row_bottom = m.y + ROW_H / 2.0;
        // Safe area: below the status bar, above the keyboard/nav bar.
        let perms = self.apps[ai].perms.clone();
        let card_h = popup::tabbed_height(rows.len(), perms.len());
        let place = launcher_core::menu::place(row_top, row_bottom, top, vh - bottom, popup::GAP, card_h);

        // Scale + fade from the anchor: GPUI divs have no transform, so the
        // card grows from the row's side (offset + width) while fading in.
        let shrink = 1.0 - p;
        let slide = 12.0 * shrink;
        // Tiles: centre the card over the pressed icon, kept on screen.
        let left = match m.x {
            Some(x) => (x - width / 2.0).clamp(16.0 + inset_l, (vw - 16.0 - width).max(16.0 + inset_l)),
            None => 16.0 + inset_l,
        };
        let mut card = popup::card(t)
            .id("menu")
            .absolute()
            .left(px(left))
            .w(px(width * (0.92 + 0.08 * p)))
            .max_h(px(place.max_h.max(ROW_H)))
            // Fixed to the taller tab so switching tabs never moves the card.
            .h(px(card_h.min(place.max_h.max(ROW_H))))
            .opacity(p)
            .py(px(popup::PAD))
            .flex()
            .flex_col()
            // The card clips; only the rows list scrolls, so the header and
            // the action buttons stay visible however short the space is.
            .overflow_hidden()
            .occlude();
        card = if place.above {
            card.bottom(px(vh - row_top + popup::GAP - slide))
        } else {
            card.top(px(row_bottom + popup::GAP - slide))
        };

        card = card.child(
            div()
                .flex_none()
                .h(px(popup::HEADER_H))
                .px(px(16.0))
                .flex()
                .items_center()
                .text_size(px(10.0))
                .text_color(c(t.text_dim()))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(popup::small_caps(&app_label)),
        );
        card = card.child(self.menu_tabs(m.perms_tab, cx));

        let max_chars = ((width - 2.0 * popup::PAD - 24.0 - popup::SHORTCUT_ICON - 12.0) / 7.5) as usize;
        let mut list = div().id("menu-rows").flex_1().min_h_0().flex().flex_col().overflow_y_scroll();
        for (n, item) in rows.iter().enumerate() {
            let (icon, label): (AnyElement, SharedString) = match item {
                MenuItem::Open => (
                    div().size(px(popup::SHORTCUT_ICON)).flex().items_center().justify_center()
                        .child(popup::glyph(popup::Glyph::Open, c(t.text()))).into_any_element(),
                    "Open".into(),
                ),
                MenuItem::Shortcut(k) => {
                    let Some(s) = m.shortcuts.get(*k) else { continue };
                    let icon = match m.icons.get(*k).cloned().flatten() {
                        Some(im) => img(im).size(px(popup::SHORTCUT_ICON)).into_any_element(),
                        None => div()
                            .size(px(popup::SHORTCUT_ICON))
                            .rounded(px(popup::SHORTCUT_ICON))
                            .bg(c(popup::muted(t)))
                            .into_any_element(),
                    };
                    (icon, s.display_label(max_chars).to_string().into())
                }
                MenuItem::AddHome | MenuItem::AddDock | MenuItem::Unpin => (
                    div().size(px(popup::SHORTCUT_ICON)).flex().items_center().justify_center().text_color(c(t.text()))
                        .child(if matches!(item, MenuItem::Unpin) { "−" } else { "+" }).into_any_element(),
                    match item {
                        MenuItem::AddHome => "Add to home",
                        MenuItem::AddDock => "Add to dock",
                        _ => "Remove from home",
                    }
                    .into(),
                ),
                _ => continue,
            };
            let (id, y, item) = (m.id.clone(), m.y, (*item).clone());
            let sid = match &item {
                MenuItem::Shortcut(k) => m.shortcuts.get(*k).map(|s| s.id.clone()),
                _ => None,
            };
            // Long-press a shortcut row, then drag it out to pin it to home.
            let sc_drag = match (&item, &sid) {
                (MenuItem::Shortcut(k), Some(sid)) => m.shortcuts.get(*k).map(|sc| lay::PinnedShortcut { app: id.clone(), id: sid.clone(), label: sc.label.clone() }),
                _ => None,
            };
            let entity = cx.entity().downgrade();
            let sc_press = sc_drag.map(|sc| {
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let (entity, sc) = (entity.clone(), sc.clone());
                        window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                            if !phase.bubble() || e.phase != TouchPhase::Started || !bounds.contains(&e.start_position) {
                                return;
                            }
                            let Some(entity) = entity.upgrade() else { return };
                            entity.update(cx, |v, cx| {
                                v.buzz(actions::Haptic::LongPress);
                                v.drag = Some(Drag { item: Item::Shortcut(sc.clone()), from: lay::Source::External, start: e.position, pos: e.position, lifted: false });
                                cx.notify();
                            });
                            window.prevent_default();
                            cx.stop_propagation();
                        });
                    },
                )
                .absolute()
                .inset_0()
            });
            list = list.child(
                div()
                    .id(("menu-row", n))
                    .relative()
                    .children(sc_press)
                    .mx(px(popup::PAD))
                    .h(px(popup::ROW_H))
                    .px(px(8.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .text_size(px(12.0))
                    .rounded(px(popup::RADIUS - popup::PAD))
                    .active(|d| d.bg(c(popup::muted(t))))
                    .child(icon)
                    .child(div().flex_1().overflow_hidden().whitespace_nowrap().text_color(c(t.text())).child(label))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        let scale = w.scale_factor();
                        let width: f32 = w.viewport_size().width.into();
                        v.close_menu();
                        if matches!(item, MenuItem::AddHome | MenuItem::AddDock | MenuItem::Unpin) {
                            let (cols, rows) = v.home_dims;
                            let ok = match item {
                                MenuItem::AddHome => v.layout.pin_home(&id, cols.max(4), rows.max(1)),
                                MenuItem::AddDock => v.layout.pin_dock(&id),
                                _ => {
                                    v.layout.unpin(&id);
                                    true
                                }
                            };
                            if ok {
                                v.save_layout(cx);
                                v.query.clear();
                                v.hide_keyboard();
                            } else {
                                log::info!("pin {}: no room", id.0);
                            }
                            cx.notify();
                            return;
                        }
                        match &sid {
                            None => {
                                v.menu = None;
                                v.launch_id(&id, y, scale, width, cx);
                            }
                            Some(sid) => {
                                let Some(r) = v.by_id.get(&id).map(|&i| v.raw[i].clone()) else { return };
                                let top = ((y - ROW_H / 2.0) * scale) as i32;
                                let bounds = [0, top, (width * scale) as i32, top + (ROW_H * scale) as i32];
                                if actions::start_shortcut(&r, sid, bounds) {
                                    v.state.usage.record(&id, now());
                                    v.save_state(cx);
                                    v.query.clear();
                                    v.menu = None;
                                    v.hide_keyboard();
                                }
                            }
                        }
                        cx.notify();
                    })),
            );
        }

        if m.perms_tab {
            card = card.child(self.perm_list(m, &perms, cx));
        } else {
        card = card.child(list);
        card = card.child(div().flex_none().mx(px(16.0)).my(px(popup::PAD / 2.0)).h(px(1.0)).bg(ca(t.text(), 0x40)));
        }

        let buttons = m.items.iter().filter(|it| !it.is_row()).enumerate().map(|(n, item)| {
            let (glyph, _label) = match item {
                MenuItem::AppInfo => (popup::Glyph::Info, "App info"),
                MenuItem::Uninstall => (popup::Glyph::Uninstall, "Uninstall"),
                _ => (popup::Glyph::Hide, "Hide"),
            };
            let (id, item) = (m.id.clone(), item.clone());
            div()
                .id(("menu-btn", n))
                .flex_none()
                .child(
                    popup::round_button(t)
                        .child(div().size_full().rounded(px(popup::BUTTON)).bg(popup::tint(t)).flex().items_center().justify_center()
                            .child(popup::glyph(glyph, c(t.text())))),
                )
                .active(|d| d.opacity(0.7))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.close_menu();
                    let raw = v.by_id.get(&id).map(|&i| v.raw[i].clone());
                    match (&item, raw) {
                        (MenuItem::AppInfo, Some(r)) => actions::app_info(&r),
                        (MenuItem::Uninstall, Some(r)) => actions::uninstall(&r),
                        (MenuItem::Hide, _) => {
                            v.menu = None;
                            v.hide_app(&id);
                        }
                        _ => {}
                    }
                    cx.notify();
                }))
        });
        let buttons = buttons.collect::<Vec<_>>();
        if !m.perms_tab {
            card = card.child(div().flex().flex_none().gap_3().px(px(popup::PAD + 4.0)).pt(px(popup::PAD / 2.0)).children(buttons));
        }

        // Notch pointing at the pressed row's icon (row px_3 + half icon),
        // kept clear of the card's rounded corner.
        let icon_x = m.x.unwrap_or(12.0 + ICON / 2.0 + inset_l);
        let nx = (icon_x - popup::NOTCH).max(left + popup::RADIUS - 4.0).min(left + width - popup::RADIUS - 2.0 * popup::NOTCH + 4.0);
        let mut notch = div().absolute().left(px(nx)).opacity(p)
            .child(popup::notch(c(t.surface()), c(t.text()), place.above));
        // Overlap the card's 2px border so the triangle reads as part of it.
        notch = if place.above {
            notch.bottom(px(vh - row_top + popup::GAP - slide - popup::NOTCH + popup::BORDER))
        } else {
            notch.top(px(row_bottom + popup::GAP - slide - popup::NOTCH + popup::BORDER))
        };
        vec![card.into_any_element(), notch.into_any_element()]
    }
}

impl LauncherView {
    /// Icon tab bar (design "tabs2"): a muted pill split into two segments,
    /// bolt = Actions, shield = Permissions; the selected one is filled with
    /// the text colour and its glyph drawn in `bg`. 48 dp tall hits.
    fn menu_tabs(&self, perms_tab: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let seg_h = popup::TABS_H - 2.0 * popup::TAB_INSET;
        let tab = |n: usize, glyph: popup::Glyph, selected: bool| {
            // 48 dp tall hit overlay over the 24 dp segment.
            let pad = (48.0 - seg_h) / 2.0;
            let hit = div()
                .id(("menu-tab-hit", n))
                .absolute()
                .left_0()
                .right_0()
                .top(px(-pad))
                .bottom(px(-pad))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    if let Some(m) = v.menu.as_mut() {
                        m.perms_tab = n == 1;
                    }
                    cx.notify();
                }));
            div()
                .id(("menu-tab", n))
                .relative()
                .flex_1()
                .h(px(seg_h))
                .rounded(px(seg_h / 2.0))
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |d| d.bg(c(t.text())))
                .active(|d| d.opacity(0.7))
                .child(popup::glyph_at(glyph, c(if selected { t.bg() } else { t.text() }), popup::TAB_GLYPH))
                .child(hit)
        };
        div()
            .flex_none()
            .mx(px(popup::INSET))
            .mb(px(popup::TABS_GAP))
            .h(px(popup::TABS_H))
            .p(px(popup::TAB_INSET))
            .rounded(px(popup::TABS_H / 2.0))
            .bg(c(popup::muted(t)))
            .flex()
            .child(tab(0, popup::Glyph::Bolt, !perms_tab))
            .child(tab(1, popup::Glyph::Shield, perms_tab))
    }

    /// Permissions tab: one 40 dp row (48 dp hit) per permission with a
    /// read-only switch; any row opens the app's system details page for its
    /// profile. Tang never flips a permission itself. Footer pinned.
    fn perm_list(&self, m: &Menu, perms: &[(launcher_core::Perm, launcher_core::Grant)], cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.themes.active();
        let mut list = div().id("menu-perms").flex_1().min_h_0().flex().flex_col().overflow_y_scroll();
        if perms.is_empty() {
            let primary = self.by_id.get(&m.id).is_some_and(|&i| self.raw[i].primary);
            let msg = if primary { "No tracked permissions requested." } else { "Not readable for this profile." };
            list = list.child(div().flex_none().h(px(popup::ROW_H)).px(px(16.0)).flex().items_center().text_size(px(12.0)).text_color(c(t.text_dim())).child(msg));
        }
        for (n, (perm, grant)) in perms.iter().enumerate() {
            let id = m.id.clone();
            // 48 dp hit area over the 40 dp visual row.
            let hit = div()
                .id(("perm-hit", n))
                .absolute()
                .left_0()
                .right_0()
                .top(px(-4.0))
                .bottom(px(-4.0))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.close_menu();
                    if let Some(r) = v.by_id.get(&id).map(|&i| v.raw[i].clone()) {
                        actions::app_info(&r);
                    }
                    cx.notify();
                }));
            let text = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(div().text_size(px(12.0)).text_color(c(t.text())).text_ellipsis().child(perm.label()))
                .children(perm.sublabel(*grant).map(|s| div().text_size(px(9.0)).text_color(c(t.text_dim())).text_ellipsis().child(s)));
            list = list.child(
                div()
                    .id(("perm-row", n))
                    .relative()
                    .flex_none()
                    .mx(px(popup::PAD))
                    .h(px(popup::ROW_H))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(popup::RADIUS - popup::PAD))
                    .active(|d| d.bg(c(popup::muted(t))))
                    .child(div().flex_none().size(px(popup::PERM_GLYPH)).child(popup::glyph_at(popup::perm_glyph(*perm), c(t.text()), popup::PERM_GLYPH)))
                    .child(text)
                    .child(popup::switch(t, grant.is_on()))
                    .child(hit),
            );
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .child(
                div()
                    .flex_none()
                    .h(px(popup::FOOTER_H))
                    .px(px(popup::INSET))
                    .flex()
                    .items_center()
                    .text_size(px(9.0))
                    .text_color(c(t.text_dim()))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(popup::FOOTER_TEXT),
            )
    }
}

/// Static wordmark (mockup "Phase 4 — Pixel shell"): Shrikhand, a top
/// layer in the text colour over three hard 3 px steps (surface, accent,
/// deep accent), all from the wallpaper theme.
fn wordmark(t: &launcher_theme::Theme) -> AnyElement {
    const SIZE: f32 = 80.0;
    let deep = launcher_theme::Rgb(mix(t.accent().0, t.text().0, 0.45));
    let layers = [(12.0, deep), (8.0, t.accent()), (4.0, t.surface()), (0.0, t.text())];
    let mut stack = div().relative().h(px(WORDMARK_H)).w_full();
    for (off, col) in layers {
        stack = stack.child(
            div()
                .absolute()
                .left(px(24.0 + off))
                .top(px(4.0 + off))
                .font_family("Shrikhand")
                .text_size(px(SIZE))
                .line_height(px(SIZE * 1.2))
                .text_color(c(col))
                .child("Tang"),
        );
    }
    stack.into_any_element()
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32);
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

fn to_render_image(mut icon: IconRgba) -> Option<Arc<RenderImage>> {
    // Icons are sRGB bitmaps; on a P3-tagged surface re-encode them so they
    // are not shown over-saturated.
    if launcher_theme::output_gamut() == Gamut::DisplayP3 {
        launcher_theme::srgb8_to_p3_in_place(&mut icon.bgra, true);
    }
    let buf = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(icon.w, icon.h, icon.bgra)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])))
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        if self.icon_px == 0 {
            self.icon_px = (ICON_MAX * scale).round() as u32;
            self.rebuild(false);
        }
        if launcher_theme::output_gamut() == Gamut::DisplayP3 && gpui_mobile::display_p3_state() == Some(false) {
            // Surface could not be tagged P3: re-encode everything as sRGB.
            log::warn!("display gamut: falling back to srgb");
            launcher_theme::set_output_gamut(Gamut::Srgb);
            // Wallpaper palette chroma depends on the gamut (key includes it).
            self.refresh_wallpaper();
            self.icons.clear();
            self.last_icon_query = None;
            cx.notify();
        } else if launcher_theme::output_gamut() == Gamut::Srgb && gpui_mobile::display_p3_state() == Some(true) {
            // A later surface accepted Display-P3 (state is only 1 while requested).
            log::info!("display gamut: surface tagged P3 again, re-encoding");
            launcher_theme::set_output_gamut(Gamut::DisplayP3);
            // Wallpaper palette chroma depends on the gamut (key includes it).
            self.refresh_wallpaper();
            self.icons.clear();
            self.last_icon_query = None;
            cx.notify();
        }
        if self.fling == 0.0 {
            let (slop, fling, lp) = actions::view_config();
            self.fling = (fling as f32 / scale).max(50.0);
            {
                use gpui_mobile::android::platform::{VIEW_CONFIG_LONG_PRESS_MS, VIEW_CONFIG_MIN_FLING, VIEW_CONFIG_TOUCH_SLOP};
                use std::sync::atomic::Ordering::Relaxed;
                // GPUI's recogniser then uses the device's long-press timeout,
                // touch slop and fling threshold (vendored gpui-mobile patch).
                if lp > 0 {
                    VIEW_CONFIG_LONG_PRESS_MS.store(lp as u32, Relaxed);
                }
                if slop > 0 {
                    VIEW_CONFIG_TOUCH_SLOP.store((slop as f32 / scale).to_bits(), Relaxed);
                }
                VIEW_CONFIG_MIN_FLING.store(self.fling.to_bits(), Relaxed);
                log::info!("view config: slop {slop}px, long press {lp} ms");
            }
            self.gesture_bottom = actions::gesture_insets().0 as f32 / scale;
            log::info!("view config: fling {:.0} dp/s, gesture inset {:.0} dp", self.fling, self.gesture_bottom);
        }
        let now_t = Instant::now();
        // Clamped: after idle the first frame must not jump 100 ms of spring.
        let dt = now_t.duration_since(self.last_tick).as_secs_f32().min(1.0 / 30.0);
        self.last_tick = now_t;
        if self.sheet.is_none() && !self.drawer.settled() {
            self.drawer.step(dt, self.anim_scale);
            window.request_animation_frame();
        }
        if !self.drawer_open() {
            self.drawer_icons_requested = false;
        }
        // Pixel opens the drawer at the top every time: hold the grid there
        // while closed and while it is opening (pan or spring), so a pan's
        // steps or fling momentum landing on the grid can't scroll it.
        let opening = self.drawer.target >= 1.0 && self.drawer.pos < 0.999 || self.sheet.as_ref().is_some_and(|t| t.base < 0.5);
        if !self.drawer_open() || opening {
            self.drawer_scroll.set_offset(gpui::Point::default());
        }
        // Android honours at most 200 dp of edge exclusion: centre it on the
        // scrub (or the rail's middle) and resend when it moves.
        let rail_wanted = self.drawer.pos >= 0.999 && self.layout.home.rail;
        let (x, t0, b0) = self.rail;
        let mid = self.scrub.as_ref().map_or((t0 + b0) / 2.0, |s| s.start_y + s.accum);
        let band = ((mid - 100.0).max(t0), (mid + 100.0).min(b0));
        let r = if rail_wanted { [(x * scale) as i32, (band.0 * scale) as i32, ((x + 32.0) * scale) as i32 + 4, (band.1 * scale) as i32] } else { [0; 4] };
        if rail_wanted != self.rail_excluded || (rail_wanted && r != self.rail_rect) {
            self.rail_excluded = rail_wanted;
            self.rail_rect = r;
            actions::set_gesture_exclusion(r);
        }
        if self.layout_dirty {
            self.layout_dirty = false;
            self.save_layout(cx);
        }
        self.tile_bounds.borrow_mut().clear();
        self.drain_input(window, cx);
        let hits = self.hits();
        self.request_visible_icons(&hits);

        if self.safe_mode {
            return self.safe_view(window, cx);
        }
        let t = self.themes.active().clone();
        // Insets: Java's listener, else gpui-mobile's view of the window.
        let [mut top, bottom, left, right, _] = self.insets.map(|v| v / scale);
        if top == 0.0 && bottom == 0.0 {
            if let Some(w) = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()) {
                top = w.safe_area_insets_logical().top;
            }
        }
        let bottom = self.bottom_inset(scale);
        // Pill typing state: one timestamp per character; remember the last edit.
        let n = self.query.chars().count();
        self.typed_at.truncate(n);
        while self.typed_at.len() < n {
            self.typed_at.push(Instant::now());
        }
        if self.query != self.shown_query {
            self.last_edit = Some((Instant::now(), std::mem::replace(&mut self.shown_query, self.query.clone())));
        }
        self.pill.focused = self.keyboard;

        // Results live strictly in [top inset, search box): min_h_0 lets the
        // flex item shrink below its content, and overflow scrolls (touch drags
        // arrive as scroll-wheel events with momentum) instead of running under
        // the status bar. When everything fits, rows hug the search box.
        let vh: f32 = window.viewport_size().height.into();
        // Re-anchor on the best hit whenever the query or the results area
        // changes (keyboard, rotation, menu), not only on a new query.
        let avail = vh - top - bottom - SEARCH_MB - SEARCH_H - SEARCH_MT;
        // Home is laid out without the keyboard: rows must not shrink while
        // it is up (pins / reflow would see a smaller grid).
        let home_avail = {
            let [_, b, _, _, _] = self.insets.map(|v| v / scale);
            vh - top - b - SEARCH_MB - SEARCH_H - SEARCH_MT
        };
        let anchor = (self.query.clone(), avail.round() as i32);
        if self.scrolled_for.as_ref() != Some(&anchor) {
            self.scrolled_for = Some(anchor);
            self.scroll.scroll_to_bottom();
        }
        // The card stays put inside [top inset, search box); only its rows
        // scroll (touch drags arrive as scroll-wheel events with momentum).
        // justify_end hugs a short list to the pill; a long one shrinks the
        // card to the space available (min_h_0) and the inner list scrolls.
        let rec_rows = self.rec_result_rows(cx);
        let results = div()
            .id("results")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_end()
            .when(!hits.is_empty() || !rec_rows.is_empty(), |d| {
                d.child(
                    tang_ui::card(&t)
                        .min_h_0()
                        .mx_3()
                        .mb_1()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(
                            div()
                                .id("result-rows")
                                .flex_1()
                                .min_h_0()
                                .py_1()
                                .flex()
                                .flex_col()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                // A drag is a scroll, not a long press.
                                .on_scroll_wheel(cx.listener(|v, _: &ScrollWheelEvent, _w, _cx| v.press = None))
                                .children(rec_rows)
                                .children(
                                    hits.iter()
                                        .rev()
                                        .map(|h| match h {
                                            AnyHit::App(h) => self.row(h, cx).into_any_element(),
                                            AnyHit::Setting(h) => self.setting_row(h, cx).into_any_element(),
                                            AnyHit::Action(h) => self.action_row(h, cx).into_any_element(),
                                        })
                                        .collect::<Vec<_>>(),
                                ),
                        ),
                )
            });

        // The key names the mode a tap switches to: in T9 it offers letters
        // (keyboard glyph only), in letters it offers T9 (the word only).
        let mode_key: AnyElement = match self.kb_mode {
            KeyboardMode::T9 => popup::glyph(popup::Glyph::Keyboard, c(t.bg())).into_any_element(),
            KeyboardMode::Text => div().font_weight(gpui::FontWeight::BOLD).child("T9").into_any_element(),
        };
        // Pill body y (window): its slot at the bottom, or the drawer's pill slot
        // once the rising sheet reaches it (same top inset + SEARCH_MT).
        let rest_y = vh - bottom - SEARCH_MB - SEARCH_H;
        let slot_y = vh * (1.0 - self.drawer.pos) + top + SEARCH_MT;
        let pill_body_y = if self.drawer_open() { rest_y.min(slot_y) } else { rest_y };
        // One pill: it filters the drawer while the drawer is open.
        let filtering = self.drawer_open();
        let label = tang_ui::pill_label(
            &t,
            &self.query,
            &self.typed_at,
            if filtering { "Filter apps…" } else { "Search apps…" },
            self.pill.focused,
            self.pill.key_seq,
            self.last_edit.as_ref().map(|(at, q)| (*at, q.as_str())),
            window,
            cx,
        )
        .into_any_element();
        // Long-press popup: animate, and drop it once the close finishes.
        let vw: f32 = window.viewport_size().width.into();
        let area = avail.round() as i32;
        if let Some(m) = &mut self.menu {
            match m.layout {
                None => m.layout = Some(area),
                Some(a) if a != area => {
                    log::info!("menu dropped: layout moved");
                    self.menu = None;
                    // Rows were already built with the pressed highlight: redraw.
                    window.request_animation_frame();
                }
                _ => {}
            }
        }
        let rec_overlay = self.rec.open.then(|| self.rec_view(top, bottom, cx));
        let mut menu_els: Vec<AnyElement> = Vec::new();
        if let Some(m) = &self.menu {
            let (p, moving) = popup::progress(m.opened, m.closing);
            if moving {
                window.request_animation_frame();
            }
            if m.closing.is_some() && !moving {
                self.menu = None;
                window.request_animation_frame();
            } else {
                let row_top = m.y - ROW_H / 2.0;
                let row_bottom = m.y + ROW_H / 2.0;
                let scrim = ca(launcher_theme::Rgb(0), (popup::SCRIM * p * 255.0) as u8);
                // Scrim above and below the pressed row (which stays bright
                // and highlighted); any tap or drag on it dismisses.
                let dismiss = |d: gpui::Stateful<gpui::Div>| {
                    d.absolute()
                        .left_0()
                        .right_0()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                            v.close_menu();
                            cx.notify();
                        }))
                        .on_scroll_wheel(cx.listener(|v, _: &ScrollWheelEvent, _w, cx| {
                            v.close_menu();
                            cx.notify();
                        }))
                };
                menu_els.push(dismiss(div().id("scrim-top")).top_0().h(px(row_top.max(0.0))).bg(scrim).into_any_element());
                menu_els.push(dismiss(div().id("scrim-row")).top(px(row_top)).h(px(ROW_H)).into_any_element());
                menu_els.push(dismiss(div().id("scrim-bottom")).top(px(row_bottom)).bottom_0().bg(scrim).into_any_element());
                let m = self.menu.as_ref().unwrap();
                menu_els.extend(self.menu_view(m, p, vw, vh, top, bottom, left, cx));
            }
        }
        div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .pt(px(top))
            .pb(px(bottom))
            .pl(px(left))
            .pr(px(right))
            .child(if self.query.is_empty() && !self.keyboard {
                // Typing (or the keyboard up) hides home + dock so results
                // grow straight up from the pill.
                let el = self.home_view(vw - left - right, home_avail, (left, top), cx);
                // Swipe up on home opens the drawer (1:1, then a spring).
                div()
                    .id("home")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(el)
                    .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                        if v.drag.is_some() || v.menu_open() || !v.layout.home.swipe_drawer || v.home_menu.is_some() {
                            return;
                        }
                        let vh: f32 = w.viewport_size().height.into();
                        let dy: f32 = e.delta.pixel_delta(px(16.0)).y.into();
                        if v.sheet.is_none() && v.sheet_ignore != Some(e.position) && dy > 0.0 && v.layout.home.swipe_down_notifications {
                            // Pixel: swipe down anywhere on home pulls the shade.
                            v.sheet_ignore = Some(e.position);
                            actions::expand_notifications();
                            return;
                        }
                        if v.sheet_pan(e, vh, true) {
                            cx.notify();
                        }
                    }))
                    .into_any_element()
            } else {
                results.into_any_element()
            })
            // Layout slot for the search pill (results and first_row_y measure
            // from it); the pill itself is drawn above the drawer, below.
            .child(div().flex_none().mx_4().mt(px(SEARCH_MT)).mb(px(SEARCH_MB)).h(px(SEARCH_H)))
            .when(self.drawer_open(), |d| d.child(self.drawer_view(vw, vh, top, bottom, left, right, cx)))
            // The one search pill. At rest it sits in its slot above the bottom
            // inset; as the drawer rises, the sheet's pill slot catches it and
            // carries it up (its body follows min(rest, slot)).
            .child(
                div()
                    .id("search")
                    .absolute()
                    .left(px(left + 16.0 - tang_ui::pill::RESERVED_LEFT))
                    .right(px(right + 16.0 - tang_ui::pill::RESERVED_RIGHT))
                    .top(px(pill_body_y - tang_ui::pill::RESERVED_ABOVE))
                    .child(tang_ui::animated_search_pill(
                        &t,
                        self.pill,
                        self.query.is_empty(),
                        SEARCH_H,
                        label,
                        // Keyboard toggle: text <-> phone keypad (T9); 48 dp tall hit area.
                        div()
                            .id("kb-toggle")
                            .flex_none()
                            .px_3()
                            .h(px(SEARCH_H))
                            .flex()
                            .items_center()
                            .text_color(c(t.bg()))
                            .child(mode_key)
                            .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                v.toggle_keyboard(cx);
                                cx.notify();
                            })),
                    ))
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                        v.show_keyboard();
                        cx.notify();
                    }))
                    // Swipe up on the pill opens the drawer, carrying the query into its filter.
                    .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                        if v.drawer_open() || v.drag.is_some() || v.menu_open() || !v.layout.home.swipe_drawer {
                            return;
                        }
                        let vh: f32 = w.viewport_size().height.into();
                        if v.sheet_pan(e, vh, true) {
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
            )
            .children(self.home_menu_view(vw, cx))
            .when(self.settings_open, |d| d.child(self.settings_view(vw, top, bottom, cx)))
            .children(rec_overlay)
            .children(self.shape_picker_view(cx))
            .children(self.confirm_columns_view(cx))
            .children(menu_els)
            .children(self.drop_bar_view(vw))
            .children(self.drop_hint())
            .children(self.drag_overlay())
            .children(self.preview_view())
            .child(drag_tracker(cx.entity().downgrade()).absolute().inset_0())
    }
}

/// Settings gear: a ring with eight teeth, stroked like `popup::glyph`.
fn gear_glyph(color: gpui::Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let s = b.size.width.min(b.size.height) / 24.0;
            let o = b.origin;
            let p = |x: f32, y: f32| gpui::point(o.x + s * x, o.y + s * y);
            let mut ring = gpui::PathBuilder::stroke(s * 2.0);
            ring.move_to(p(12., 6.5));
            ring.arc_to(p(5.5, 5.5) - o, px(0.), false, true, p(12., 17.5));
            ring.arc_to(p(5.5, 5.5) - o, px(0.), false, true, p(12., 6.5));
            let mut hub = gpui::PathBuilder::stroke(s * 2.0);
            hub.move_to(p(12., 10.));
            hub.arc_to(p(2., 2.) - o, px(0.), false, true, p(12., 14.));
            hub.arc_to(p(2., 2.) - o, px(0.), false, true, p(12., 10.));
            let mut teeth = gpui::PathBuilder::stroke(s * 2.6);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let (dx, dy) = (a.cos(), a.sin());
                teeth.move_to(p(12. + 5.5 * dx, 12. + 5.5 * dy));
                teeth.line_to(p(12. + 8.5 * dx, 12. + 8.5 * dy));
            }
            for pb in [ring, hub, teeth] {
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(popup::GLYPH))
}
