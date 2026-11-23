//! Phase 1 spike. Checks, on device:
//! 1. selectable as Home   2. full-screen with insets   3. 200-item fling list
//! 4. soft keyboard text   5. survives pause/resume/rotation
//! On-screen HUD shows frame interval so jank is visible without tooling.
#![cfg(target_os = "android")]

use std::sync::Mutex;
use std::time::Instant;

use gpui::{div, prelude::*, px, rgb, uniform_list, App, Application, Context, MouseDownEvent, SharedString, Window, WindowOptions};
use gpui_mobile::android::jni;

const BG: u32 = 0x1a1b26;
const FG: u32 = 0xc0caf5;
const DIM: u32 = 0x565f89;
const ACCENT: u32 = 0x7aa2f7;
const SURFACE: u32 = 0x24283b;

/// Text committed by the soft keyboard, drained on the next render.
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Spike {
    items: Vec<SharedString>,
    query: String,
    focused: bool,
    last_frame: Instant,
    worst_ms: f32,
    avg_ms: f32,
    insets: (f32, f32),
}

impl Spike {
    fn new() -> Self {
        let words = ["Alacritty", "Browser", "Calendar", "Camera", "Clock", "Contacts", "Files", "Gallery", "Maps", "Messages", "Music", "Notes", "Phone", "Settings", "Signal", "Terminal", "Vanadium", "Weather", "Auditor", "Molly"];
        let items = (0..200).map(|i| SharedString::from(format!("{} {}", words[i % words.len()], i / words.len() + 1))).collect();
        let insets = jni::platform()
            .and_then(|p| p.primary_window())
            .map(|w| { let i = w.safe_area_insets_logical(); (i.top, i.bottom) })
            .unwrap_or((0.0, 0.0));
        log::info!("spike: insets top={} bottom={}", insets.0, insets.1);
        Self { items, query: String::new(), focused: false, last_frame: Instant::now(), worst_ms: 0.0, avg_ms: 0.0, insets }
    }

    fn drain_input(&mut self) {
        for t in PENDING.lock().unwrap().drain(..) {
            match t.as_str() {
                "\x08" => { self.query.pop(); }
                "\n" => {}
                s => self.query.push_str(s),
            }
        }
    }

    fn track_frame(&mut self) {
        let dt = self.last_frame.elapsed().as_secs_f32() * 1000.0;
        self.last_frame = Instant::now();
        if dt < 100.0 { // ignore idle gaps
            self.avg_ms = self.avg_ms * 0.9 + dt * 0.1;
            self.worst_ms = self.worst_ms.max(dt);
        }
    }
}

impl Render for Spike {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drain_input();
        self.track_frame();
        let q = self.query.to_lowercase();
        let visible: Vec<SharedString> = self.items.iter().filter(|s| s.to_lowercase().contains(&q)).cloned().collect();
        let count = visible.len();
        let hud = format!("frame {:.1} ms avg · worst {:.1} ms · {} items", self.avg_ms, self.worst_ms, count);
        let shown = if self.query.is_empty() && !self.focused { "Search apps…".to_string() } else { format!("{}▏", self.query) };

        div()
            .size_full()
            .bg(rgb(BG))
            .flex()
            .flex_col()
            .pt(px(self.insets.0))
            .pb(px(self.insets.1))
            .child(div().px_4().py_1().text_xs().text_color(rgb(DIM)).child(hud))
            .child(
                div()
                    .id("search")
                    .mx_4().my_2().px_4().py_3()
                    .rounded(px(24.))
                    .bg(rgb(SURFACE))
                    .text_color(rgb(if self.query.is_empty() { DIM } else { FG }))
                    .child(shown)
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        log::info!("spike: search tapped -> show_keyboard");
                        this.focused = true;
                        gpui_mobile::set_text_input_callback(Some(Box::new(|t: &str| PENDING.lock().unwrap().push(t.to_string()))));
                        gpui_mobile::show_keyboard();
                        cx.notify();
                    })),
            )
            .child(
                uniform_list("apps", count, move |range, _w, _cx| {
                    range.map(|i| {
                        div()
                            .id(i)
                            .h(px(56.))
                            .px_4()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().size(px(36.)).rounded(px(10.)).bg(rgb(ACCENT)))
                            .child(div().text_color(rgb(FG)).child(visible[i].clone()))
                    }).collect()
                })
                .flex_1(),
            )
    }
}

#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("spike"));
    jni::install_panic_hook();
    let _platform = jni::init_platform(&app);
    let Some(shared) = jni::shared_platform() else { log::error!("no platform"); return };
    Application::with_platform(shared.into_rc()).run(|cx: &mut App| {
        cx.open_window(WindowOptions::default(), |_w, cx| cx.new(|_| Spike::new())).expect("open window");
    });
}
