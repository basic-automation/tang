//! The launcher: GPUI UI on gpui-mobile's process-lived render thread, fed by
//! `launcher-android-bridge`. Android-only; empty on the desktop.
#![cfg(target_os = "android")]

mod a11y;
mod persist;
mod popup;
mod ui;
mod widget_geom;

// Keep the JNI natives reachable so they are exported from liblauncher.so.
pub use launcher_android_bridge::entry::*;

/// Called by the bridge (`extern "Rust"`) on gpui-main once the first surface exists.
#[no_mangle]
fn launcher_ui_launch(cx: &mut gpui::App) {
    ui::launch(cx);
}

/// gpui-mobile links android-activity, whose NativeActivity glue references
/// this symbol. LauncherActivity is a plain Activity, so it never runs.
#[no_mangle]
fn android_main(_app: android_activity::AndroidApp) {
    log::error!("android_main: unexpected NativeActivity entry; LauncherActivity is the host");
}
