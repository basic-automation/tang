//! Host: app directories in the dev data dir; everything that would leave
//! Tang on the phone is recorded in [`crate::host::LOG`] instead.

use std::path::PathBuf;

use crate::host::record;
use crate::RawApp;

pub fn files_dir() -> PathBuf {
    let d = crate::host::data_dir().join("files");
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn cache_dir() -> PathBuf {
    let d = crate::host::data_dir().join("cache");
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn my_serial() -> u64 {
    0
}
pub fn profile_available(_serial: u64) -> bool {
    true
}
pub fn profile_state_hash() -> Option<i64> {
    Some(0)
}
pub fn perm_state_hash() -> Option<i64> {
    Some(0)
}
pub fn pause_profile(serial: u64) -> bool {
    record(format!("pause profile {serial}"));
    true
}
pub fn unpause_profile(serial: u64) -> bool {
    record(format!("unpause profile {serial}"));
    true
}
pub fn launch(app: &RawApp, _bounds: [i32; 4]) -> bool {
    record(format!("launch {}/{}", app.pkg, app.cls));
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingError {
    NotFound,
    NotAllowed,
    Other,
}

pub fn launch_setting_intent(action: &str, component: &str, data: &str, _extras: &[(&str, &str)]) -> std::result::Result<(), SettingError> {
    record(format!("settings intent {action} {component} {data}"));
    Ok(())
}
pub fn launch_setting(id: &str) -> Option<String> {
    record(format!("setting {id}"));
    None
}
pub fn app_info(app: &RawApp) {
    record(format!("app info {}", app.pkg));
}
pub fn uninstall(app: &RawApp) {
    record(format!("uninstall {}", app.pkg));
}
pub fn shortcuts(app: &RawApp) -> Vec<crate::RawShortcut> {
    let s = |id: &str, l: &str| crate::RawShortcut { id: id.into(), label: l.into(), long_label: String::new() };
    match app.pkg.as_str() {
        "app.vanadium.browser" | "org.mozilla.firefox" => vec![s("tab", "New tab"), s("incognito", "New private tab")],
        "org.thoughtcrime.securesms" | "im.molly.app" => vec![s("compose", "New message"), s("camera", "Camera")],
        "app.grapheneos.camera" => vec![s("video", "Record video"), s("selfie", "Take a selfie")],
        _ => vec![],
    }
}
pub fn can_uninstall(app: &RawApp) -> bool {
    app.flags & crate::raw::FLAG_SYSTEM == 0
}
pub fn start_shortcut(app: &RawApp, id: &str, _bounds: [i32; 4]) -> bool {
    record(format!("shortcut {}:{id}", app.pkg));
    true
}
pub fn shortcut_icon(app: &RawApp, id: &str, px: u32) -> Option<crate::icons::IconRgba> {
    Some(crate::icons::synth(&format!("{}:{id}", app.pkg), px))
}
pub fn haptic() {}

#[derive(Debug, Clone, Copy)]
pub enum Haptic {
    LongPress = 0,
    ClockTick = 1,
    Confirm = 2,
    Reject = 3,
}
pub fn haptic_kind(k: Haptic) {
    record(format!("haptic {k:?}"));
}
/// Pixel 10a system icon corner (fraction of the icon size).
pub fn system_icon_corner() -> f32 {
    0.5
}
pub fn font_scale() -> f32 {
    std::env::var("TANG_FONT_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0)
}
pub fn last_exit_was_crash() -> Option<bool> {
    Some(false)
}
/// `TANG_ANIMATOR_SCALE` (0 = animations off, like the developer option).
pub fn animator_scale() -> f32 {
    animator_scale_checked().unwrap_or(1.0)
}
pub fn animator_scale_checked() -> Option<f32> {
    Some(std::env::var("TANG_ANIMATOR_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0))
}
/// The 10a's ViewConfiguration in physical px: slop 8 dp, min fling 50 dp/s, 400 ms long press.
pub fn view_config() -> (i32, i32, i32) {
    let d = crate::host::density();
    ((8.0 * d) as i32, (50.0 * d) as i32, 400)
}
/// Gesture-nav bottom inset (physical px).
pub fn gesture_insets() -> (i32, i32, i32) {
    let d = crate::host::density();
    ((32.0 * d) as i32, 0, 0)
}
pub fn set_gesture_exclusion(_r: [i32; 4]) {}
pub fn set_icon_shape(shape: u8) {
    crate::icons::SHAPE.store(shape as u32, std::sync::atomic::Ordering::Relaxed);
}
pub fn set_icon_style(style: &str, accent: u32, surface: u32, bg: u32) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (style, accent, surface, bg).hash(&mut h);
    crate::icons::STYLE.store(h.finish(), std::sync::atomic::Ordering::Relaxed);
    *crate::host::TINT.lock().unwrap() = (style == "tinted").then_some((accent, surface));
}
pub fn icon_packs() -> Vec<(String, String)> {
    vec![]
}
pub fn icon_pack_components(_pkg: &str) -> String {
    String::new()
}
pub fn monochrome_share() -> (usize, usize) {
    (0, 0)
}
pub fn today() -> String {
    String::new()
}
pub fn notification_access() -> bool {
    true
}
pub fn open_notification_access() {
    record("open notification access");
}
pub fn can_pause_app(_pkg: &str) -> bool {
    true
}
pub fn pause_app(pkg: &str) {
    record(format!("pause app {pkg}"));
}
pub fn set_allow_rotation(_allow: bool) {}
/// Desktop: logged (scripts grep "wallpaper offsets").
pub fn set_wallpaper_offsets(x: f32, step: f32) {
    log::info!("wallpaper offsets x={x:.3} step={step:.3}");
}
pub fn pin_accept_shortcut() -> bool {
    true
}
pub fn pin_accept_widget(_id: i32) -> bool {
    true
}
pub fn pin_decline() {}
pub fn expand_notifications() {
    record("expand notifications");
}
pub fn open_wallpaper() {
    record("open wallpaper picker");
}
pub fn web_search(q: &str) {
    record(format!("web search {q}"));
}
pub fn is_default_home() -> bool {
    true
}
pub fn request_default_home() {}
pub fn toast(msg: &str) {
    record(format!("toast {msg}"));
}
pub fn kill_process() {
    record("kill process");
    std::process::exit(0);
}
pub fn private_space_state() -> Option<bool> {
    None
}
pub fn set_private_locked(_lock: bool) -> bool {
    false
}
pub fn is_secondary_user() -> bool {
    false
}
pub fn trace(_name: &str) -> Option<()> {
    None
}
