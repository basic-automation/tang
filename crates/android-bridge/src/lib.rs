//! Android glue for the launcher. On the desktop the JNI modules are swapped
//! for `src/host/*` (same API, fixture data from the dev data dir) so the
//! real UI runs in `crates/desktop` (docs/dev/desktop.md).
//!
//! Thread model:
//! - Java UI thread → natives in [`entry`] → [`events::send`] (non-blocking) or host commands.
//! - `launcher-bridge` HandlerThread → `nativeAppsChanged` → channel.
//! - `gpui-main` (process-lived, gpui-mobile host.rs) → everything GPUI.
//! - `icons` thread ([`icons::IconWorker`]) → the only slow JNI + disk I/O.

#[cfg_attr(not(target_os = "android"), path = "host/a11y.rs")]
pub mod a11y;
#[cfg_attr(not(target_os = "android"), path = "host/actions.rs")]
pub mod actions;
#[cfg_attr(not(target_os = "android"), path = "host/apps.rs")]
pub mod apps;
#[cfg(target_os = "android")]
pub mod entry;
pub mod events;
pub mod icons;
#[cfg_attr(not(target_os = "android"), path = "host/recordings.rs")]
pub mod recordings;
#[cfg(target_os = "android")]
pub mod refs;
#[cfg_attr(not(target_os = "android"), path = "host/theme.rs")]
pub mod theme;
#[cfg_attr(not(target_os = "android"), path = "host/widgets.rs")]
pub mod widgets;
pub mod widget_preview_cache;

pub mod calendar;
pub mod contacts;
pub mod clipboard;
pub mod ime;
pub mod keytrace;
pub mod lowdown;
pub mod feed;
pub mod speak;
pub mod widget_providers;

pub mod raw;
pub use raw::{build_apps, decode_shortcuts, AppsCache, Coverage, RawApp, RawMeta, RawShortcut};

/// Desktop-only state the host shims share with `crates/desktop`.
#[cfg(not(target_os = "android"))]
pub mod host;
