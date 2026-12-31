//! `scripts/desktop.sh` — the real Tang UI in a phone-sized desktop window.
//!
//! The app sources (`crates/app/src`) are compiled here unchanged: the bridge
//! swaps its JNI modules for `android-bridge/src/host`, and `gpui_mobile` is
//! `crates/desktop/shim`. Left mouse = one finger (patched gpui-pre-linux),
//! the keyboard is the IME while a field has it up. See docs/dev/desktop.md.

#[path = "../../app/src/a11y.rs"]
mod a11y;
#[path = "../../app/src/persist.rs"]
mod persist;
#[path = "../../app/src/popup.rs"]
mod popup;
#[path = "../../app/src/ui.rs"]
#[allow(dead_code)]
mod ui;

mod logger;
mod script;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{div, img, prelude::*, px, size, AnyView, App, Bounds, Context, ObjectFit, Window, WindowBounds, WindowOptions};
use tang_android_bridge::events::{self, BridgeEvent, INSETS};
use tang_android_bridge::host;

/// Pixel 10a panel, physical px.
const PHONE_W: f32 = 1080.0;
const PHONE_H: f32 = 2424.0;

pub struct Opts {
    pub density: f32,
    pub script: Option<PathBuf>,
    pub shots: PathBuf,
    pub exit_after_script: bool,
}

fn usage() -> ! {
    eprintln!(
        "tang-desktop [--data DIR] [--density 2.625] [--night|--day] [--script steps.toml] [--shots DIR] [--stay]\n\
         keys: Esc = Back (hides the IME first), Ctrl+H / Home = Home, F12 = screenshot, Ctrl+V = paste into the field"
    );
    std::process::exit(2)
}

fn parse_args() -> Opts {
    let mut o = Opts { density: 2.625, script: None, shots: PathBuf::from("target/desktop-shots"), exit_after_script: true };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| usage());
        match a.as_str() {
            // SAFETY (set_var): single-threaded, before GPUI or any reader starts.
            "--data" => unsafe { std::env::set_var("TANG_DATA_DIR", val()) },
            "--density" => o.density = val().parse().unwrap_or_else(|_| usage()),
            "--night" => unsafe { std::env::set_var("TANG_NIGHT", "1") },
            "--day" => unsafe { std::env::set_var("TANG_NIGHT", "0") },
            "--script" => {
                o.script = Some(val().into());
                // Element targeting / expect_text read the a11y tree.
                unsafe { std::env::set_var("TANG_A11Y", "1") };
            }
            "--shots" => o.shots = val().into(),
            "--stay" => o.exit_after_script = false,
            "-h" | "--help" => usage(),
            _ => usage(),
        }
    }
    o
}

/// The fake home screen: system wallpaper behind Tang's transparent window.
struct Root {
    launcher: AnyView,
    wallpaper: Option<Arc<gpui::Image>>,
    gen: u64,
}

impl Root {
    fn load_wallpaper(&mut self) {
        self.gen = host::WALLPAPER_GEN.load(std::sync::atomic::Ordering::Relaxed);
        // The theme shim writes a default on first palette read; force it now.
        let _ = tang_android_bridge::theme::wallpaper_seed();
        self.wallpaper = std::fs::read(host::wallpaper_path()).ok().map(|b| {
            let fmt = image::guess_format(&b).ok().and_then(|f| gpui::ImageFormat::from_mime_type(f.to_mime_type())).unwrap_or(gpui::ImageFormat::Png);
            if emboss_on() {
                // Prototype: the renderer draws the wallpaper itself, raised under the icons.
                if let Ok(im) = image::load_from_memory(&b) {
                    let im = im.to_rgba8();
                    gpui_wgpu::emboss::set_wallpaper(Some((im.width(), im.height(), im.into_raw())));
                }
            }
            Arc::new(gpui::Image::from_bytes(fmt, b))
        });
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // The compositor's scale can arrive after the window opens (cage sends
        // it late); keep the shims' px↔dp in step with what a11y rects use.
        let s = window.scale_factor();
        *gpui_mobile::android::jni::SCALE.lock().unwrap() = s;
        *host::DENSITY.lock().unwrap() = s;
        if emboss_on() {
            // The app drives the sheet itself while its flag file exists.
            let app_drives = tang_android_bridge::actions::files_dir().join("emboss").exists();
            if !app_drives && gpui_wgpu::emboss::set_shapes(emboss_shapes(s)) {
                window.on_next_frame(|w, _| w.refresh());
            }
            return div().size_full().child(div().absolute().inset_0().child(self.launcher.clone()));
        }
        div()
            .size_full()
            .bg(gpui::black())
            .child(div().absolute().inset_0().children(self.wallpaper.clone().map(|w| img(w).size_full().object_fit(ObjectFit::Cover))))
            .child(div().absolute().inset_0().child(self.launcher.clone()))
    }
}

/// Prototype (`TANG_EMBOSS=1`): wallpaper raised under the home icons and the command bar.
fn emboss_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("TANG_EMBOSS").is_ok_and(|v| v == "1"))
}

/// Shapes to raise, from the a11y tree (dp) at window scale `s`: app icons
/// (square ~50 dp nodes) and the command bar.
fn emboss_shapes(s: f32) -> Vec<gpui_wgpu::emboss::Shape> {
    use gpui_wgpu::emboss::{set_look, Look, Shape};
    let f = |v: f32| v * s;
    set_look(Look { band: f(30.0), refract: f(14.0), shade: 0.55, shadow: f(8.0), ..Look::default() });
    tang_android_bridge::a11y::nodes().into_iter().filter_map(|n| {
        let [l, t, r, b] = n.rect;
        let (w, h) = (r - l, b - t);
        if n.text.starts_with("Command bar") {
            return Some(Shape { rect: [f(l + 12.0), f(t + 12.0), f(r - 12.0), f(b - 12.0)], radius: f(22.0), height: f(9.0), finish: Default::default(), corners: [1.0; 4], clip: Shape::OPEN, squeeze: 1.0 });
        }
        ((40.0..=64.0).contains(&w) && (w - h).abs() < 2.0).then(|| Shape { rect: [f(l + 2.0), f(t + 2.0), f(r - 2.0), f(b - 2.0)], radius: f(15.0), height: f(12.0), finish: Default::default(), corners: [1.0; 4], clip: Shape::OPEN, squeeze: 1.0 })
    }).collect()
}

fn key_to_ime(k: &gpui::Keystroke) -> Option<String> {
    if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
        return None;
    }
    match k.key.as_str() {
        "backspace" => Some("\x08".into()),
        "enter" => Some("\n".into()),
        _ => k.key_char.clone(),
    }
}

fn main() {
    let opts = parse_args();
    logger::init();
    unsafe {
        std::env::set_var("GPUI_MOUSE_AS_TOUCH", "1");
        std::env::set_var("GPUI_FRAME_CAPTURE", "1");
        std::env::set_var("TANG_HOST_IME", "1");
        if std::env::var("TANG_EMBOSS").is_ok_and(|v| v == "1") { std::env::set_var("TANG_A11Y", "1"); }
    }
    *host::DENSITY.lock().unwrap() = opts.density;
    log::info!("tang-desktop: data dir {}", host::data_dir().display());

    gpui_platform::application().run(move |cx: &mut App| {
        let (w, h) = (PHONE_W / opts.density, PHONE_H / opts.density);
        let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
        let handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    app_id: Some("tang-desktop".into()),
                    titlebar: Some(gpui::TitlebarOptions { title: Some("Tang (desktop)".into()), ..Default::default() }),
                    is_resizable: false,
                    ..Default::default()
                },
                |window, cx| {
                    // The UI works in logical px = dp; the shims report "physical"
                    // px at the window's real scale so dp conversions round-trip.
                    *gpui_mobile::android::jni::SCALE.lock().unwrap() = window.scale_factor();
                    *host::DENSITY.lock().unwrap() = window.scale_factor();
                    let launcher = ui::root_view(cx);
                    cx.new(|_| {
                        let mut r = Root { launcher, wallpaper: None, gen: u64::MAX };
                        r.load_wallpaper();
                        r
                    })
                },
            )
            .expect("open window");

        // What LauncherActivity sends on start: insets (physical px) and resume.
        let safe = *gpui_mobile::android::jni::SAFE.lock().unwrap();
        let d = host::density();
        let ins = [safe.top * d, safe.bottom * d, 0.0, 0.0, 0.0];
        hyprland_float(w, h);
        *INSETS.lock().unwrap() = ins;
        events::send(BridgeEvent::Insets(ins));
        events::send(BridgeEvent::Resumed);

        cx.observe_keystrokes(move |e, window, cx| {
            let k = &e.keystroke;
            let ctrl = k.modifiers.control;
            if gpui_mobile::ime_edit_key(&k.key, ctrl, k.modifiers.shift) {
                window.refresh();
                return;
            }
            match k.key.as_str() {
                "f12" => {
                    let p = script::shot_path(&opts_shots(), "manual");
                    script::screenshot(window, &p);
                    return;
                }
                "home" => return events::send(BridgeEvent::Home),
                "h" if ctrl => return events::send(BridgeEvent::Home),
                "escape" => {
                    if !gpui_mobile::ime_back() {
                        events::send(BridgeEvent::Back);
                    }
                    return;
                }
                "v" if ctrl => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        gpui_mobile::commit_text(&t);
                    }
                    return;
                }
                _ => {}
            }
            if let Some(t) = key_to_ime(k) {
                gpui_mobile::commit_text(&t);
            }
            window.refresh();
        })
        .detach();

        // Wallpaper set by Tang (themes / bundles): redraw it.
        let root = handle;
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let gen = host::WALLPAPER_GEN.load(std::sync::atomic::Ordering::Relaxed);
            let _ = root.update(cx, |r, _w, cx| {
                if r.gen != gen {
                    r.load_wallpaper();
                    cx.notify();
                }
            });
        })
        .detach();

        if let Some(path) = opts.script.clone() {
            script::run(path, opts.shots.clone(), opts.exit_after_script, handle.into(), cx);
        }
        cx.activate(true);
    });
}

fn opts_shots() -> PathBuf {
    std::env::var_os("TANG_SHOTS").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target/desktop-shots"))
}

/// Tiling compositors would stretch the phone to a tile: float our own
/// window at phone size (Hyprland only; runtime dispatch, no config change).
fn hyprland_float(w: f32, h: f32) {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return;
    }
    let pid = std::process::id();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        let target = format!("pid:{pid}");
        let ws = std::env::var("TANG_HYPR_WORKSPACE").ok();
        // Hyprland ≥0.55 Lua dispatchers, then the classic syntax.
        let mut lua = vec![
            format!("hl.dsp.window.float({{ action = \"enable\", window = \"{target}\" }})"),
            format!("hl.dsp.window.resize({{ x = {}, y = {}, window = \"{target}\" }})", w.round(), h.round()),
        ];
        let mut classic = vec![format!("setfloating {target}"), format!("resizewindowpixel exact {} {},{target}", w.round(), h.round())];
        // `scripts/desktop.sh --headless`: park on the virtual output's workspace.
        if let Some(ws) = ws {
            lua.push(format!("hl.dsp.window.move({{ workspace = \"{ws}\", follow = false, window = \"{target}\" }})"));
            classic.push(format!("movetoworkspacesilent {ws},{target}"));
        }
        let ok = |args: &[&str]| {
            std::process::Command::new("hyprctl").args(args).output().is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("error"))
        };
        for (l, c) in lua.iter().zip(&classic) {
            if !ok(&["dispatch", l]) && !ok(&["dispatch", c]) {
                log::warn!("hyprctl: could not {c}");
            }
        }
    });
}
