//! `cargo run -p preview` — the search screen on the desktop, phone-sized.
//! Type to search · Enter "launches" the top hit (records usage)
//! Home: pinned grid + dock from tang_core::layout (fake pins)
//! ↑/↓ grid columns · ←/→ dock icons per row · pgup/pgdn dock rows
//! Tab cycles themes · themes dir: ~/.config/omarchy/themes (live reload)

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, FocusHandle, KeyDownEvent, SharedString,
    StyledText, HighlightStyle, Window, WindowBounds, WindowOptions,
};
use tang_core::layout::{self as lay, Cell, Item, Label, Layout};
use tang_core::{search, App as LApp, Config, Hit, SearchConfig, Source, Usage};
use tang_theme::{Rgb, ThemeStore};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn c(x: Rgb) -> gpui::Rgba {
    rgb(x.0)
}

fn fake_apps(cfg: &SearchConfig) -> Vec<LApp> {
    use tang_core::Role::*;
    // (label, package, roles) — on device, roles come from intent filters.
    let apps: &[(&str, &str, &[tang_core::Role])] = &[
        ("Firefox", "org.mozilla.firefox", &[Browser]),
        ("Chrome", "com.android.chrome", &[Browser]),
        ("Vanadium", "app.vanadium.browser", &[Browser]),
        ("Signal", "org.thoughtcrime.securesms", &[Messaging]),
        ("Molly", "im.molly.app", &[Messaging]),
        ("Messages", "com.android.messaging", &[Messaging]),
        ("Element", "im.vector.app", &[Messaging]),
        ("K-9 Mail", "com.fsck.k9", &[Email]),
        ("Phone", "com.android.dialer", &[Phone]),
        ("Contacts", "com.android.contacts", &[Contacts]),
        ("Camera", "app.grapheneos.camera", &[Camera]),
        ("Gallery", "app.grapheneos.gallery", &[Gallery]),
        ("Organic Maps", "app.organicmaps", &[Maps]),
        ("Calendar", "org.fossify.calendar", &[Calendar]),
        ("Clock", "com.android.deskclock", &[]),
        ("Calculator", "com.android.calculator2", &[Calculator]),
        ("Files", "com.android.documentsui", &[Files]),
        ("Music", "org.fossify.musicplayer", &[Music]),
        ("Breezy Weather", "org.breezyweather", &[Weather]),
        ("F-Droid", "org.fdroid.fdroid", &[Market]),
        ("Accrescent", "app.accrescent.client", &[Market]),
        ("Auditor", "app.attestation.auditor", &[]),
        ("Settings", "com.android.settings", &[]),
        ("Termux", "com.termux", &[]),
        ("Syncthing", "com.github.catfriend1.syncthingandroid", &[Files]),
    ];
    apps.iter()
        .map(|(label, pkg, roles)| {
            let mut app = LApp::new(format!("{pkg}/Main").as_str(), *label)
                .with(Source::Role, roles.iter().flat_map(|r| cfg.role_keywords(*r)));
            cfg.decorate(&mut app);
            app
        })
        .collect()
}

struct Preview {
    apps: Vec<LApp>,
    usage: Usage,
    search_cfg: SearchConfig,
    query: String,
    themes: ThemeStore,
    focus: FocusHandle,
    status: String,
    layout: Layout,
    /// Search pill motion: counters the pill replays a moment for.
    pill: tang_ui::PillMotion,
    results_scroll: gpui::ScrollHandle,
    /// When each character of `query` was typed (drives the pop-in).
    typed_at: Vec<std::time::Instant>,
    /// Query as last rendered, and when it last changed (drives the noodle caret).
    shown_query: String,
    last_edit: Option<(std::time::Instant, String)>,
    /// Drawer sheet (0 closed .. 1 open), the app's spring; Ctrl+D toggles.
    drawer: tang_core::motion::Spring,
    last_frame: std::time::Instant,
    /// Icon motion per app id (tang_ui::animated_icon), and when home / the drawer appeared.
    icons: std::collections::HashMap<String, tang_ui::IconMotion>,
    home_at: std::time::Instant,
    drawer_at: Option<std::time::Instant>,
}

impl Preview {
    fn new(cx: &mut Context<Self>) -> Self {
        let dir = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/omarchy/themes"));
        // Same schema as the phone's config.toml; try `[search]` tweaks here.
        let cfg_path = std::env::var_os("PREVIEW_CONFIG").map(PathBuf::from).unwrap_or_else(|| "preview.toml".into());
        let config = Config::load(&cfg_path).unwrap_or_else(|e| { eprintln!("{e}"); Config::default() });
        // Poll the active theme file for live reload.
        cx.spawn(async |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let Ok(()) = this.update(cx, |p, cx| {
                match p.themes.reload_if_changed() {
                    Ok(true) => { p.status = format!("reloaded {}", p.themes.active().name); cx.notify() }
                    Err(e) => { p.status = e.to_string(); cx.notify() }
                    Ok(false) => {}
                }
            }) else { break };
        })
        .detach();
        // PREVIEW_DEMO=1: play every pill moment on a loop, hands-free.
        if std::env::var_os("PREVIEW_DEMO").is_some() {
            cx.spawn(async |this, cx| loop {
                // PREVIEW_ICON_DEMO=1: only the icon moments on home (plus a drawer round trip,
                // which must not replay the launch press when home comes back).
                let icon_only: &[(u64, &str)] = &[(900, "tap"), (160, "release"), (1200, "hold"), (700, "lift"), (1200, "drop"), (1200, "reject"),
                    (1600, "drawer"), (1200, "drawer"), (1600, "noop")];
                let all: &[(u64, &str)] = &[(900, "focus"), (240, "s"), (240, "i"), (240, "g"), (700, "drawer"), (1400, "drawer"), (700, "launch"), (700, "mode"), (700, "z"), (240, "q"), (900, "blur"), (700, "mode"),
                    (700, "tap"), (160, "release"), (900, "hold"), (700, "lift"), (900, "drop"), (900, "reject"), (1400, "mode")];
                let steps = if std::env::var_os("PREVIEW_ICON_DEMO").is_some() { icon_only } else { all };
                for (ms, step) in steps {
                    cx.background_executor().timer(Duration::from_millis(*ms)).await;
                    let Ok(()) = this.update(cx, |p, cx| {
                        match *step {
                            "focus" => p.pill.focused = true,
                            "blur" => { p.pill.focused = false; p.query.clear(); }
                            "launch" => { p.query.clear(); p.pill.launch_seq += 1; }
                            "mode" => { p.search_cfg.t9 = !p.search_cfg.t9; p.pill.mode_seq += 1; }
                            // Icon moments on the first home icon.
                            "tap" | "hold" | "release" | "lift" | "drop" | "reject" => {
                                let key = format!("{}", p.apps[0].id.0);
                                let m = p.icons.entry(key).or_default();
                                match *step {
                                    "tap" | "hold" => m.pressed = true,
                                    "release" => { m.pressed = false; m.launch_at = Some(std::time::Instant::now()); }
                                    "lift" => { m.pressed = false; m.lifted = true; }
                                    "drop" => { m.lifted = false; m.settle_at = Some(std::time::Instant::now()); }
                                    _ => m.reject_at = Some(std::time::Instant::now()),
                                }
                            }
                            "drawer" => {
                                let open = p.drawer.target < 0.5;
                                p.drawer = tang_core::motion::Spring::new(p.drawer.pos, p.drawer.vel, if open { 1.0 } else { 0.0 });
                                if open { p.drawer_at = Some(std::time::Instant::now()); }
                            }
                            // Pill states with no live trigger in the demo loop (spec 3.7 D).
                            "disabled" => { p.pill.focused = false; p.pill.state = tang_ui::PillState::Disabled; }
                            "readonly" => { p.query = "sig".into(); p.pill.state = tang_ui::PillState::ReadOnly; }
                            "live" => { p.query.clear(); p.pill.state = tang_ui::PillState::Live; }
                            "noop" => {}
                            ch => {
                                p.query.push_str(ch);
                                p.pill.key_seq += 1;
                                if search(&p.apps, &p.query, &p.usage, now(), &p.search_cfg).is_empty() { p.pill.miss_seq += 1; }
                            }
                        }
                        p.status = format!("demo: {step}");
                        cx.notify();
                    }) else { return };
                }
            })
            .detach();
        }
        let apps = fake_apps(&config.search);
        let mut cfg = config.clone();
        cfg.workspaces[0].apps = apps.iter().take(14).map(|a| a.id.clone()).collect();
        cfg.dock = apps.iter().skip(14).take(5).map(|a| a.id.clone()).collect();
        let layout = Layout::migrate(&cfg);
        Self {
            layout,
            apps,
            search_cfg: config.search.clone(),
            usage: Usage::default(),
            // PREVIEW_QUERY=s starts with text typed (e.g. to check a long result list).
            query: std::env::var("PREVIEW_QUERY").unwrap_or_default(),
            themes: ThemeStore::new(dir),
            focus: cx.focus_handle(),
            status: "↑↓ columns · ←→ dock · pgup/pgdn rows · tab theme · esc blur · ^T mode · ^R reduce motion".into(),
            pill: tang_ui::PillMotion::default(),
            results_scroll: gpui::ScrollHandle::new(),
            typed_at: Vec::new(),
            shown_query: String::new(),
            last_edit: None,
            drawer: tang_core::motion::Spring::new(0.0, 0.0, 0.0),
            last_frame: std::time::Instant::now(),
            icons: Default::default(),
            home_at: std::time::Instant::now(),
            drawer_at: None,
        }
    }

    fn next_theme(&mut self) {
        let names = self.themes.names();
        let i = names.iter().position(|n| *n == self.themes.active().name).map_or(0, |i| (i + 1) % names.len());
        match self.themes.set(&names[i]) {
            Ok(t) => self.status = format!("theme: {}", t.name),
            Err(e) => self.status = e.to_string(),
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let before = self.query.clone();
        match k.key.as_str() {
            "backspace" => { self.pill.focused = true; self.query.pop(); }
            "escape" => { self.query.clear(); self.pill.focused = false; }
            "tab" => self.next_theme(),
            "t" if k.modifiers.control => {
                self.search_cfg.t9 = !self.search_cfg.t9;
                self.pill.mode_seq += 1;
                self.status = format!("mode: {}", if self.search_cfg.t9 { "T9" } else { "ABC" });
            }
            "d" if k.modifiers.control => {
                let open = self.drawer.target < 0.5;
                self.drawer = tang_core::motion::Spring::new(self.drawer.pos, self.drawer.vel, if open { 1.0 } else { 0.0 });
                if open { self.drawer_at = Some(std::time::Instant::now()); }
                self.status = format!("drawer {}", if open { "open: the sheet catches the pill" } else { "closed" });
            }
            "r" if k.modifiers.control => {
                let on = !cx.reduce_motion();
                cx.set_reduce_motion(on);
                self.status = format!("reduce motion: {}", if on { "on" } else { "off" });
            }
            "up" | "down" => {
                let w: f32 = _w.viewport_size().width.into();
                let cur = lay::clamp_columns(self.layout.columns, w);
                let want = if k.key == "up" { cur + 1 } else { cur.saturating_sub(1) };
                let cols = lay::clamp_columns(want, w);
                let cells = self.layout.cells_mut(0);
                match lay::reflow(cells, cols, 64) {
                    Ok(v) => *cells = v,
                    Err(o) => *cells = o.kept,
                }
                self.layout.columns = cols;
                self.status = format!("columns {cols} (fit {})", lay::fit_columns(w));
            }
            "left" | "right" | "pageup" | "pagedown" => {
                let w: f32 = _w.viewport_size().width.into();
                let d = self.layout.dock();
                let (mut ipr, mut rows) = (d.icons_per_row, d.rows);
                match k.key.as_str() {
                    "left" => ipr = ipr.saturating_sub(1).max(lay::MIN_DOCK_ICONS),
                    "right" => ipr = (ipr + 1).min(lay::fit_dock_icons(w)),
                    "pageup" => rows = (rows + 1).min(3),
                    _ => rows = rows.saturating_sub(1).max(1),
                }
                let cols = lay::clamp_columns(self.layout.columns, w);
                let mut dock = self.layout.dock().clone();
                let cells = self.layout.cells_mut(0);
                self.status = match lay::set_dock_density(&mut dock, cells, cols, 64, ipr, rows) {
                    Ok(()) => format!("dock {ipr} × {rows}"),
                    Err(e) => format!("refused: {e:?}"),
                };
                *self.layout.dock_mut() = dock;
            }
            "enter" => {
                if let Some(h) = search(&self.apps, &self.query, &self.usage, now(), &self.search_cfg).first() {
                    let app = &self.apps[h.index];
                    self.usage.record(&app.id, now());
                    self.status = format!("launched {}", app.label);
                    self.query.clear();
                    self.pill.launch_seq += 1;
                } else if !self.query.is_empty() {
                    self.pill.miss_seq += 1;
                }
            }
            _ => {
                if let Some(ch) = &k.key_char {
                    if !k.modifiers.control && !k.modifiers.platform {
                        self.pill.focused = true;
                        self.query.push_str(ch);
                    }
                }
            }
        }
        if self.query != before && k.key != "escape" {
            self.pill.key_seq += 1;
            // Wiggle once, on the key that leaves nothing to show.
            let none = |q: &str| search(&self.apps, q, &self.usage, now(), &self.search_cfg).is_empty();
            if !self.query.is_empty() && none(&self.query) && (before.is_empty() || !none(&before)) {
                self.pill.miss_seq += 1;
            }
        }
        cx.notify();
    }

    fn tile(&self, item: &Item, icon: f32, cell_w: f32, label: bool, appear: Option<std::time::Instant>, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = self.themes.active().clone();
        let Item::App(id) = item else { return div().w(px(cell_w)).into_any_element() };
        let Some(app) = self.apps.iter().find(|a| &a.id == id) else { return div().w(px(cell_w)).into_any_element() };
        let fits = |s: &str| tang_ui::label_fits(tang_ui::measure(window, s, tang_ui::Type::P), cell_w);
        let text = if label {
            match lay::grid_label(&app.label, cell_w, fits) {
                Label::Full(s) | Label::Truncated(s) => Some(s),
                Label::None => None,
            }
        } else {
            None
        };
        let key = format!("{}", app.id.0);
        let mut m = self.icons.get(&key).copied().unwrap_or_default();
        m.appear_at = appear;
        let face = tang_ui::letter_face(&t, icon, &app.label).text_size(px(icon * 0.45));
        let (k_down, k_up) = (key.clone(), key.clone());
        div()
            .id(SharedString::from(format!("tile-{key}")))
            .w(px(cell_w))
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(tang_ui::animated_icon(&t, SharedString::from(key.clone()), m, icon, face, window, cx))
            .children(text.map(|s| tang_ui::label_text(s, 12., t.text(), t.bg())))
            // Finger down presses; holding 500 ms lifts; release springs back and launches.
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |p, _, _w, cx| {
                p.icons.entry(k_down.clone()).or_default().pressed = true;
                let k = k_down.clone();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    let _ = this.update(cx, |p, cx| {
                        let m = p.icons.entry(k).or_default();
                        if m.pressed { m.pressed = false; m.lifted = true; p.status = "lifted: drag or release".into(); cx.notify(); }
                    });
                })
                .detach();
                cx.notify();
            }))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(move |p, _, _w, cx| {
                let m = p.icons.entry(k_up.clone()).or_default();
                if m.lifted {
                    m.lifted = false;
                    m.settle_at = Some(std::time::Instant::now());
                    p.status = "dropped".into();
                } else if m.pressed {
                    m.pressed = false;
                    m.launch_at = Some(std::time::Instant::now());
                    p.status = format!("launched {k_up}");
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// Mirrors crates/app `home_view`: wordmark, pinned grid, divider, dock.
    fn home(&self, vw: f32, avail: f32, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        const WORDMARK_H: f32 = 112.;
        let t = self.themes.active();
        let cols = lay::clamp_columns(self.layout.columns, vw);
        let cell_w = lay::cell_width(vw, cols);
        let icon = lay::grid_icon(cell_w);
        let labels = cell_w >= 40.;
        let cell_h = icon + if labels { 20. * tang_ui::font_scale() + 4. } else { 0. } + 8.;
        let dock = self.layout.dock();
        let slot_w = (vw - 24.) / dock.icons_per_row as f32;
        let dock_icon = lay::dock_icon(slot_w);
        let dock_h = dock.rows as f32 * (dock_icon + 8.) + 16. + 8.; // as the app: rows + 16 above + 8 below
        let rows = lay::home_rows(WORDMARK_H * tang_ui::font_scale().min(((vw - 48.) / 190.).max(1.)), avail - dock_h, cell_h);
        let cells: &[Cell] = self.layout.cells(0);
        let mut grid = div().flex().flex_col().px_3();
        for r in 0..rows {
            let mut row = div().h(px(cell_h)).flex().items_start();
            for col in 0..cols {
                row = row.child(match cells.iter().find(|c| c.row == r && c.col == col) {
                    Some(cl) => self.tile(&cl.item, icon, cell_w, labels, Some(tang_ui::stagger(self.home_at, (r * cols + col) as usize)), window, cx),
                    None => div().w(px(cell_w)).into_any_element(),
                });
            }
            grid = grid.child(row);
        }
        // Same as the app: 16 above, 8 below (+ the pill's 8 dp lift reserve = 16 to the pill body).
        let mut dock_el = div().flex().flex_col_reverse().px_3().gap(px(8.)).pt(px(16.)).pb(px(8.));
        for r in 0..dock.rows {
            let mut row = div().flex();
            for k in 0..dock.icons_per_row {
                let i = (r * dock.icons_per_row + k) as usize;
                row = row.child(match dock.get(i) {
                    Some(it) => self.tile(it, dock_icon, slot_w, false, Some(tang_ui::stagger(self.home_at, 32 + i)), window, cx),
                    None => div().w(px(slot_w)).into_any_element(),
                });
            }
            dock_el = dock_el.child(row);
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child({
                // As the app: the wordmark follows the font size, capped to fit the width.
                let k = tang_ui::font_scale().min(((vw - 48.) / 190.).max(1.));
                div().h(px(WORDMARK_H * k)).flex().items_center().px_5().text_size(px(56. * k)).font_weight(gpui::FontWeight::BLACK).text_color(c(t.accent())).child("Tang")
            })
            .child(grid)
            .child(div().flex_1())
            .child(dock_el)
            .into_any_element()
    }

    /// Mirrors the app drawer: a sheet with the pill slot at the top, then an
    /// A–Z grid filtered by the same query the pill edits (carry-over).
    fn drawer_sheet(&self, t: &tang_theme::Theme, vh: f32, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let cfg = &self.search_cfg;
        let entries = tang_core::drawer::entries(&self.apps, &self.query, cfg.t9, |a| cfg.is_hidden(&a.id));
        let mut grid = div().flex().flex_wrap().px_3();
        for (n, &i) in entries.iter().enumerate() {
            grid = grid.child(self.tile(&Item::App(self.apps[i].id.clone()), 48., 96., true, self.drawer_at.map(|at| tang_ui::stagger(at, n)), window, cx));
        }
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(vh * (1. - self.drawer.pos)))
            .h(px(vh))
            .bg(c(t.surface()))
            .rounded_t(px(24. * (1. - self.drawer.pos)))
            .flex()
            .flex_col()
            .child(div().flex_none().h(px(16. + 48. + 8.)))
            .child(grid)
            .into_any_element()
    }

    fn row(&self, hit: &Hit) -> impl IntoElement {
        let t = self.themes.active();
        let label: SharedString = self.apps[hit.index].label.clone().into();
        // nucleo gives char indices; StyledText wants byte ranges.
        let highlights = label
            .char_indices()
            .enumerate()
            .filter(|(ci, _)| hit.indices.contains(&(*ci as u32)))
            .map(|(_, (b, ch))| {
                (b..b + ch.len_utf8(), HighlightStyle { color: Some(c(t.highlight()).into()), ..Default::default() })
            })
            .collect::<Vec<_>>();
        // PREVIEW_ROW_H=200 (test only): tall rows force the card to overflow and scroll.
        let row_h: f32 = std::env::var("PREVIEW_ROW_H").ok().and_then(|v| v.parse().ok()).unwrap_or(56.);
        div()
            .flex_none()
            .h(px(row_h))
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .child(div().size(px(36.)).rounded(px(10.)).bg(c(t.accent())))
            .child(div().text_color(c(t.text())).child(StyledText::new(label).with_highlights(highlights)))
            .children(
                hit.reason
                    .as_ref()
                    .filter(|_| self.search_cfg.show_reason)
                    .map(|k| div().text_sm().text_color(c(t.text_dim())).child(format!("· {}", k.text))),
            )
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.focus(&self.focus, cx);
        // Rem sizing, as the app: 1 rem = 16 dp × font scale (PREVIEW_FONT_SCALE).
        window.set_rem_size(tang_ui::rem_size());
        // Keep one timestamp per character: new characters get "now", deleted ones drop.
        let n = self.query.chars().count();
        self.typed_at.truncate(n);
        while self.typed_at.len() < n { self.typed_at.push(std::time::Instant::now()); }
        if self.query != self.shown_query {
            self.last_edit = Some((std::time::Instant::now(), std::mem::replace(&mut self.shown_query, self.query.clone())));
        }
        let t = self.themes.active().clone();
        // Drawer spring, as the app: 0 duration scale under reduce motion.
        let now_i = std::time::Instant::now();
        let dt = now_i.saturating_duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now_i;
        self.drawer.step(dt, if cx.reduce_motion() { 0.0 } else { 1.0 });
        if !self.drawer.settled() {
            window.request_animation_frame();
        }
        let vh: f32 = window.viewport_size().height.into();
        let drawer_open = self.drawer.pos > 0.001 || self.drawer.target > 0.0;
        // One pill: its body rests above the bottom margin; the rising sheet's
        // pill slot (16 dp below the sheet top) catches it and carries it up.
        const PILL_MB: f32 = 24.;
        let rest_y = vh - PILL_MB - (tang_ui::pill::RESERVED_BELOW - tang_ui::text_motion::HALO) - 48.;
        let slot_y = vh * (1. - self.drawer.pos) + 16.;
        let pill_y = if drawer_open { rest_y.min(slot_y) } else { rest_y };
        // Home stays clean: results only appear once you start typing.
        let hits = if self.query.is_empty() { vec![] } else { search(&self.apps, &self.query, &self.usage, now(), &self.search_cfg) };
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .bg(c(t.bg()))
            .flex()
            .flex_col()
            // Status up top, out of the thumb zone.
            .child(div().px_4().pt_6().pb_2().text_xs().text_color(c(t.text_dim())).child(format!("{} · {}", t.name, self.status)))
            // Results grow upward from the search box: best hit sits right above it.
            .when(self.query.is_empty(), |d| {
                let vw: f32 = window.viewport_size().width.into();
                let vh: f32 = window.viewport_size().height.into();
                // Status line + pill margins, as laid out below.
                d.child(self.home(vw, vh - 40. - 80., window, cx))
            })
            // As the app: the card hugs the pill; a long list scrolls inside it
            // (rows are flex_none, so they never squeeze).
            .when(!self.query.is_empty(), |d| d.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .child(
                        tang_ui::card(&t)
                            .min_h_0()
                            .mx_3()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("result-rows")
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.results_scroll)
                                    .children(hits.iter().take(self.search_cfg.max_results).rev().map(|h| self.row(h))),
                            ),
                    ),
            ))
            // Layout slot for the pill (the pill itself is drawn on top, below).
            .child(div().flex_none().h(px(48. + tang_ui::pill::RESERVED_ABOVE + tang_ui::pill::RESERVED_BELOW - 2. * tang_ui::text_motion::HALO)).mb(px(PILL_MB)))
            .when(drawer_open, |d| d.child(self.drawer_sheet(&t, vh, window, cx)))
            .child(div().absolute().left(px(16. - tang_ui::pill::RESERVED_LEFT)).right(px(16. - tang_ui::pill::RESERVED_RIGHT)).top(px(pill_y - tang_ui::pill::RESERVED_ABOVE)).child(tang_ui::animated_search_pill(
                &t,
                self.pill,
                self.query.is_empty(),
                48.,
                tang_ui::pill_label(&t, &self.query, &self.typed_at, if drawer_open { "Filter apps…" } else { "Search apps…" }, self.pill.focused, self.pill.key_seq,
                    self.last_edit.as_ref().map(|(at, q)| (*at, q.as_str())), window, cx),
                // The key names the mode a tap switches to: in T9 it offers letters, in ABC it offers T9.
                // 12 dp key padding, as the app's kb-toggle (ends 20 dp from the edge).
                div().px_3().child(if self.search_cfg.t9 {
                    tang_ui::keyboard_glyph(t.bg()).into_any_element()
                } else {
                    div().font_weight(gpui::FontWeight::BOLD).child("T9").into_any_element()
                }),
            )))
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        // The app's bundled ramp faces, so screenshots match the device.
        let fonts: Vec<std::borrow::Cow<'static, [u8]>> = [
            &include_bytes!("../../app/assets/fonts/Shrikhand-Regular.ttf")[..],
            &include_bytes!("../../app/assets/fonts/Righteous-Regular.ttf")[..],
            &include_bytes!("../../app/assets/fonts/DMMono-Regular.ttf")[..],
        ]
        .map(std::borrow::Cow::Borrowed)
        .to_vec();
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("load fonts: {e:#}");
        }
        let bounds = Bounds::centered(None, size(px(412.), px(915.)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |_, cx| cx.new(Preview::new),
        )
        .unwrap();
        // PREVIEW_FONT_SCALE=1.3 stands in for Android's system font size.
        if let Some(fs) = std::env::var("PREVIEW_FONT_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
            tang_ui::set_font_scale(fs);
        }
        // PREVIEW_REDUCE_MOTION=1 starts with reduce motion on (Ctrl+R toggles).
        if std::env::var_os("PREVIEW_REDUCE_MOTION").is_some() {
            cx.set_reduce_motion(true);
        }
        cx.activate(true);
    });
}
