//! `--script steps.toml`: drive the UI with synthetic touches and keys, take
//! screenshots, assert on what Tang asked "Android" to do. Coordinates are
//! logical px (dp) from the window's top-left, like `adb shell input` / 2.625.
//!
//! ```toml
//! [[step]]
//! tap = [205, 870]           # also: long_press = [x, y]
//! [[step]]
//! drag = [205, 700, 205, 200] # finger path; ms = 300 by default (fling: ms = 80)
//! ms = 120
//! [[step]]
//! type = "vana"              # into whichever field has the IME up
//! key = "enter"              # back | home | enter | backspace | hide_ime
//! [[step]]
//! wait = 800                 # ms to settle before the shot (default 400)
//! shot = "search"            # → <shots>/NN-search.png
//! expect_log = "launch app.vanadium.browser"  # fails the run when missing
//! ```

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{point, px, AnyWindowHandle, App, AsyncApp, PlatformInput, TouchEvent, TouchId, TouchPhase, Window};
use launcher_android_bridge::events::{self, BridgeEvent};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub tap: Option<[f32; 2]>,
    pub long_press: Option<[f32; 2]>,
    pub drag: Option<[f32; 4]>,
    pub ms: Option<u64>,
    #[serde(rename = "type")]
    pub text: Option<String>,
    pub key: Option<String>,
    pub wait: Option<u64>,
    pub shot: Option<String>,
    pub expect_log: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Script {
    #[serde(default)]
    step: Vec<Step>,
}

pub fn shot_path(dir: &Path, name: &str) -> PathBuf {
    let _ = std::fs::create_dir_all(dir);
    let n = std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0);
    dir.join(format!("{n:02}-{name}.png"))
}

/// Save the next frame GPUI presents (patched gpui-pre-wgpu readback; works
/// with the window hidden behind others, no compositor access needed).
pub fn screenshot(window: &mut Window, out: &Path) -> bool {
    let out = out.to_path_buf();
    gpui_wgpu::frame_capture::request(Box::new(move |w, h, rgba| {
        match image::RgbaImage::from_raw(w, h, rgba).map(|img| img.save(&out)) {
            Some(Ok(())) => log::info!("screenshot {} ({w}x{h})", out.display()),
            Some(Err(e)) => log::error!("screenshot {}: {e}", out.display()),
            None => log::error!("screenshot: bad buffer"),
        }
    }));
    window.refresh();
    true
}

static NEXT_TOUCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 40);

fn touch(h: AnyWindowHandle, cx: &mut AsyncApp, id: u64, phase: TouchPhase, x: f32, y: f32) {
    // A real cursor moves there first; GPUI's click / hover hit-testing
    // follows the pointer position, which touches alone don't update.
    if phase != TouchPhase::Moved {
        let mv = gpui::MouseMoveEvent { position: point(px(x), px(y)), pressed_button: None, modifiers: Default::default() };
        let _ = with_window(cx, h, |_, window, cx| {
            window.dispatch_event(PlatformInput::MouseMove(mv), cx);
        });
    }
    let ev = TouchEvent { id: TouchId(id), phase, position: point(px(x), px(y)), predicted_position: None, force: None };
    let _ = with_window(cx, h, |_, window, cx| {
        window.dispatch_event(PlatformInput::Touch(ev), cx);
        window.refresh();
    });
}

fn with_window<R>(cx: &mut AsyncApp, h: AnyWindowHandle, f: impl FnOnce(gpui::AnyView, &mut Window, &mut App) -> R) -> Option<R> {
    cx.update(|cx| h.update(cx, f).ok())
}

async fn sleep(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

async fn path(h: AnyWindowHandle, cx: &mut AsyncApp, pts: [f32; 4], ms: u64, hold_ms: u64) {
    let id = NEXT_TOUCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let [x0, y0, x1, y1] = pts;
    touch(h, cx, id, TouchPhase::Started, x0, y0);
    if hold_ms > 0 {
        sleep(cx, hold_ms).await;
    }
    // ~120 Hz samples, like the 10a's touch rate.
    let n = (ms / 8).max(1);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        sleep(cx, 8).await;
        touch(h, cx, id, TouchPhase::Moved, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
    }
    touch(h, cx, id, TouchPhase::Ended, x1, y1);
}

pub fn run(file: PathBuf, shots: PathBuf, exit: bool, h: AnyWindowHandle, cx: &mut App) {
    let script: Script = match std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|s| toml::from_str(&s).map_err(|e| e.to_string())) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("script {}: {e}", file.display());
            std::process::exit(2);
        }
    };
    cx.spawn(async move |cx| {
        log::info!("script: {} steps", script.step.len());
        // Let the first frames, icons and the palette land.
        sleep(cx, 1500).await;
        let mut failed = 0;
        for (i, s) in script.step.iter().enumerate() {
            log::info!("step {i}: {s:?}");
            if let Some([x, y]) = s.tap {
                path(h, cx, [x, y, x, y], 0, 60).await;
            }
            if let Some([x, y]) = s.long_press {
                path(h, cx, [x, y, x, y], 0, s.ms.unwrap_or(700)).await;
            }
            if let Some(d) = s.drag {
                path(h, cx, d, s.ms.unwrap_or(300), 0).await;
            }
            if let Some(t) = &s.text {
                for ch in t.chars() {
                    let _ = cx.update(|_| gpui_mobile::commit_text(&ch.to_string()));
                    let _ = with_window(cx, h, |_, w, _| w.refresh());
                    sleep(cx, 40).await;
                }
            }
            if let Some(k) = s.key.as_deref() {
                match k {
                    "back" => events::send(BridgeEvent::Back),
                    "home" => events::send(BridgeEvent::Home),
                    "enter" => drop(cx.update(|_| gpui_mobile::commit_text("\n"))),
                    "backspace" => drop(cx.update(|_| gpui_mobile::commit_text("\x08"))),
                    "hide_ime" => gpui_mobile::hide_keyboard(),
                    other => log::error!("step {i}: unknown key {other}"),
                }
                let _ = with_window(cx, h, |_, w, _| w.refresh());
            }
            sleep(cx, s.wait.unwrap_or(400)).await;
            if let Some(name) = &s.shot {
                let p = shot_path(&shots, name);
                let _ = with_window(cx, h, |_, w, _| {
                    screenshot(w, &p);
                });
                // The frame is read back on the next draw.
                for _ in 0..50 {
                    sleep(cx, 20).await;
                    if p.exists() {
                        break;
                    }
                }
                if !p.exists() {
                    log::error!("step {i}: FAIL screenshot {} not written", p.display());
                    failed += 1;
                }
            }
            if let Some(want) = &s.expect_log {
                let log = launcher_android_bridge::host::LOG.lock().unwrap().clone();
                if log.iter().any(|l| l.contains(want.as_str())) {
                    log::info!("step {i}: ok, saw {want:?}");
                } else {
                    log::error!("step {i}: FAIL expected {want:?} in host log {log:?}");
                    failed += 1;
                }
            }
        }
        if failed > 0 {
            eprintln!("script: {failed} expectation(s) failed");
        } else {
            eprintln!("script: ok ({} steps)", script.step.len());
        }
        if exit {
            std::process::exit(if failed > 0 { 1 } else { 0 });
        }
    })
    .detach();
}
