//! `cargo run -p preview` — the search screen on the desktop, phone-sized.
//! Type to search · Enter "launches" the top hit (records usage)
//! Tab cycles themes · themes dir: ~/.config/omarchy/themes (live reload)

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, FocusHandle, KeyDownEvent, SharedString,
    StyledText, HighlightStyle, Window, WindowBounds, WindowOptions,
};
use launcher_core::{search, App as LApp, Hit, Usage};
use launcher_theme::{Rgb, ThemeStore};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn c(x: Rgb) -> gpui::Rgba {
    rgb(x.0)
}

fn fake_apps() -> Vec<LApp> {
    [
        "Alacritty", "Auditor", "Browser", "Calculator", "Calendar", "Camera", "Clock", "Contacts",
        "Element", "F-Droid", "Files", "Gallery", "Maps", "Messages", "Molly", "Music", "Notes",
        "Obtainium", "Phone", "Settings", "Signal", "Syncthing", "Terminal", "Vanadium", "Weather",
    ]
    .iter()
    .map(|l| LApp::new(format!("org.fake.{}/Main", l.to_lowercase()).as_str(), *l))
    .collect()
}

struct Preview {
    apps: Vec<LApp>,
    usage: Usage,
    query: String,
    themes: ThemeStore,
    focus: FocusHandle,
    status: String,
}

impl Preview {
    fn new(cx: &mut Context<Self>) -> Self {
        let dir = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/omarchy/themes"));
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
            apps: fake_apps(),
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
                if let Some(h) = search(&self.apps, &self.query, &self.usage, now()).first() {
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
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.focus(&self.focus, cx);
        let t = self.themes.active().clone();
        let hits = search(&self.apps, &self.query, &self.usage, now());
        let shown = if self.query.is_empty() { "Search apps…".to_string() } else { format!("{}▏", self.query) };
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .bg(c(t.bg()))
            .flex()
            .flex_col()
            .child(
                div()
                    .mx_4().mt_6().mb_2().px_4().py_3()
                    .rounded(px(24.))
                    .bg(c(t.surface()))
                    .text_color(c(if self.query.is_empty() { t.text_dim() } else { t.text() }))
                    .child(shown),
            )
            .child(div().flex_1().flex().flex_col().children(hits.iter().take(12).map(|h| self.row(h))))
            .child(div().px_4().py_2().text_xs().text_color(c(t.text_dim())).child(format!("{} · {}", t.name, self.status)))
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
