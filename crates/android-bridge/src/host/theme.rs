//! Host: Monet palettes from the fake system wallpaper (`wallpaper.png` in
//! the dev data dir), the way Android derives them; APK assets from
//! `android/assets`; images decoded with the `image` crate.

use std::path::{Path, PathBuf};

use crate::host::{record, wallpaper_path};

pub type Result<T> = std::result::Result<T, String>;

/// The wallpaper, writing a default gradient on first use.
fn wallpaper() -> PathBuf {
    let p = wallpaper_path();
    if !p.exists() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let (w, h) = (270u32, 606u32);
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            let t = y as f32 / h as f32;
            let s = x as f32 / w as f32;
            image::Rgb([(40.0 + 120.0 * t) as u8, (60.0 + 50.0 * s) as u8, (140.0 - 60.0 * t) as u8])
        });
        let tmp = p.with_extension("png.new");
        if img.save_with_format(&tmp, image::ImageFormat::Png).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
    p
}

fn dark_env() -> Option<bool> {
    std::env::var("TANG_NIGHT").ok().map(|v| v == "1" || v == "dark")
}

pub fn monet_argb() -> Result<Vec<i32>> {
    tang_palette::desktop::from_image(&wallpaper()).map(|m| m.to_argb())
}
pub fn night_mode() -> Result<bool> {
    Ok(dark_env().unwrap_or(true))
}
pub fn wide_color_gamut() -> Result<bool> {
    Ok(false)
}
pub fn wallpaper_seed() -> Result<Option<u32>> {
    tang_palette::desktop::seed_from_image(&wallpaper()).map(Some)
}
pub fn wallpaper_dark() -> Result<Option<bool>> {
    let img = image::open(wallpaper()).map_err(|e| e.to_string())?.thumbnail(64, 64).to_rgb8();
    let n = img.pixels().len().max(1) as f32;
    let l: f32 = img.pixels().map(|p| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32).sum::<f32>() / n;
    Ok(Some(l < 128.0))
}
pub fn wallpaper_seeds() -> Result<[Option<u32>; 3]> {
    let (_, s) = tang_palette::desktop::analyze_image(&wallpaper())?;
    Ok([s.primary, s.secondary, s.tertiary])
}
pub fn asset_bytes(path: &str) -> Result<Vec<u8>> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../android/assets").join(path);
    std::fs::read(&p).map_err(|e| format!("asset {path}: {e}"))
}
pub fn decode_argb(data: &[u8]) -> Result<(u32, u32, Vec<i32>)> {
    let img = image::load_from_memory(data).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    let px = img.pixels().map(|p| i32::from_be_bytes([p[3], p[0], p[1], p[2]])).collect();
    Ok((w, h, px))
}
/// Writes `wallpaper.png`; the runner redraws it and Tang gets ThemeChanged.
pub fn set_system_wallpaper(rgba: &mut [u8], w: u32, h: u32, which: i32) -> Result<bool> {
    record(format!("set system wallpaper {w}x{h} which={which}"));
    if which & 1 == 0 {
        return Ok(true);
    }
    let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).ok_or("wallpaper: bad size")?;
    let p = wallpaper_path();
    let tmp = p.with_extension("png.new");
    img.save_with_format(&tmp, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
    let n = wallpaper_gen() + 1;
    crate::host::WALLPAPER_GEN.store(n, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::write(wallpaper_path().with_extension("gen"), n.to_string());
    crate::events::send(crate::events::BridgeEvent::ThemeChanged);
    Ok(true)
}
/// The system wallpaper id survives restarts on Android; persist it here too
/// (a fresh 0 each launch read as "changed outside Tang" and reset Home).
fn wallpaper_gen() -> u64 {
    let g = crate::host::WALLPAPER_GEN.load(std::sync::atomic::Ordering::Relaxed);
    if g > 0 {
        return g;
    }
    let n = std::fs::read_to_string(wallpaper_path().with_extension("gen")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    crate::host::WALLPAPER_GEN.store(n, std::sync::atomic::Ordering::Relaxed);
    n
}
pub fn wallpaper_id(_which: i32) -> Option<i32> {
    Some(wallpaper_gen() as i32)
}
pub fn request_all_files_access() { record("all files access"); }
pub fn copy_system_wallpaper(path: &str) -> bool {
    std::fs::copy(wallpaper(), path).is_ok()
}
pub fn theme_import_pick() -> bool {
    record("theme import pick");
    false
}
pub fn set_light_bars(_light: bool) {}
pub fn set_article_awake(_on: bool) {}
