//! System Monet palettes and night mode, for the "wallpaper" theme.

use jni::objects::JIntArray;

use crate::refs::{call_bridge, Result};

/// The 65 ARGB values of `system_accent1..3` and `system_neutral1..2`, tones
/// 0, 10, 50, 100..1000, in that order (see `tang_palette::MonetPalettes::from_argb`).
pub fn monet_argb() -> Result<Vec<i32>> {
    call_bridge("monetColors", |env, cls| {
        let obj = env
            .call_static_method(cls, jni::jni_str!("monetColors"), jni::jni_sig!("()[I"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        if obj.is_null() {
            return Err("monetColors: null (API < 31?)".into());
        }
        let arr: JIntArray = env.cast_local::<JIntArray>(obj).map_err(|e| e.to_string())?;
        let len = arr.len(env).map_err(|e| e.to_string())?;
        let mut buf = vec![0i32; len];
        arr.get_region(env, 0, &mut buf).map_err(|e| e.to_string())?;
        Ok(buf)
    })
}

/// Whether the system UI is in night mode (`Configuration.UI_MODE_NIGHT_YES`).
pub fn night_mode() -> Result<bool> {
    call_bridge("nightMode", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("nightMode"), jni::jni_sig!("()Z"), &[])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
}

/// `Display.isWideColorGamut()` for the launcher's display, as recorded by
/// `LauncherActivity.onCreate`.
pub fn wide_color_gamut() -> Result<bool> {
    call_bridge("wideColorGamut", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("wideColorGamut"), jni::jni_sig!("()Z"), &[])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
}

/// `WallpaperManager.getWallpaperColors(FLAG_SYSTEM).getPrimaryColor()` as
/// 0xRRGGBB, or `None` when the system has no colours for the wallpaper.
pub fn wallpaper_seed() -> Result<Option<u32>> {
    call_bridge("wallpaperSeed", |env, cls| {
        let v = env
            .call_static_method(cls, jni::jni_str!("wallpaperSeed"), jni::jni_sig!("()J"), &[])
            .and_then(|v| v.j())
            .map_err(|e| e.to_string())?;
        Ok((v >= 0).then_some((v & 0x00ff_ffff) as u32))
    })
}

/// Whether the system wallpaper is dark (`None` if unknown).
pub fn wallpaper_dark() -> Result<Option<bool>> {
    call_bridge("wallpaperDark", |env, cls| {
        let v = env
            .call_static_method(cls, jni::jni_str!("wallpaperDark"), jni::jni_sig!("()I"), &[])
            .and_then(|v| v.i())
            .map_err(|e| e.to_string())?;
        Ok(match v {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        })
    })
}

/// Wallpaper primary / secondary / tertiary colours (0xRRGGBB), each `None`
/// when the system doesn't provide it.
pub fn wallpaper_seeds() -> Result<[Option<u32>; 3]> {
    call_bridge("wallpaperSeeds", |env, cls| {
        let arr = env
            .call_static_method(cls, jni::jni_str!("wallpaperSeeds"), jni::jni_sig!("()[J"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        if arr.is_null() {
            return Ok([None; 3]);
        }
        let arr: jni::objects::JLongArray = env.cast_local::<jni::objects::JLongArray>(arr).map_err(|e| e.to_string())?;
        let mut buf = [0i64; 3];
        arr.get_region(env, 0, &mut buf).map_err(|e| e.to_string())?;
        Ok(buf.map(|v| (v >= 0).then_some((v & 0x00ff_ffff) as u32)))
    })
}

/// Bytes of an APK asset (`android/assets/…`), e.g. a bundle wallpaper.
pub fn asset_bytes(path: &str) -> Result<Vec<u8>> {
    call_bridge("assetBytes", |env, cls| {
        let p = env.new_string(path).map_err(|e| e.to_string())?;
        let obj = env
            .call_static_method(cls, jni::jni_str!("assetBytes"), jni::jni_sig!("(Ljava/lang/String;)[B"), &[jni::objects::JValue::Object(&p)])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        if obj.is_null() {
            return Err(format!("asset {path}: missing"));
        }
        let arr = env.cast_local::<jni::objects::JByteArray>(obj).map_err(|e| e.to_string())?;
        let len = arr.len(env).map_err(|e| e.to_string())?;
        let mut b = vec![0i8; len];
        arr.get_region(env, 0, &mut b).map_err(|e| e.to_string())?;
        Ok(b.into_iter().map(|v| v as u8).collect())
    })
}

/// Decode a raster image (PNG / WebP / JPEG / AVIF) with Android's
/// ImageDecoder: (width, height, ARGB pixels).
pub fn decode_argb(data: &[u8]) -> Result<(u32, u32, Vec<i32>)> {
    call_bridge("decodeArgb", |env, cls| {
        let arr = env.byte_array_from_slice(data).map_err(|e| e.to_string())?;
        let obj = env
            .call_static_method(cls, jni::jni_str!("decodeArgb"), jni::jni_sig!("([B)[I"), &[jni::objects::JValue::Object(&arr)])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        if obj.is_null() {
            return Err("decodeArgb: could not decode".into());
        }
        let ints = env.cast_local::<JIntArray>(obj).map_err(|e| e.to_string())?;
        let len = ints.len(env).map_err(|e| e.to_string())?;
        let mut buf = vec![0i32; len];
        ints.get_region(env, 0, &mut buf).map_err(|e| e.to_string())?;
        if buf.len() < 2 {
            return Err("decodeArgb: short".into());
        }
        let (w, h) = (buf[0] as u32, buf[1] as u32);
        buf.drain(..2);
        Ok((w, h, buf))
    })
}

/// Set the system wallpaper (which: 1 home, 2 lock, 3 both) from ARGB pixels.
pub fn set_system_wallpaper(rgba: &mut [u8], w: u32, h: u32, which: i32) -> Result<bool> {
    // A direct ByteBuffer over our pixels: no Java int[] copy of the
    // full-width wallpaper left on the Java heap (Phase 8 memory).
    call_bridge("setSystemWallpaper", |env, cls| {
        let len = rgba.len();
        // SAFETY: `rgba` outlives the call; the ByteBuffer is a local ref
        // dropped with this frame and Java only reads it during the call.
        let bb = unsafe { env.new_direct_byte_buffer(rgba.as_mut_ptr(), len) }.map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("setSystemWallpaper"),
            jni::jni_sig!("(Ljava/nio/ByteBuffer;III)Z"),
            &[jni::objects::JValue::Object(&bb), jni::objects::JValue::Int(w as i32), jni::objects::JValue::Int(h as i32), jni::objects::JValue::Int(which)],
        )
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())
    })
}

/// Id of the current wallpaper (which: 1 home, 2 lock); None if unknown.
pub fn wallpaper_id(which: i32) -> Option<i32> {
    call_bridge("getWallpaperId", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("getWallpaperId"), jni::jni_sig!("(I)I"), &[jni::objects::JValue::Int(which)]).and_then(|v| v.i()).map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("getWallpaperId: {e}"))
    .ok()
    .filter(|&id| id >= 0)
}

/// Copy the current home wallpaper image to `path`; false for a live
/// wallpaper or no access.
/// Open Android's "All files access" page for Tang (lets it read a wallpaper
/// set outside Tang on Android 13+). No-op when already granted.
pub fn request_all_files_access() {
    let _ = call_bridge("requestAllFilesAccess", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("requestAllFilesAccess"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("requestAllFilesAccess: {e}"));
}

pub fn copy_system_wallpaper(path: &str) -> bool {
    call_bridge("copySystemWallpaper", |env, cls| {
        let p = env.new_string(path).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("copySystemWallpaper"), jni::jni_sig!("(Ljava/lang/String;)Z"), &[jni::objects::JValue::Object(&p)]).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("copySystemWallpaper: {e}"))
    .unwrap_or(false)
}

/// Theme picker "Import…": SAF folder picker; the copy lands in
/// `cache/theme-import/‹name›/` (with `.ready`) before the next resume.
pub fn theme_import_pick() -> bool {
    call_bridge("themeImportPick", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("themeImportPick"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("themeImportPick: {e}"))
    .unwrap_or(false)
}

/// Dark system-bar icons for a light theme.
/// Article page open: with read-aloud playing, the screen stays on (both, not either).
/// Only crosses JNI when the value changes.
pub fn set_article_awake(on: bool) {
    static LAST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
    if LAST.swap(on as u8, std::sync::atomic::Ordering::Relaxed) == on as u8 { return; }
    let _ = call_bridge("setArticleAwake", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("setArticleAwake"), jni::jni_sig!("(Z)V"), &[jni::objects::JValue::Bool(on)]).map(|_| ()).map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("setArticleAwake: {e}"));
}

pub fn set_light_bars(light: bool) {
    let _ = call_bridge("setLightBars", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("setLightBars"), jni::jni_sig!("(Z)V"), &[jni::objects::JValue::Bool(light)]).map(|_| ()).map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("setLightBars: {e}"));
}

