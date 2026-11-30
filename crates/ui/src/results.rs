//! Search results geometry (Phase 3.7 E + M): condensed row metrics in rem,
//! the measured drop order, the scroll thumb and the top fade. Pure numbers,
//! so the app's results card and the Recordings search rows share them and
//! they are unit-tested on the desktop.

use crate::text::font_scale;

/// Row metrics (M, supersedes E's 48 / 32). Sizes in dp at font scale 1.
pub mod metrics {
    /// Icon side at font scale 1 (1.5 rem: the H4 name's line box).
    pub const ICON: f32 = 24.0;
    /// Row height floor (2.5 rem at scale 1).
    pub const ROW: f32 = 48.0;
    /// Left inset before the icon.
    pub const INSET: f32 = 12.0;
    /// Icon → text gap and name → companion gap.
    pub const GAP: f32 = 12.0;
    /// Kept clear of the card's right edge (its corner curve).
    pub const RIGHT_CLEAR: f32 = 16.0;
    /// Gear glyph on a setting tile (rem).
    pub const GEAR: f32 = 12.0;
    /// Tag: 16 dp tall, radius 8, 1 dp outline.
    pub const TAG_H: f32 = 16.0;
    pub const TAG_RADIUS: f32 = 8.0;
    /// Pressed band inset (x, y) and radius.
    pub const PRESS_X: f32 = 4.0;
    pub const PRESS_Y: f32 = 2.0;
    pub const PRESS_RADIUS: f32 = 12.0;
    /// Offline (wifi-off) glyph and its right inset.
    pub const OFFLINE: f32 = 16.0;
    pub const OFFLINE_RIGHT: f32 = 12.0;
    /// Card inner radius (RADIUS_CARD 20 less the 2 dp border).
    pub const INNER_RADIUS: f32 = 18.0;
    /// Scroll thumb: width, inset from the inner right edge, track inset top
    /// and bottom (clear of the 18 dp curves), minimum length.
    pub const THUMB_W: f32 = 3.0;
    pub const THUMB_RIGHT: f32 = 8.0;
    pub const THUMB_INSET: f32 = 18.0;
    pub const THUMB_MIN: f32 = 18.0;
    /// Thumb colour alpha over `text_dim` (~70 %).
    pub const THUMB_ALPHA: u8 = 0xb3;
    /// Top fade: six 6 dp bands of `surface`, top to bottom.
    pub const FADE_BAND: f32 = 6.0;
    pub const FADE_ALPHAS: [u8; 6] = [0xe8, 0xc0, 0x90, 0x60, 0x30, 0x10];
}
use metrics::*;

/// Icon side in dp at the current system font scale (`rem(24)`).
pub fn icon_size() -> f32 {
    ICON * font_scale()
}

/// Row height in dp: `max(48 dp, rem(48))` (48 dp touch target, user decision 2026-11-30).
pub fn row_height() -> f32 {
    row_height_at(font_scale())
}

pub fn row_height_at(scale: f32) -> f32 {
    ROW.max(ROW * scale)
}

/// Gear glyph size in dp (`rem(12)`).
pub fn gear_size() -> f32 {
    GEAR * font_scale()
}

/// Tag height in dp: 16 at font scale 1, growing with its rem(10) text.
pub fn tag_height() -> f32 {
    TAG_H.max(TAG_H * font_scale())
}

/// Room for the name and its companions in a row `row_w` wide: everything
/// right of the icon gap, less the right clearance and a right-edge glyph.
pub fn name_room(row_w: f32, icon: f32, offline: bool) -> f32 {
    row_w - INSET - icon - GAP - RIGHT_CLEAR - if offline { OFFLINE + OFFLINE_RIGHT - RIGHT_CLEAR + GAP } else { 0.0 }
}

/// What a row keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    /// Trailing reason (`· reason`) shown.
    pub reason: bool,
    /// Tags kept from the front (the rightmost drop first).
    pub tags: usize,
    /// Leading `Parent ›` shown (setting rows).
    pub lead: bool,
    /// The name fits whole (else it ellipsizes).
    pub name_whole: bool,
}

/// Measured drop order (E, with the review corrections): the reason drops
/// whole first, then tags whole (rightmost first), then the leading parent
/// breadcrumb, and only then is the name cut. Widths in dp; `lead` and
/// `reason` 0 when absent. Every companion costs its width plus [`GAP`].
pub fn fit(room: f32, name: f32, lead: f32, tags: &[f32], reason: f32) -> Fit {
    let cost = |w: f32| if w > 0.0 { w + GAP } else { 0.0 };
    let tags_w = |n: usize| tags[..n].iter().map(|w| w + GAP).sum::<f32>();
    let mut f = Fit { reason: reason > 0.0, tags: tags.len(), lead: lead > 0.0, name_whole: true };
    let used = |f: &Fit| name + if f.lead { cost(lead) } else { 0.0 } + tags_w(f.tags) + if f.reason { cost(reason) } else { 0.0 };
    if used(&f) <= room {
        return f;
    }
    f.reason = false;
    while f.tags > 0 && used(&f) > room {
        f.tags -= 1;
    }
    if used(&f) > room {
        f.lead = false;
    }
    f.name_whole = used(&f) <= room;
    f
}

/// Scroll thumb `(y, length)` in the clip area, or None when nothing
/// overflows. `view` is the clip height, `max` the max scroll offset, `off`
/// the current offset (both ≥ 0). It follows the offset directly (no easing).
pub fn thumb(view: f32, max: f32, off: f32) -> Option<(f32, f32)> {
    if max <= 0.5 || view <= 0.0 {
        return None;
    }
    let track = (view - 2.0 * THUMB_INSET).max(0.0);
    let len = (track * view / (view + max)).max(THUMB_MIN).min(track);
    Some((THUMB_INSET + (track - len) * (off / max).clamp(0.0, 1.0), len))
}

/// Whether the top fade shows: the list overflows and is not at its top.
/// It toggles instantly (no animation).
pub fn fade_visible(max: f32, off: f32) -> bool {
    max > 0.5 && off > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_the_font_scale_with_a_48_floor() {
        assert_eq!(row_height_at(1.0), 48.0);
        assert_eq!(row_height_at(0.85), 48.0);
        assert!((row_height_at(1.3) - 62.4).abs() < 1e-4);
    }

    #[test]
    fn everything_fits() {
        assert_eq!(fit(300.0, 100.0, 0.0, &[40.0, 40.0], 50.0), Fit { reason: true, tags: 2, lead: false, name_whole: true });
    }

    #[test]
    fn reason_drops_whole_first() {
        // name 100 + tags 2×52 = 204; reason 50 + 12 would make 266 > 250.
        assert_eq!(fit(250.0, 100.0, 0.0, &[40.0, 40.0], 50.0), Fit { reason: false, tags: 2, lead: false, name_whole: true });
    }

    #[test]
    fn tags_drop_rightmost_first_then_lead_then_name() {
        let tags = [40.0, 40.0];
        assert_eq!(fit(160.0, 100.0, 0.0, &tags, 0.0).tags, 1);
        let f = fit(150.0, 100.0, 30.0, &tags, 0.0);
        assert_eq!((f.tags, f.lead, f.name_whole), (0, true, true));
        let f = fit(120.0, 100.0, 30.0, &tags, 0.0);
        assert_eq!((f.tags, f.lead, f.name_whole), (0, false, true));
        let f = fit(80.0, 100.0, 30.0, &tags, 20.0);
        assert_eq!(f, Fit { reason: false, tags: 0, lead: false, name_whole: false });
    }

    #[test]
    fn thumb_track_clears_the_corners() {
        assert_eq!(thumb(200.0, 0.0, 0.0), None);
        let (y, len) = thumb(200.0, 200.0, 0.0).unwrap();
        assert_eq!((y, len), (18.0, 82.0));
        let (y, len) = thumb(200.0, 200.0, 200.0).unwrap();
        assert_eq!(y + len, 200.0 - 18.0);
        // Minimum length.
        assert_eq!(thumb(200.0, 100_000.0, 0.0).unwrap().1, THUMB_MIN);
    }

    #[test]
    fn fade_only_when_scrolled_off_the_top() {
        assert!(!fade_visible(0.0, 0.0));
        assert!(!fade_visible(100.0, 0.0));
        assert!(fade_visible(100.0, 10.0));
    }

    #[test]
    fn fade_bands_are_36_dp() {
        assert_eq!(FADE_BAND * FADE_ALPHAS.len() as f32, 36.0);
    }
}
