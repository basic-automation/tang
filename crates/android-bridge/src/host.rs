//! Desktop host state shared by the `src/host/*` shims and `crates/desktop`.
//!
//! Everything the phone would do outside Tang (launch an app, show a toast,
//! open Settings) is logged here so scripted runs can assert on it.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// The dev data dir: `$TANG_DATA_DIR`, else `$XDG_DATA_HOME/tang-desktop`.
/// Holds `files/` (a copy of the phone's app files dir, or fixtures) and `cache/`.
pub fn data_dir() -> PathBuf {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        if let Some(d) = std::env::var_os("TANG_DATA_DIR") {
            return PathBuf::from(d);
        }
        let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        });
        base.join("tang-desktop")
    })
    .clone()
}

/// The fake system wallpaper (`files/../wallpaper.png` in the data dir).
pub fn wallpaper_path() -> PathBuf {
    data_dir().join("wallpaper.png")
}

/// Things Tang asked "Android" to do, newest last (`launch pkg/cls`, `toast …`).
pub static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn record(what: impl Into<String>) {
    let s = what.into();
    log::info!("host: {s}");
    LOG.lock().unwrap().push(s);
}

/// Physical px per dp (the 10a: 2.625). Set by the runner from `--density`.
pub static DENSITY: Mutex<f32> = Mutex::new(2.625);

pub fn density() -> f32 {
    *DENSITY.lock().unwrap()
}

/// Wallpaper generation; bumped when Tang sets the "system" wallpaper.
pub static WALLPAPER_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Tinted icon style as the phone draws it: (accent, surface) ARGB, or
/// `None` for original colours.
pub static TINT: Mutex<Option<(u32, u32)>> = Mutex::new(None);

/// An app icon: `icons/<package>.png` in the dev data dir when present
/// (export them from the phone or any icon set), else a coloured squircle
/// hashed from the key, so every app is distinct and stable. Like the
/// phone, the Icon shape setting masks it and the tinted style recolours it.
pub fn icon(key: &str, px: u32) -> crate::icons::IconRgba {
    let mut i = icon_raw(key, px);
    style_icon(&mut i.bgra, px);
    i
}

/// Mask with the Icon shape (as `LauncherBridge.shapePath`) and tint.
fn style_icon(bgra: &mut [u8], px: u32) {
    use tang_theme::corner_shape::{alpha_mask, outline, Corner, ICON_SQUIRCLE, ROUND};
    let s = px as f32;
    let corners = match crate::icons::SHAPE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Some([Corner::new(s / 2.0, ROUND); 4]),
        2 => Some([Corner::new(s / 2.0, ICON_SQUIRCLE); 4]),
        3 => Some([Corner::new(s * 0.22, ROUND); 4]),
        4 => Some([Corner::new(s * 0.06, ROUND); 4]),
        5 => {
            let big = Corner::new(s / 2.0, ROUND);
            Some([big, big, Corner::new(s * 0.12, ROUND), big])
        }
        _ => None,
    };
    let tint = *TINT.lock().unwrap();
    if let Some((accent, surface)) = tint {
        let ch = |v: u32, sh: u32| ((v >> sh) & 0xff) as f32;
        for p in bgra.chunks_exact_mut(4) {
            // Light parts of the icon (its glyph) in accent, the rest surface.
            let lum = (0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32) / 255.0;
            let k = ((lum - 0.55) * 4.0).clamp(0.0, 1.0);
            for (i, sh) in [(0, 0), (1, 8), (2, 16)] {
                p[i] = (ch(surface, sh) * (1.0 - k) + ch(accent, sh) * k) as u8;
            }
        }
    }
    if let Some(c) = corners {
        let m = alpha_mask(px, &outline(s, s, c, 32));
        for (p, a) in bgra.chunks_exact_mut(4).zip(m) {
            // Full tile under the mask (the fallback's own edge is dropped).
            p[3] = if tint.is_some() || p[3] > 0 { a } else { 0 };
        }
    }
}

fn icon_raw(key: &str, px: u32) -> crate::icons::IconRgba {
    let file = data_dir().join("icons").join(format!("{key}.png"));
    if let Ok(img) = image::open(&file) {
        let img = img.resize_exact(px, px, image::imageops::FilterType::Triangle).to_rgba8();
        let mut bgra = img.into_raw();
        for p in bgra.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        return crate::icons::IconRgba { w: px, h: px, bgra, stamp: (0, 0) };
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    let hv = h.finish();
    let hue = (hv % 360) as f32;
    let (r, g, b) = hsv(hue, 0.55, 0.85);
    let (r2, g2, b2) = hsv((hue + 40.0) % 360.0, 0.65, 0.65);
    let n = px as f32;
    let mut bgra = vec![0u8; (px * px * 4) as usize];
    for y in 0..px {
        for x in 0..px {
            // Superellipse |x|^4 + |y|^4 <= 1, 1 px antialiased edge.
            let (u, v) = ((x as f32 + 0.5) / n * 2.0 - 1.0, (y as f32 + 0.5) / n * 2.0 - 1.0);
            let d = (u.abs().powi(4) + v.abs().powi(4)).powf(0.25);
            let a = if crate::icons::SHAPE.load(std::sync::atomic::Ordering::Relaxed) != 0 { 1.0 } else { ((1.0 - d) * n * 0.5 + 0.5).clamp(0.0, 1.0) };
            // Inner glyph: a small disc, so icons read as "something".
            let inner = ((u * u + (v + 0.05) * (v + 0.05)).sqrt() < 0.32) as u8 as f32;
            let t = (y as f32 / n) * (1.0 - inner) + inner * 0.0;
            let mix = |a: f32, b: f32| (a * (1.0 - t) + b * t) as u8;
            let (cr, cg, cb) = if inner > 0.0 { (245u8, 245u8, 245u8) } else { (mix(r, r2), mix(g, g2), mix(b, b2)) };
            let i = ((y * px + x) * 4) as usize;
            bgra[i..i + 4].copy_from_slice(&[cb, cg, cr, (a * 255.0) as u8]);
        }
    }
    crate::icons::IconRgba { w: px, h: px, bgra, stamp: (0, 0) }
}

fn hsv(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    ((r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0)
}
