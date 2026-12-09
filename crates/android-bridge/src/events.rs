//! Java → Rust notifications. Natives only `try_send` on an unbounded
//! channel (events are a few bytes; Home/Paused/Resumed must never be lost).
//! The GPUI side drains and merges duplicates.

use std::sync::LazyLock;

use async_channel::{Receiver, Sender};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BridgeEvent {
    AppsChanged,
    Home,
    Back,
    Resumed,
    Paused,
    /// top, bottom, left, right, ime — physical px.
    Insets([f32; 5]),
    Recreated,
    /// Wallpaper colours or night mode may have changed: re-read the Monet
    /// palettes and regenerate the "wallpaper" theme if they differ.
    ThemeChanged,
    /// Call recordings (`Recordings.java`): kind code, see
    /// `recordings::Event::from_code`.
    Recordings(i32),
    /// An app widget finished binding / configuring (`ok`) or was cancelled.
    WidgetReady(i32, bool),
    /// Long-press on a hosted app widget.
    WidgetLongPress(i32),
    /// An app asked to pin a shortcut / widget; details in [`PIN_REQUEST`].
    PinRequested,
    /// Active notifications changed; summary in [`NOTIFICATIONS`].
    NotificationsChanged,
    /// Time tick, battery, next alarm or calendar changed (only while home is visible).
    LowdownChanged,
    /// Phone tilt changed (v2 prototype sheen); value in `TILT`.
    Tilt,
    /// An accessibility service turned on or off (`a11y::enabled`).
    A11yChanged,
}

/// Notification dot summary for one app.
#[derive(Debug, Clone, PartialEq)]
pub struct AppNotifs {
    pub serial: u64,
    pub package: String,
    pub count: u32,
    pub title: String,
    pub text: String,
}

pub static NOTIFICATIONS: std::sync::Mutex<Vec<AppNotifs>> = std::sync::Mutex::new(Vec::new());

/// Parse `NotifListener` lines ("serial \t package \t count \t title \t text").
pub fn parse_notifs(s: &str) -> Vec<AppNotifs> {
    s.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(5, '\t').collect();
            (f.len() == 5).then(|| AppNotifs {
                serial: f[0].parse().unwrap_or(0),
                package: f[1].to_string(),
                count: f[2].parse().unwrap_or(1),
                title: f[3].to_string(),
                text: f[4].to_string(),
            })
        })
        .collect()
}

/// "Add to Home screen" request parked by PinActivity.
#[derive(Debug, Clone, PartialEq)]
pub struct PinRequest {
    /// 0 = shortcut, 1 = app widget.
    pub kind: i32,
    pub package: String,
    /// Shortcut id, or the widget provider (flattened ComponentName).
    pub key: String,
    pub label: String,
    pub serial: u64,
}

pub static PIN_REQUEST: std::sync::Mutex<Option<PinRequest>> = std::sync::Mutex::new(None);

static CH: LazyLock<(Sender<BridgeEvent>, Receiver<BridgeEvent>)> = LazyLock::new(|| async_channel::unbounded());

pub fn send(ev: BridgeEvent) {
    if CH.0.try_send(ev).is_err() {
        log::error!("events: channel closed, dropped {ev:?}");
    }
}

pub fn receiver() -> Receiver<BridgeEvent> {
    CH.1.clone()
}

/// Latest insets, also kept outside the channel so a late subscriber sees them.
/// Gravity in device axes, normalised (x right, y up, z out of the screen).
pub static TILT: std::sync::Mutex<[f32; 3]> = std::sync::Mutex::new([0.0, 0.7, 0.7]);
pub static INSETS: std::sync::Mutex<[f32; 5]> = std::sync::Mutex::new([0.0; 5]);

/// Packages really uninstalled (`LauncherApps.Callback.onPackageRemoved`, which
/// is not called for updates), as `(user serial, package)`. Usage history is
/// pruned only for these — never because an app is briefly missing from a
/// listing (locked private space, unmounted storage, disabled activity).
pub static REMOVED: std::sync::Mutex<Vec<(u64, String)>> = std::sync::Mutex::new(Vec::new());

pub fn take_removed() -> Vec<(u64, String)> {
    std::mem::take(&mut *REMOVED.lock().unwrap())
}
