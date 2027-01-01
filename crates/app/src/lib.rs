//! The launcher: GPUI UI on gpui-mobile's process-lived render thread, fed by
//! `tang-android-bridge`. Android-only; empty on the desktop.
#![cfg(target_os = "android")]

/// A frame makes tens of thousands of tiny allocations, and hardened system
/// allocators (GrapheneOS) took ~45 % of its time (10a, 2027-01-01). Only our
/// Rust code uses this; C/C++ libraries stay on the system's.
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod a11y;
mod persist;
mod popup;
mod ui;

// Keep the JNI natives reachable so they are exported from libtang.so.
pub use tang_android_bridge::entry::*;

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
