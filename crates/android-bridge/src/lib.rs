//! Android glue for the launcher. Every module is Android-only, so on the
//! desktop this crate is empty and `cargo test --workspace` is unaffected.
//!
//! Thread model:
//! - Java UI thread → natives in [`entry`] → [`events::send`] (non-blocking) or host commands.
//! - `launcher-bridge` HandlerThread → `nativeAppsChanged` → channel.
//! - `gpui-main` (process-lived, gpui-mobile host.rs) → everything GPUI.
//! - `icons` thread ([`icons::IconWorker`]) → the only slow JNI + disk I/O.

#[cfg(target_os = "android")]
pub mod a11y;
#[cfg(target_os = "android")]
pub mod actions;
#[cfg(target_os = "android")]
pub mod apps;
#[cfg(target_os = "android")]
pub mod entry;
#[cfg(target_os = "android")]
pub mod events;
#[cfg(target_os = "android")]
pub mod icons;
#[cfg(target_os = "android")]
pub mod recordings;
#[cfg(target_os = "android")]
pub mod refs;
#[cfg(target_os = "android")]
pub mod theme;
#[cfg(target_os = "android")]
pub mod widgets;

pub mod calendar;
pub mod clipboard;
pub mod ime;
pub mod lowdown;
pub mod feed;
pub mod speak;
pub mod widget_providers;

pub mod raw;
pub use raw::{build_apps, decode_shortcuts, AppsCache, Coverage, RawApp, RawMeta, RawShortcut};
