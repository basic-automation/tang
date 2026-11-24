//! Monet-like input on the desktop, via Material Color Utilities
//! (`material-colors`): seed colour or image -> the five tonal palettes
//! Android would expose (accent1 = primary, accent2 = secondary,
//! accent3 = tertiary, neutral1 = neutral, neutral2 = neutral variant).
//! TonalSpot is Android's default style; values match in style, not byte
//! for byte, across Android versions.

use std::path::Path;

use material_colors::color::Rgb as McRgb;
use material_colors::dynamic_color::dynamic_scheme::DynamicScheme;
use material_colors::dynamic_color::variant::Variant;
use material_colors::palette::TonalPalette as McPalette;

use crate::{MonetPalettes, TonalPalette, WallpaperSeeds, TONES};

fn tonal(p: &McPalette) -> TonalPalette {
    TonalPalette(TONES.map(|n| 0xff00_0000 | p.tone(100 - (n / 10) as i32).as_u32()))
}

/// Tonal palettes from a seed colour (0xRRGGBB; alpha ignored).
pub fn from_seed(rgb: u32) -> MonetPalettes {
    let s = DynamicScheme::by_variant(McRgb::from_u32(rgb & 0x00ff_ffff), &Variant::TonalSpot, false, None);
    MonetPalettes {
        accent1: tonal(&s.primary_palette),
        accent2: tonal(&s.secondary_palette),
        accent3: tonal(&s.tertiary_palette),
        neutral1: tonal(&s.neutral_palette),
        neutral2: tonal(&s.neutral_variant_palette),
    }
}

/// Seed colour (0xRRGGBB) from RGB pixels, as Android picks one from a
/// wallpaper: Celebi quantize + Material scoring.
pub fn seed_from_pixels(pixels: &[[u8; 3]]) -> u32 {
    let px: Vec<McRgb> = pixels.iter().map(|&[r, g, b]| McRgb::new(r, g, b)).collect();
    material_colors::image::extract_color(&px).as_u32() & 0x00ff_ffff
}

/// The wallpaper's three most populous colours (0xRRGGBB), the way
/// Android's `WallpaperColors` orders primary / secondary / tertiary:
/// Celebi quantize to a handful of clusters, sorted by pixel count. Unlike
/// [`seed_from_pixels`] (Material scoring, which falls back to Google blue
/// for a grey image) these stay grey for a grey wallpaper, so they are what
/// [`crate::Vibrance::Auto`] should see.
pub fn wallpaper_seeds_from_pixels(pixels: &[[u8; 3]]) -> WallpaperSeeds {
    use material_colors::quantize::{Quantizer, QuantizerCelebi};
    let px: Vec<McRgb> = pixels.iter().map(|&[r, g, b]| McRgb::new(r, g, b)).collect();
    let mut v: Vec<(u32, u32)> = QuantizerCelebi::quantize(&px, 5).color_to_count.into_iter().map(|(c, n)| (c.as_u32() & 0x00ff_ffff, n)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let at = |i: usize| v.get(i).map(|x| x.0);
    WallpaperSeeds { primary: at(0), secondary: at(1), tertiary: at(2) }
}

fn thumbnail(path: &Path) -> Result<Vec<[u8; 3]>, String> {
    let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let small = img.thumbnail(128, 128).to_rgb8();
    let px: Vec<[u8; 3]> = small.pixels().map(|p| p.0).collect();
    if px.is_empty() {
        return Err(format!("{}: empty image", path.display()));
    }
    Ok(px)
}

/// Seed colour from an image file (PNG, JPEG, WebP), downscaled first.
pub fn seed_from_image(path: &Path) -> Result<u32, String> {
    thumbnail(path).map(|px| seed_from_pixels(&px))
}

/// Monet seed plus [`wallpaper_seeds_from_pixels`] from one decode of an
/// image file.
pub fn analyze_image(path: &Path) -> Result<(u32, WallpaperSeeds), String> {
    thumbnail(path).map(|px| (seed_from_pixels(&px), wallpaper_seeds_from_pixels(&px)))
}

/// Tonal palettes from an image file.
pub fn from_image(path: &Path) -> Result<MonetPalettes, String> {
    seed_from_image(path).map(from_seed)
}
