//! `--script steps.toml`: drive the UI with synthetic touches and keys, take
//! screenshots, assert on what Tang asked "Android" to do. Coordinates are
//! logical px (dp) from the window's top-left, like `adb shell input` / 2.625.
//!
//! ```toml
//! [[step]]
//! tap = [205, 870]           # also: long_press = [x, y]
//! [[step]]
//! drag = [205, 700, 205, 200] # finger path; ms = 300 by default (fling: ms = 80)
//! release = false             # with drag: keep the finger down (shot mid-drag);
//! move_held = [x, y]           # later step: move the held drag there (still down)
//! release_at = [x, y]          # later step: continue the held drag there and lift
//! ms = 120
//! [[step]]
//! type = "vana"              # into whichever field has the IME up
//! key = "enter"              # back | home | enter | backspace | hide_ime | ime_back (keyboard eats Back)
//!                            # within one step `type` runs before `key`; to edit
//!                            # committed text (e.g. backspace then retype) use
//!                            # two steps
//! [[step]]
//! wait = 800                 # ms to settle before the shot (default 400)
//! shot = "search"            # → <shots>/NN-search.png
//! notify = "0\tapp.grapheneos.camera\t3\tTitle\tText"  # Android reports these notifications
//! expect_log = "launch app.vanadium.browser"  # fails the run when missing
//! ```

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{point, px, AnyWindowHandle, App, AsyncApp, PlatformInput, TouchEvent, TouchId, TouchPhase, Window};
use tang_android_bridge::events::{self, BridgeEvent};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub tap: Option<Target>,
    pub long_press: Option<Target>,
    /// Two quick taps (30 ms down, 60 ms apart): the field's double-tap.
    pub double_tap: Option<Target>,
    pub drag: Option<[f32; 4]>,
    pub ms: Option<u64>,
    /// Hold the finger still this long before a `drag` moves (long-press drag).
    pub hold: Option<u64>,
    /// `false`: the `drag` keeps the finger down at its end (the step's shot
    /// shows the drag in flight); a later `release_at` moves on and lifts.
    pub release: Option<bool>,
    /// Continue the held drag to `[x, y]` (over `ms`) and lift.
    pub release_at: Option<[f32; 2]>,
    /// Move the held drag to `[x, y]` (over `ms`) and keep it down.
    pub move_held: Option<[f32; 2]>,
    #[serde(rename = "type")]
    pub text: Option<String>,
    pub key: Option<String>,
    /// Android reports these active notifications (`events::parse_notifs` format).
    pub notify: Option<String>,
    pub wait: Option<u64>,
    pub shot: Option<String>,
    pub expect_log: Option<String>,
    /// Fail unless an on-screen node's label contains this (a11y tree).
    pub expect_text: Option<String>,
    /// Fail if an on-screen node's label contains this.
    pub expect_no_text: Option<String>,
    /// Fail unless the page dots have reached at least this page number (the
    /// "Page N of M" node). Spring-loaded turns fire on a wall-clock cadence,
    /// so check overhead can only make the count higher, never lower: assert a
    /// floor, not an exact page, or the expectation races the turn alarm.
    pub expect_page_min: Option<u32>,
    /// `["layout.toml", "needle"]`: fail unless files/<path> contains needle
    /// (what Tang persisted; read after the step's wait).
    pub expect_file: Option<[String; 2]>,
    /// Log every on-screen node (label + dp rect), to write targets.
    #[serde(default)]
    pub dump: bool,
    /// Accessibility audit of what is on screen: every clickable node at
    /// least 48 × 48 dp, and no two clickable nodes partly overlapping (> 1 dp).
    #[serde(default)]
    pub a11y_audit: bool,
}

/// Problems [`Step::a11y_audit`] finds, one line each.
/// The highest page number among the on-screen "Page N of M" dot nodes.
fn max_page_shown() -> Option<u32> {
    tang_android_bridge::a11y::nodes()
        .into_iter()
        .filter_map(|n| {
            let rest = n.text.strip_prefix("Page ")?;
            let num: String = rest.chars().take_while(char::is_ascii_digit).collect();
            num.parse().ok()
        })
        .max()
}

pub fn a11y_audit(nodes: &[tang_android_bridge::a11y::Node]) -> Vec<String> {
    const CLICK: u16 = tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::LONG_CLICKABLE;
    let click: Vec<_> = nodes.iter().filter(|n| n.flags & CLICK != 0).collect();
    let mut out = vec![];
    // A row cut off at the bottom of the screen (a list scrolled past the
    // edge) reports only its visible sliver: not a sizing problem.
    let screen_bottom = nodes.iter().map(|n| n.rect[3]).fold(0.0f32, f32::max);
    for n in &click {
        let [l, t, r, b] = dp(n.rect);
        if r - l >= 47.5 && b >= screen_bottom - 1.0 && b - t < 47.5 {
            continue;
        }
        // Documented exception (docs/audits/a11y-hit-areas.md): the A–Z rail's
        // 27 letters share the screen height; nodes are 48 dp wide.
        if n.text.starts_with("Jump to ") && r - l >= 47.5 {
            continue;
        }
        if r - l < 47.5 || b - t < 47.5 {
            out.push(format!("small {:?} {:.0}×{:.0} dp", n.text, r - l, b - t));
        }
    }
    for (i, a) in click.iter().enumerate() {
        for b in &click[i + 1..] {
            let w = a.rect[2].min(b.rect[2]) - a.rect[0].max(b.rect[0]);
            let h = a.rect[3].min(b.rect[3]) - a.rect[1].max(b.rect[1]);
            // One fully inside the other is a nested control (the pill's
            // keyboard key): the inner one is painted on top and TalkBack
            // explore-by-touch reaches it first. Only partial overlaps count.
            let inside = |p: &[f32; 4], q: &[f32; 4]| p[0] >= q[0] - 0.5 && p[1] >= q[1] - 0.5 && p[2] <= q[2] + 0.5 && p[3] <= q[3] + 0.5;
            if w > 1.0 && h > 1.0 && !inside(&a.rect, &b.rect) && !inside(&b.rect, &a.rect) {
                out.push(format!("overlap {:?} × {:?} by {:.0}×{:.0} dp", a.text, b.text, w, h));
            }
        }
    }
    out
}

/// `[x, y]` in dp, or an element's accessibility label (substring,
/// case-insensitive, topmost match): follows the element wherever it is
/// (the search pill rides up on the IME). `"label@0.2"`: 20 % in from its left.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Target {
    At([f32; 2]),
    Label(String),
}

impl Target {
    fn resolve(&self) -> Option<[f32; 2]> {
        match self {
            Target::At(p) => Some(*p),
            // `"?any:N"`: the (N mod count)-th on-screen node, for fuzzing
            // (scripts/desktop/fuzz.py): walks whatever UI is up.
            Target::Label(l) if l.starts_with("?any:") => {
                let k: usize = l[5..].parse().ok()?;
                let ns: Vec<_> = tang_android_bridge::a11y::nodes()
                    .into_iter()
                    .filter(|n| n.rect[2] > n.rect[0] && n.rect[3] > n.rect[1])
                    .collect();
                let n = ns.get(k % ns.len().max(1))?;
                let [l, t, r, b] = dp(n.rect);
                log::info!("script: any → {:?} [{l:.0},{t:.0},{r:.0},{b:.0}]", n.text);
                Some([(l + r) / 2.0, (t + b) / 2.0])
            }
            Target::Label(l) => {
                let (name, fx) = match l.rsplit_once('@') {
                    Some((n, f)) if f.parse::<f32>().is_ok() => (n, f.parse::<f32>().unwrap()),
                    _ => (l.as_str(), 0.5),
                };
                let n = tang_android_bridge::a11y::find(name)?;
                let [l, t, r, b] = dp(n.rect);
                Some([l + (r - l) * fx, (t + b) / 2.0])
            }
        }
    }
}

/// a11y node rects are physical px (what TalkBack gets); taps are dp.
fn dp(r: [f32; 4]) -> [f32; 4] {
    let s = tang_android_bridge::host::density();
    let s = if s > 0.0 { s } else { 1.0 };
    r.map(|v| v / s)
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

/// A drag left down by `release = false`: (touch id, x, y).
static HELD: std::sync::Mutex<Option<(u64, f32, f32)>> = std::sync::Mutex::new(None);

async fn path(h: AnyWindowHandle, cx: &mut AsyncApp, pts: [f32; 4], ms: u64, hold_ms: u64) {
    path_to(h, cx, pts, ms, hold_ms, true).await;
}

async fn path_to(h: AnyWindowHandle, cx: &mut AsyncApp, pts: [f32; 4], ms: u64, hold_ms: u64, lift: bool) {
    let id = NEXT_TOUCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let [x0, y0, x1, y1] = pts;
    touch(h, cx, id, TouchPhase::Started, x0, y0);
    moves(h, cx, id, pts, ms, hold_ms).await;
    if lift {
        touch(h, cx, id, TouchPhase::Ended, x1, y1);
    } else {
        *HELD.lock().unwrap() = Some((id, x1, y1));
    }
}

/// Move a held drag to (x1, y1), still down.
async fn move_held(h: AnyWindowHandle, cx: &mut AsyncApp, x1: f32, y1: f32, ms: u64) -> bool {
    let Some((id, x0, y0)) = *HELD.lock().unwrap() else { return false };
    moves(h, cx, id, [x0, y0, x1, y1], ms, 0).await;
    *HELD.lock().unwrap() = Some((id, x1, y1));
    true
}

/// Continue a held drag to (x1, y1) and lift.
async fn release_held(h: AnyWindowHandle, cx: &mut AsyncApp, x1: f32, y1: f32, ms: u64) -> bool {
    let Some((id, x0, y0)) = HELD.lock().unwrap().take() else { return false };
    moves(h, cx, id, [x0, y0, x1, y1], ms, 0).await;
    touch(h, cx, id, TouchPhase::Ended, x1, y1);
    true
}

async fn moves(h: AnyWindowHandle, cx: &mut AsyncApp, id: u64, pts: [f32; 4], ms: u64, hold_ms: u64) {
    let [x0, y0, x1, y1] = pts;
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
            log::debug!("step {i}: {s:?}");
            for (t, hold, n) in [(&s.tap, 60, 1), (&s.long_press, s.ms.unwrap_or(700), 1), (&s.double_tap, 30, 2)] {
                let Some(t) = t else { continue };
                match t.resolve() {
                    Some([x, y]) => {
                        for k in 0..n {
                            if k > 0 {
                                sleep(cx, 60).await;
                            }
                            path(h, cx, [x, y, x, y], 0, hold).await;
                        }
                    }
                    None if matches!(t, Target::Label(l) if l.starts_with("?any:")) => log::info!("step {i}: any: no nodes"),
                    None => {
                        log::error!("step {i}: FAIL no element {t:?} on screen");
                        failed += 1;
                    }
                }
            }
            if let Some(d) = s.drag {
                path_to(h, cx, d, s.ms.unwrap_or(300), s.hold.unwrap_or(0), s.release.unwrap_or(true)).await;
            }
            if let Some([x, y]) = s.move_held {
                if !move_held(h, cx, x, y, s.ms.unwrap_or(300)).await {
                    log::error!("step {i}: FAIL move_held with no held drag");
                    failed += 1;
                }
            }
            if let Some([x, y]) = s.release_at {
                if !release_held(h, cx, x, y, s.ms.unwrap_or(300)).await {
                    log::error!("step {i}: FAIL release_at with no held drag");
                    failed += 1;
                }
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
                    "back" => {
                        if !gpui_mobile::ime_back() {
                            events::send(BridgeEvent::Back);
                        }
                    }
                    "back_system" => events::send(BridgeEvent::Back),
                    // The phone's keyboard eating Back: the IME inset rises and
                    // falls (what Android reports), no Back reaches the app.
                    "ime_back" => {
                        gpui_mobile::hide_keyboard();
                        let mut ins = *events::INSETS.lock().unwrap();
                        ins[4] = 300.0;
                        events::send(BridgeEvent::Insets(ins));
                        ins[4] = 0.0;
                        events::send(BridgeEvent::Insets(ins));
                    }
                    "home" => events::send(BridgeEvent::Home),
                    "enter" => drop(cx.update(|_| gpui_mobile::commit_text("\n"))),
                    "backspace" => drop(cx.update(|_| gpui_mobile::commit_text("\x08"))),
                    "hide_ime" => gpui_mobile::hide_keyboard(),
                    k @ ("left" | "right" | "home_caret" | "end" | "delete" | "select_all" | "copy" | "cut" | "paste" | "shift_left" | "shift_right") => {
                        let (key, ctrl, shift) = match k {
                            "select_all" => ("a", true, false),
                            "copy" => ("c", true, false),
                            "cut" => ("x", true, false),
                            "paste" => ("v", true, false),
                            "home_caret" => ("home", false, false),
                            "shift_left" => ("left", false, true),
                            "shift_right" => ("right", false, true),
                            k => (k, false, false),
                        };
                        let _ = cx.update(|_| gpui_mobile::ime_edit_key(key, ctrl, shift));
                    }
                    other => log::error!("step {i}: unknown key {other}"),
                }
                let _ = with_window(cx, h, |_, w, _| w.refresh());
            }
            if let Some(n) = &s.notify {
                *events::NOTIFICATIONS.lock().unwrap() = events::parse_notifs(n);
                events::send(BridgeEvent::NotificationsChanged);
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
            if s.dump {
                for n in tang_android_bridge::a11y::nodes() {
                    let [l, t, r, b] = dp(n.rect);
                    eprintln!("  node {:?} [{l:.0},{t:.0} {r:.0},{b:.0}]", n.text);
                }
            }
            if s.a11y_audit {
                let bad = a11y_audit(&tang_android_bridge::a11y::nodes());
                if bad.is_empty() {
                    log::info!("step {i}: a11y audit ok");
                } else {
                    for b in &bad {
                        log::error!("step {i}: a11y {b}");
                    }
                    failed += 1;
                }
            }
            if let Some(want) = &s.expect_text {
                if tang_android_bridge::a11y::find(want).is_some() {
                    log::info!("step {i}: ok, on screen {want:?}");
                } else {
                    let seen: Vec<String> = tang_android_bridge::a11y::nodes().into_iter().map(|n| n.text).collect();
                    log::error!("step {i}: FAIL {want:?} not on screen; nodes: {seen:?}");
                    failed += 1;
                }
            }
            if let Some(bad) = &s.expect_no_text {
                if tang_android_bridge::a11y::find(bad).is_some() {
                    log::error!("step {i}: FAIL {bad:?} is on screen");
                    failed += 1;
                }
            }
            if let Some(min) = s.expect_page_min {
                match max_page_shown() {
                    Some(n) if n >= min => log::info!("step {i}: ok, page dots reached {n} ≥ {min}"),
                    seen => {
                        log::error!("step {i}: FAIL page dots at {seen:?}, need ≥ {min}");
                        failed += 1;
                    }
                }
            }
            if let Some([f, needle]) = &s.expect_file {
                let p = tang_android_bridge::actions::files_dir().join(f);
                if std::fs::read_to_string(&p).is_ok_and(|t| t.contains(needle.as_str())) {
                    log::info!("step {i}: ok, {f} has {needle:?}");
                } else {
                    log::error!("step {i}: FAIL {} lacks {needle:?}", p.display());
                    failed += 1;
                }
            }
            if let Some(want) = &s.expect_log {
                let log = tang_android_bridge::host::LOG.lock().unwrap().clone();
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
            // Like Android leaving: pause first so state.toml is written
            // (theme/look changes save on pause), then give it a moment.
            events::send(BridgeEvent::Paused);
            sleep(cx, 800).await;
            std::process::exit(if failed > 0 { 1 } else { 0 });
        }
    })
    .detach();
}
