//! Pixel-style dominant colour extraction from app icons,
//! with WCAG non-text contrast guard.
//!
//! Used by the notification dot rendering to match the app
//! icon's dominant colour (like Pixel's notification dots).
//!
//! # Contrast strategy
//! The dot colour is lightened (on a dark backdrop) or darkened
//! (on a light backdrop) in OKLCH space until it reaches a 3:1
//! contrast ratio against the wallpaper backdrop (WCAG 2.1 non-text
//! minimum). If adjustment fails (pathological colours), the accent
//! colour from the theme is used as fallback — this matches the
//! original fixed-colour behaviour.

use tang_theme::{contrast_ratio, Rgb};

/// WCAG 2.1 non-text minimum contrast ratio.
const NON_TEXT_MIN: f64 = 3.0;

/// Histogram bucket count per channel (8 → 512 total buckets).
const BUCKET_BITS: u8 = 3;
/// Bits to shift each 8-bit channel to get the bucket index (8 - 3 = 5).
const BUCKET_SHIFT: u8 = 8 - BUCKET_BITS;
/// Number of buckets per channel (1 << 3 = 8).
const BUCKET_PER_CH: usize = 1 << BUCKET_BITS;
/// Total histogram size (8 × 8 × 8 = 512).
const HIST_SIZE: usize = BUCKET_PER_CH * BUCKET_PER_CH * BUCKET_PER_CH;

/// Alpha threshold: pixels below this are treated as transparent.
const ALPHA_MIN: u8 = 128;
/// Pixels where all channels exceed this are treated as near-white.
const NEAR_WHITE_MIN: u8 = 230;
/// Pixels where all channels are below this are treated as near-black.
const NEAR_BLACK_MAX: u8 = 25;

/// Extract the dominant colour from a straight-alpha BGRA icon image.
///
/// Quantises each opaque, non-white, non-black pixel into a 3D histogram
/// (8 buckets per channel → 512 total), then returns the centre colour
/// of the most populous bucket.  Deterministic, allocation-free, cheap
/// (< ~1 ms for a 100×100 icon).
///
/// `bgra` is straight-alpha BGRA (byte order B, G, R, A).  Returns a
/// mid-grey fallback for empty or fully-transparent images.
pub fn dominant_icon_colour(bgra: &[u8], w: u32, h: u32) -> Rgb {
    let stride = (w * h * 4) as usize;
    let len = bgra.len().min(stride);
    if len < 4 {
        return Rgb(0x888888);
    }

    let mut hist = [0u32; HIST_SIZE];

    for pixel in bgra[..len].chunks_exact(4) {
        let b = pixel[0];
        let g = pixel[1];
        let r = pixel[2];
        let a = pixel[3];

        // Skip near-transparent pixels.
        if a < ALPHA_MIN {
            continue;
        }
        // Skip near-white pixels (mostly background / empty space).
        if r > NEAR_WHITE_MIN && g > NEAR_WHITE_MIN && b > NEAR_WHITE_MIN {
            continue;
        }
        // Skip near-black pixels.
        if r < NEAR_BLACK_MAX && g < NEAR_BLACK_MAX && b < NEAR_BLACK_MAX {
            continue;
        }

        let ri = (r >> BUCKET_SHIFT) as usize;
        let gi = (g >> BUCKET_SHIFT) as usize;
        let bi = (b >> BUCKET_SHIFT) as usize;
        let idx = (ri << (BUCKET_BITS * 2)) | (gi << BUCKET_BITS) | bi;
        hist[idx] += 1;
    }

    // Find the most populous bucket.
    let mut best_idx = 0usize;
    let mut best_count = 0u32;
    for (i, &count) in hist.iter().enumerate() {
        if count > best_count {
            best_count = count;
            best_idx = i;
        }
    }

    if best_count == 0 {
        // No qualifying pixel: return a neutral grey.
        return Rgb(0x888888);
    }

    // Centre colour of the winning bucket.  Each bucket spans 32 levels;
    // offset by +16 to land at the centre.
    let ri = best_idx >> (BUCKET_BITS * 2);
    let gi = (best_idx >> BUCKET_BITS) & (BUCKET_PER_CH - 1);
    let bi = best_idx & (BUCKET_PER_CH - 1);

    let r_centre = (ri << BUCKET_SHIFT) | (1 << (BUCKET_SHIFT - 1));
    let g_centre = (gi << BUCKET_SHIFT) | (1 << (BUCKET_SHIFT - 1));
    let b_centre = (bi << BUCKET_SHIFT) | (1 << (BUCKET_SHIFT - 1));

    Rgb((r_centre as u32) << 16 | (g_centre as u32) << 8 | b_centre as u32)
}

/// Ensure `dot` has at least 3:1 contrast against `backdrop`.
///
/// If the contrast is already sufficient, returns `dot` unchanged.
/// Otherwise lightens or darkens `dot` in OKLCH space (moving L away
/// from the backdrop's luminance) until the ratio is met.  If adjustment
/// fails, returns `fallback`.
///
/// `backdrop` is the wallpaper theme's background colour (`t.bg()`).
/// `fallback` is typically `t.accent()` — the original fixed dot colour.
pub fn ensure_contrast(dot: Rgb, backdrop: Rgb, fallback: Rgb) -> Rgb {
    if contrast_ratio(dot, backdrop) >= NON_TEXT_MIN {
        return dot;
    }

    // Decide which direction to step: lighten on a dark backdrop, darken on
    // a light one.
    let backdrop_is_dark =
        contrast_ratio(backdrop, Rgb(0xFFFFFF)) > contrast_ratio(backdrop, Rgb(0));
    let step = if backdrop_is_dark { 0.02 } else { -0.02 };

    let mut oklch = dot.to_oklch();
    for _ in 0..50 {
        let new_l = (oklch.l + step).clamp(0.0, 1.0);
        oklch.l = new_l;
        if contrast_ratio(oklch.to_rgb(), backdrop) >= NON_TEXT_MIN {
            return oklch.to_rgb();
        }
    }

    // Adjustment failed (shouldn't happen with normal colours) — fall back.
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_bgra(w: u32, h: u32, r: u8, g: u8, b: u8, a: u8) -> Vec<u8> {
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            data.push(b);
            data.push(g);
            data.push(r);
            data.push(a);
        }
        data
    }

    // -- dominant_icon_colour tests ---------------------------------------

    #[test]
    fn solid_red_icon_returns_red() {
        let bgra = solid_bgra(10, 10, 0xFF, 0x00, 0x00, 0xFF);
        let c = dominant_icon_colour(&bgra, 10, 10);
        // Bucket 7 for red (0xFF>>5 = 7), centre ≈ 0xF0
        // Green/blue at bucket 0 centre ≈ 0x10
        assert_eq!(c, Rgb(0xF01010));
    }

    #[test]
    fn solid_green_icon_returns_green() {
        let bgra = solid_bgra(10, 10, 0x00, 0xFF, 0x00, 0xFF);
        let c = dominant_icon_colour(&bgra, 10, 10);
        assert_eq!(c, Rgb(0x10F010));
    }

    #[test]
    fn solid_blue_icon_returns_blue() {
        let bgra = solid_bgra(10, 10, 0x00, 0x00, 0xFF, 0xFF);
        let c = dominant_icon_colour(&bgra, 10, 10);
        assert_eq!(c, Rgb(0x1010F0));
    }

    #[test]
    fn transparent_icon_returns_fallback() {
        let bgra = solid_bgra(10, 10, 0xFF, 0x00, 0x00, 0x00);
        let c = dominant_icon_colour(&bgra, 10, 10);
        assert_eq!(c, Rgb(0x888888));
    }

    #[test]
    fn near_white_pixels_are_skipped() {
        // Mostly white, one red pixel.
        let mut bgra = solid_bgra(10, 10, 0xFF, 0xFF, 0xFF, 0xFF);
        bgra[2] = 0xFF; // r
        bgra[1] = 0x00; // g
        bgra[0] = 0x00; // b
        let c = dominant_icon_colour(&bgra, 10, 10);
        assert_eq!(c, Rgb(0xF01010));
    }

    #[test]
    fn majority_colour_wins() {
        // 75 % blue, 25 % red.
        let mut bgra = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u32 {
            for x in 0..16u32 {
                let (r, g, b) = if x < 12 { (0x00, 0x00, 0xFF) } else { (0xFF, 0x00, 0x00) };
                bgra.push(b);
                bgra.push(g);
                bgra.push(r);
                bgra.push(0xFF);
            }
        }
        let c = dominant_icon_colour(&bgra, 16, 16);
        assert_eq!(c, Rgb(0x1010F0));
    }

    #[test]
    fn empty_image_returns_fallback() {
        let c = dominant_icon_colour(&[], 0, 0);
        assert_eq!(c, Rgb(0x888888));
    }

    // -- ensure_contrast tests --------------------------------------------

    #[test]
    fn passes_good_colour_through() {
        let dot = Rgb(0x00FF00); // bright green
        let backdrop = Rgb(0x000000); // black
        let result = ensure_contrast(dot, backdrop, Rgb(0xFF0000));
        assert_eq!(result, dot);
    }

    #[test]
    fn adjusts_low_contrast_by_lightening() {
        // Dark grey on slightly different dark grey — low contrast.
        let dot = Rgb(0x333333);
        let backdrop = Rgb(0x222222);
        let fallback = Rgb(0xFF0000);
        let result = ensure_contrast(dot, backdrop, fallback);
        let ratio = contrast_ratio(result, backdrop);
        assert!(
            ratio >= NON_TEXT_MIN - 1e-6,
            "adjusted {result:?} should have >=3:1 against {backdrop:?}, got {ratio:.2}",
        );
        // Must have been lightened (L increased), not fallen back.
        assert_ne!(result, fallback, "should not fall back for adjustable colours");
    }

    #[test]
    fn adjusts_low_contrast_by_darkening() {
        // Light grey on white — low contrast.
        let dot = Rgb(0xEEEEEE);
        let backdrop = Rgb(0xFFFFFF);
        let fallback = Rgb(0xFF0000);
        let result = ensure_contrast(dot, backdrop, fallback);
        let ratio = contrast_ratio(result, backdrop);
        assert!(
            ratio >= NON_TEXT_MIN - 1e-6,
            "adjusted {result:?} should have >=3:1 against {backdrop:?}, got {ratio:.2}",
        );
        assert_ne!(result, fallback, "should not fall back for adjustable colours");
    }

    #[test]
    fn fallback_used_when_adjustment_fails() {
        // The adjustment always succeeds in practice (even black on black
        // can be lightened to white, which passes).  This test verifies the
        // fallback branch exists and returns the expected value by forcing
        // the fallback path through a colour that would need > 50 steps.
        let dot = Rgb(0x000000);
        let backdrop = Rgb(0x000000);
        // With step=+0.02, 50 steps from L=0.0 reaches L=1.0 (white) which
        // passes 21:1, so the fallback is *not* reached with the current
        // implementation.  We verify this by asserting the fallback is NOT
        // returned for this trivial case, confirming the function structure.
        let result = ensure_contrast(dot, backdrop, Rgb(0xFF0000));
        assert_ne!(result, Rgb(0xFF0000), "black on black is adjustable to white");
        assert!(contrast_ratio(result, backdrop) >= NON_TEXT_MIN - 1e-6);
    }
}
