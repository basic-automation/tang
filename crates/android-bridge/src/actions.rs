//! Things the user does to apps, plus app directories.

use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::JValue;

use crate::refs::{call_bridge, jstring, Result};
use jni::Env;
use crate::RawApp;

fn string_call(name: &'static str) -> Result<String> {
    call_bridge(name, |env, cls| {
        let n = jni::strings::JNIString::from(name);
        let v = env
            .call_static_method(cls, &n, jni::jni_sig!("()Ljava/lang/String;"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(jstring(env, v))
    })
}

static FILES: OnceLock<PathBuf> = OnceLock::new();
static CACHE: OnceLock<PathBuf> = OnceLock::new();

pub fn files_dir() -> PathBuf {
    FILES.get_or_init(|| string_call("filesDir").map(PathBuf::from).unwrap_or_else(|e| {
        log::error!("filesDir: {e}");
        PathBuf::from("/data/data/dev.physics515.tang/files")
    })).clone()
}

pub fn cache_dir() -> PathBuf {
    CACHE.get_or_init(|| string_call("cacheDir").map(PathBuf::from).unwrap_or_else(|e| {
        log::error!("cacheDir: {e}");
        PathBuf::from("/data/data/dev.physics515.tang/cache")
    })).clone()
}

pub fn my_serial() -> u64 {
    call_bridge("mySerial", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("mySerial"), jni::jni_sig!("()J"), &[])
            .and_then(|v| v.j())
            .map(|v| v as u64)
            .map_err(|e| e.to_string())
    })
    .unwrap_or(0)
}

/// Live check: can apps of this profile launch right now (running, unlocked,
/// not quiet)? Errors count as available so a JNI hiccup never blocks launch.
pub fn profile_available(serial: u64) -> bool {
    call_bridge("profileAvailable", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("profileAvailable"), jni::jni_sig!("(J)Z"), &[JValue::Long(serial as i64)])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .unwrap_or(true)
}

/// Hash of all profiles' usable state, compared on resume to catch stopped
/// profiles (which send no app-visible broadcast).
pub fn profile_state_hash() -> Option<i64> {
    call_bridge("profileStateHash", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("profileStateHash"), jni::jni_sig!("()J"), &[])
            .and_then(|v| v.j())
            .map_err(|e| e.to_string())
    })
    .map_err(|e| log::warn!("profileStateHash: {e}"))
    .ok()
}

/// Hash of the launcher profile's tracked permission states, compared on
/// resume: permission changes send no broadcast to a launcher.
pub fn perm_state_hash() -> Option<i64> {
    call_bridge("permStateHash", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("permStateHash"), jni::jni_sig!("()J"), &[])
            .and_then(|v| v.j())
            .map_err(|e| e.to_string())
    })
    .map_err(|e| log::warn!("permStateHash: {e}"))
    .ok()
}

/// Ask the system to turn a paused / stopped profile back on (it may show its
/// own confirmation or credential prompt). True if the request was accepted.
pub fn pause_profile(serial: u64) -> bool {
    call_bridge("pauseProfile", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("pauseProfile"), jni::jni_sig!("(J)Z"), &[JValue::Long(serial as i64)]).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .unwrap_or(false)
}

pub fn unpause_profile(serial: u64) -> bool {
    call_bridge("unpauseProfile", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("unpauseProfile"), jni::jni_sig!("(J)Z"), &[JValue::Long(serial as i64)])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .unwrap_or_else(|e| {
        log::warn!("unpauseProfile: {e}");
        false
    })
}

/// Start the app's main activity, animating from `bounds` (l, t, r, b; physical px).
pub fn launch(app: &RawApp, bounds: [i32; 4]) -> bool {
    let r = call_bridge("launch", |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        let c = env.new_string(&app.cls).map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("launch"),
            jni::jni_sig!("(JLjava/lang/String;Ljava/lang/String;IIII)Z"),
            &[
                JValue::Long(app.serial as i64),
                JValue::Object(&p),
                JValue::Object(&c),
                JValue::Int(bounds[0]),
                JValue::Int(bounds[1]),
                JValue::Int(bounds[2]),
                JValue::Int(bounds[3]),
            ],
        )
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())
    });
    match r {
        Ok(ok) => ok,
        Err(e) => {
            log::error!("launch {}: {e}", app.pkg);
            false
        }
    }
}

/// Why a Settings intent didn't start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingError {
    NotFound,
    NotAllowed,
    Other,
}

/// Start one Settings intent (`FLAG_ACTIVITY_NEW_TASK`); no fallback here.
pub fn launch_setting_intent(action: &str, component: &str, data: &str, extras: &[(&str, &str)]) -> std::result::Result<(), SettingError> {
    let joined: Vec<String> = extras.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let joined = joined.join("\u{1f}");
    let r = call_bridge("launchSetting", |env, cls| {
        let a = env.new_string(action).map_err(|e| e.to_string())?;
        let c = env.new_string(component).map_err(|e| e.to_string())?;
        let d = env.new_string(data).map_err(|e| e.to_string())?;
        let x = env.new_string(&joined).map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("launchSetting"),
            jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I"),
            &[JValue::Object(&a), JValue::Object(&c), JValue::Object(&d), JValue::Object(&x)],
        )
        .and_then(|v| v.i())
        .map_err(|e| e.to_string())
    });
    match r {
        Ok(0) => Ok(()),
        Ok(1) => Err(SettingError::NotFound),
        Ok(2) => Err(SettingError::NotAllowed),
        Ok(_) => Err(SettingError::Other),
        Err(e) => {
            log::error!("launchSetting {action}: {e}");
            Err(SettingError::Other)
        }
    }
}

/// Open catalog entry `id`, walking its fallback chain (up to
/// [`tang_core::settings::MAX_FALLBACKS`] hops). Returns the id that opened.
pub fn launch_setting(id: &str) -> Option<String> {
    let cat = tang_core::settings_catalog();
    for e in cat.chain(id) {
        if e.action.is_none() && e.component.is_none() {
            log::info!("setting {}: no intent, trying fallback", e.id);
            continue;
        }
        if e.blocked() {
            log::info!("setting {}: known blocked ({:?}), trying fallback", e.id, e.requires_permission);
            continue;
        }
        let extras: Vec<(&str, &str)> = e.extras.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        match launch_setting_intent(
            e.action.as_deref().unwrap_or(""),
            e.component.as_deref().unwrap_or(""),
            e.data.as_deref().unwrap_or(""),
            &extras,
        ) {
            Ok(()) => {
                if e.id == id {
                    log::info!("setting {id}: opened");
                } else {
                    log::info!("setting {id}: opened fallback {}", e.id);
                }
                return Some(e.id.clone());
            }
            Err(err) => log::warn!("setting {}: {err:?}", e.id),
        }
    }
    log::warn!("setting {id}: nothing in the fallback chain opened");
    None
}

fn app_call(name: &'static str, app: &RawApp) {
    let r = call_bridge(name, |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        let c = env.new_string(&app.cls).map_err(|e| e.to_string())?;
        let n = jni::strings::JNIString::from(name);
        env.call_static_method(
            cls,
            &n,
            jni::jni_sig!("(JLjava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Long(app.serial as i64), JValue::Object(&p), JValue::Object(&c)],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    });
    if let Err(e) = r {
        log::error!("{name} {}: {e}", app.pkg);
    }
}

pub fn app_info(app: &RawApp) {
    app_call("appInfo", app)
}

pub fn uninstall(app: &RawApp) {
    app_call("uninstall", app)
}

/// The app's launcher shortcuts (empty when not default home or none).
pub fn shortcuts(app: &RawApp) -> Vec<crate::RawShortcut> {
    let r = call_bridge("shortcuts", |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        let v = env
            .call_static_method(
                cls,
                jni::jni_str!("shortcuts"),
                jni::jni_sig!("(JLjava/lang/String;)Ljava/lang/String;"),
                &[JValue::Long(app.serial as i64), JValue::Object(&p)],
            )
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(jstring(env, v))
    });
    match r {
        Ok(flat) => crate::decode_shortcuts(&flat),
        Err(e) => {
            log::error!("shortcuts {}: {e}", app.pkg);
            vec![]
        }
    }
}

/// Own profile, no uninstall restriction, and not a system app unless it
/// has updates (then the uninstall removes only the updates).
pub fn can_uninstall(app: &RawApp) -> bool {
    let r = call_bridge("canUninstall", |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("canUninstall"),
            jni::jni_sig!("(JLjava/lang/String;)Z"),
            &[JValue::Long(app.serial as i64), JValue::Object(&p)],
        )
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())
    });
    r.unwrap_or_else(|e| {
        log::error!("canUninstall {}: {e}", app.pkg);
        false
    })
}

/// Start an app shortcut, animating from `bounds` (physical px).
pub fn start_shortcut(app: &RawApp, id: &str, bounds: [i32; 4]) -> bool {
    let r = call_bridge("startShortcut", |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        let s = env.new_string(id).map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("startShortcut"),
            jni::jni_sig!("(JLjava/lang/String;Ljava/lang/String;IIII)Z"),
            &[
                JValue::Long(app.serial as i64),
                JValue::Object(&p),
                JValue::Object(&s),
                JValue::Int(bounds[0]),
                JValue::Int(bounds[1]),
                JValue::Int(bounds[2]),
                JValue::Int(bounds[3]),
            ],
        )
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())
    });
    r.unwrap_or_else(|e| {
        log::error!("startShortcut {}: {e}", app.pkg);
        false
    })
}

/// One shortcut's icon (LauncherApps.getShortcutIconDrawable) as straight
/// BGRA, `px` square. Small (menu-sized) and only for the open menu, so it is
/// rendered synchronously rather than through the app-icon worker.
pub fn shortcut_icon(app: &RawApp, id: &str, px: u32) -> Option<crate::icons::IconRgba> {
    let len = (px * px * 4) as usize;
    let mut buf = vec![0u8; len];
    let r = call_bridge("shortcutIconInto", |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        let s = env.new_string(id).map_err(|e| e.to_string())?;
        // SAFETY: `buf` outlives the call; the ByteBuffer is a local ref
        // dropped with call_bridge's frame.
        let bb = unsafe { env.new_direct_byte_buffer(buf.as_mut_ptr(), len) }.map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("shortcutIconInto"),
            jni::jni_sig!("(JLjava/lang/String;Ljava/lang/String;ILjava/nio/ByteBuffer;)Z"),
            &[JValue::Long(app.serial as i64), JValue::Object(&p), JValue::Object(&s), JValue::Int(px as i32), JValue::Object(&bb)],
        )
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())
    });
    match r {
        Ok(true) => {
            crate::icons::rgba_premul_to_bgra(&mut buf);
            Some(crate::icons::IconRgba { w: px, h: px, bgra: buf, stamp: (0, 0), shape: None })
        }
        Ok(false) => None,
        Err(e) => {
            log::warn!("shortcutIcon {}/{id}: {e}", app.pkg);
            None
        }
    }
}

/// Long-press haptic (View.performHapticFeedback on the activity's root).
pub fn haptic() {
    let _ = call_bridge("haptic", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("haptic"), jni::jni_sig!("()V"), &[])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

#[derive(Debug, Clone, Copy)]
pub enum Haptic {
    LongPress = 0,
    ClockTick = 1,
    Confirm = 2,
    Reject = 3,
}

/// `performHapticFeedback` of the given kind (CONFIRM / REJECT fall back below API 30).
pub fn haptic_kind(k: Haptic) {
    let _ = call_bridge("hapticKind", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("hapticKind"), jni::jni_sig!("(I)V"), &[JValue::Int(k as i32)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

/// Animator duration scale (0 = reduce motion).
/// Corner radius of the system adaptive-icon mask as a fraction of the icon
/// size (0.5 = circle); 0.5 if the bridge is unavailable.
pub fn system_icon_corner() -> f32 {
    call_bridge("systemIconCorner", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("systemIconCorner"), jni::jni_sig!("()F"), &[])
            .and_then(|v| v.f())
            .map_err(|e| e.to_string())
    })
    .unwrap_or(0.5)
}

/// System font scale (`Configuration.fontScale`); 1.0 if the bridge is unavailable.
pub fn font_scale() -> f32 {
    call_bridge("fontScale", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("fontScale"), jni::jni_sig!("()F"), &[])
            .and_then(|v| v.f())
            .map_err(|e| e.to_string())
    })
    .unwrap_or(1.0)
}

/// Whether the previous launcher process crashed (crash, native crash,
/// ANR). `Some(false)` for force-stop / update / LMK kills; `None` unknown.
pub fn last_exit_was_crash() -> Option<bool> {
    call_bridge("lastExitWasCrash", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("lastExitWasCrash"), jni::jni_sig!("()I"), &[])
            .and_then(|v| v.i())
            .map_err(|e| e.to_string())
    })
    .ok()
    .and_then(|v| match v {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    })
}

pub fn animator_scale() -> f32 {
    animator_scale_checked().unwrap_or(1.0)
}

/// The animator duration scale, or None when the bridge call failed (so a
/// caller can keep its last known value instead of assuming 1.0).
pub fn animator_scale_checked() -> Option<f32> {
    call_bridge("animatorScale", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("animatorScale"), jni::jni_sig!("()F"), &[])
            .and_then(|v| v.f())
            .map_err(|e| e.to_string())
    })
    .ok()
}

fn ints(env: &mut Env, obj: jni::objects::JObject, n: usize) -> std::result::Result<Vec<i32>, String> {
    let arr: jni::objects::JIntArray = env.cast_local::<jni::objects::JIntArray>(obj).map_err(|e| e.to_string())?;
    let mut out = vec![0i32; n];
    arr.get_region(env, 0, &mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// ViewConfiguration: (touch slop px, min fling px/s, long-press timeout ms), physical px.
pub fn view_config() -> (i32, i32, i32) {
    let v = call_bridge("viewConfig", |env, cls| {
        let o = env.call_static_method(cls, jni::jni_str!("viewConfig"), jni::jni_sig!("()[I"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
        ints(env, o, 3)
    })
    .unwrap_or_else(|_| vec![0; 3]);
    (v[0], v[1], v[2])
}

/// Mandatory system-gesture insets: (bottom, left, right), physical px.
pub fn gesture_insets() -> (i32, i32, i32) {
    let v = call_bridge("gestureInsets", |env, cls| {
        let o = env.call_static_method(cls, jni::jni_str!("gestureInsets"), jni::jni_sig!("()[I"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
        ints(env, o, 3)
    })
    .unwrap_or_else(|_| vec![0; 3]);
    (v[0], v[1], v[2])
}

pub fn set_gesture_exclusion(r: [i32; 4]) {
    let _ = call_bridge("setGestureExclusion", |env, cls| {
        env.call_static_method(
            cls,
            jni::jni_str!("setGestureExclusion"),
            jni::jni_sig!("(IIII)V"),
            &[JValue::Int(r[0]), JValue::Int(r[1]), JValue::Int(r[2]), JValue::Int(r[3])],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    });
}

/// Mask adaptive icons with `shape` (0 = system default); new renders only.
pub fn set_icon_shape(shape: u8) {
    crate::icons::SHAPE.store(shape as u32, std::sync::atomic::Ordering::Relaxed);
    let _ = call_bridge("setIconShape", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("setIconShape"), jni::jni_sig!("(I)V"), &[JValue::Int(shape as i32)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

/// Icon style "original" | "tinted" | "pack:‹pkg›" with the theme's accent
/// and surface (ARGB) for tinted tiles. Updates the icon cache key.
pub fn set_icon_style(style: &str, accent: u32, surface: u32, bg: u32) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let style = if style.is_empty() { "original" } else { style };
    (style, if style == "original" { (0, 0, 0) } else { (accent, surface, bg) }).hash(&mut h);
    crate::icons::STYLE.store(h.finish(), std::sync::atomic::Ordering::Relaxed);
    let _ = call_bridge("setIconStyle", |env, cls| {
        let s = env.new_string(style).map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("setIconStyle"),
            jni::jni_sig!("(Ljava/lang/String;III)V"),
            &[JValue::Object(&s), JValue::Int(accent as i32), JValue::Int(surface as i32), JValue::Int(bg as i32)],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("setIconStyle: {e}"));
}

/// Installed icon packs: (package, label).
pub fn icon_packs() -> Vec<(String, String)> {
    string_call("iconPacks")
        .map(|s| s.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect())
        .unwrap_or_default()
}

/// A pack's appfilter components, one `ComponentInfo{…}` per line.
pub fn icon_pack_components(pkg: &str) -> String {
    call_bridge("iconPackComponents", |env, cls| {
        let a = env.new_string(pkg).map_err(|e| e.to_string())?;
        let v = env
            .call_static_method(cls, jni::jni_str!("iconPackComponents"), jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"), &[JValue::Object(&a)])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(jstring(env, v))
    })
    .unwrap_or_default()
}

/// (apps with a monochrome layer, launchable apps) in the main profile.
pub fn monochrome_share() -> (usize, usize) {
    string_call("monochromeShare")
        .ok()
        .and_then(|s| s.split_once('\t').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))))
        .unwrap_or((0, 0))
}

/// Local date "YYYY-MM-DD" ("" if the bridge is unavailable).
pub fn today() -> String {
    call_bridge("today", |env, cls| {
        let o = env.call_static_method(cls, jni::jni_str!("today"), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
        Ok(jstring(env, o))
    })
    .unwrap_or_default()
}

pub fn notification_access() -> bool {
    call_bridge("notificationAccess", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("notificationAccess"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .unwrap_or(false)
}

pub fn open_notification_access() {
    let _ = call_bridge("openNotificationAccess", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("openNotificationAccess"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
    });
}

pub fn can_pause_app(pkg: &str) -> bool {
    call_bridge("canPauseApp", |env, cls| {
        let s = env.new_string(pkg).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("canPauseApp"), jni::jni_sig!("(Ljava/lang/String;)Z"), &[JValue::Object(&s)]).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .unwrap_or(false)
}

pub fn pause_app(pkg: &str) {
    let _ = call_bridge("pauseApp", |env, cls| {
        let s = env.new_string(pkg).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("pauseApp"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&s)]).map(|_| ()).map_err(|e| e.to_string())
    });
}

pub fn set_allow_rotation(allow: bool) {
    let _ = call_bridge("setAllowRotation", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("setAllowRotation"), jni::jni_sig!("(Z)V"), &[JValue::Bool(allow)]).map(|_| ()).map_err(|e| e.to_string())
    });
}

/// Wallpaper parallax: `x` 0 (first page) … 1 (last), `step` 1/(pages−1).
/// Coalesced on the Java side into one UI-thread post per frame.
pub fn set_wallpaper_offsets(x: f32, step: f32) {
    let _ = call_bridge("setWallpaperOffsets", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("setWallpaperOffsets"), jni::jni_sig!("(FF)V"), &[JValue::Float(x), JValue::Float(step)]).map(|_| ()).map_err(|e| e.to_string())
    });
}

pub fn pin_accept_shortcut() -> bool {
    call_bridge("pinAcceptShortcut", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("pinAcceptShortcut"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .unwrap_or(false)
}

pub fn pin_accept_widget(id: i32) -> bool {
    call_bridge("pinAcceptWidget", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("pinAcceptWidget"), jni::jni_sig!("(I)Z"), &[JValue::Int(id)]).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .unwrap_or(false)
}

pub fn pin_decline() {
    let _ = call_bridge("pinDecline", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("pinDecline"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
    });
}

pub fn expand_notifications() {
    let _ = call_bridge("expandNotifications", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("expandNotifications"), jni::jni_sig!("()V"), &[])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

pub fn open_wallpaper() {
    let _ = call_bridge("openWallpaper", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("openWallpaper"), jni::jni_sig!("()V"), &[])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

pub fn web_search(q: &str) {
    let _ = call_bridge("webSearch", |env, cls| {
        let s = env.new_string(q).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("webSearch"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&s)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

pub fn is_default_home() -> bool {
    call_bridge("isDefaultHome", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("isDefaultHome"), jni::jni_sig!("()Z"), &[])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .unwrap_or(false)
}

pub fn request_default_home() {
    let _ = call_bridge("requestDefaultHome", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("requestDefaultHome"), jni::jni_sig!("()V"), &[])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

/// Short on-screen message (android.widget.Toast).
pub fn toast(msg: &str) {
    let _ = call_bridge("toast", |env, cls| {
        let s = env.new_string(msg).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("toast"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&s)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

/// Relaunch-guard fallback: kill the process; HOME restarts it.
pub fn kill_process() {
    let _ = call_bridge("killProcess", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("killProcess"), jni::jni_sig!("()V"), &[])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

/// Private Space: `None` when there is none, `Some(locked)` otherwise.
pub fn private_space_state() -> Option<bool> {
    call_bridge("privateSpaceState", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("privateSpaceState"), jni::jni_sig!("()I"), &[])
            .and_then(|v| v.i())
            .map_err(|e| e.to_string())
    })
    .map_err(|e| log::warn!("privateSpaceState: {e}"))
    .ok()
    .and_then(|s| match s {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    })
}

/// Lock (`true`) or unlock Private Space via quiet mode. False if refused.
pub fn set_private_locked(lock: bool) -> bool {
    call_bridge("setPrivateLocked", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("setPrivateLocked"), jni::jni_sig!("(Z)Z"), &[JValue::Bool(lock)])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .unwrap_or_else(|e| {
        log::warn!("setPrivateLocked: {e}");
        false
    })
}

/// The launcher runs as a secondary (non-system) user.
pub fn is_secondary_user() -> bool {
    call_bridge("isSecondaryUser", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("isSecondaryUser"), jni::jni_sig!("()Z"), &[])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .unwrap_or(false)
}

/// A systrace / Perfetto section (`atrace_apps: dev.physics515.tang`); ends when dropped.
/// Near-free when tracing is off.
#[cfg(target_os = "android")]
pub fn trace(name: &str) -> Option<ndk::trace::Section> {
    if ndk::trace::is_trace_enabled() { ndk::trace::Section::new(name).ok() } else { None }
}
#[cfg(not(target_os = "android"))]
pub fn trace(_name: &str) -> Option<()> { None }
