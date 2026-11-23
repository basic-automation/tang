//! `cargo run -p preview` — the search screen on the desktop, phone-sized.
//! Type to search · Enter "launches" the top hit (records usage)
//! Tab cycles themes · themes dir: ~/.config/omarchy/themes (live reload)

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, FocusHandle, KeyDownEvent, SharedString,
    StyledText, HighlightStyle, Window, WindowBounds, WindowOptions,
};
use launcher_core::{search, App as LApp, Config, Hit, SearchConfig, Source, Usage};
use launcher_theme::{Rgb, ThemeStore};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn c(x: Rgb) -> gpui::Rgba {
    rgb(x.0)
}

fn fake_apps(cfg: &SearchConfig) -> Vec<LApp> {
    use launcher_core::Role::*;
    // (label, package, roles) — on device, roles come from intent filters.
    let apps: &[(&str, &str, &[launcher_core::Role])] = &[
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
        Self {
            apps: fake_apps(&config.search),
            search_cfg: config.search.clone(),
            usage: Usage::default(),
            query: String::new(),
            themes: ThemeStore::new(dir),
            focus: cx.focus_handle(),
            status: "type to search · enter launches · tab = next theme".into(),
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
        match k.key.as_str() {
            "backspace" => { self.query.pop(); }
            "escape" => self.query.clear(),
            "tab" => self.next_theme(),
            "enter" => {
                if let Some(h) = search(&self.apps, &self.query, &self.usage, now(), &self.search_cfg).first() {
                    let app = &self.apps[h.index];
                    self.usage.record(&app.id, now());
                    self.status = format!("launched {}", app.label);
                    self.query.clear();
                }
            }
            _ => {
                if let Some(ch) = &k.key_char {
                    if !k.modifiers.control && !k.modifiers.platform {
                        self.query.push_str(ch);
                    }
                }
            }
        }
        cx.notify();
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
        div()
            .h(px(56.))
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
        let t = self.themes.active().clone();
        // Home stays clean: results only appear once you start typing.
        let hits = if self.query.is_empty() { vec![] } else { search(&self.apps, &self.query, &self.usage, now(), &self.search_cfg) };
        let shown = if self.query.is_empty() { "Search apps…".to_string() } else { format!("{}▏", self.query) };
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .bg(c(t.bg()))
            .flex()
            .flex_col()
            // Status up top, out of the thumb zone.
            .child(div().px_4().pt_6().pb_2().text_xs().text_color(c(t.text_dim())).child(format!("{} · {}", t.name, self.status)))
            // Results grow upward from the search box: best hit sits right above it.
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .overflow_hidden()
                    .children(hits.iter().take(self.search_cfg.max_results).rev().map(|h| self.row(h))),
            )
            .child(
                div()
                    .mx_4().mt_2().mb_6().px_4().py_3()
                    .rounded(px(24.))
                    .bg(c(t.surface()))
                    .text_color(c(if self.query.is_empty() { t.text_dim() } else { t.text() }))
                    .child(shown),
            )
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(412.), px(915.)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |_, cx| cx.new(Preview::new),
        )
        .unwrap();
        cx.activate(true);
    });
}
