//! Long-press popup wiring. The component (card, notch, rows, round
//! buttons, glyphs, scroll cue, scrim, layout and motion maths) lives in
//! `tang_ui::menu`; this module adds only what needs app types (permission
//! and weather glyph mapping) and the animator scale.

use std::time::Instant;

pub use tang_ui::menu::*;

/// Animator duration scale (0 = reduce motion), set by the view on resume.
pub static ANIM_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub fn anim_scale() -> f32 {
    f32::from_bits(ANIM_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// Open/close progress (1 = open; the open spring may overshoot) and
/// whether it is still moving.
pub fn progress(opened: Instant, closing: Option<Instant>) -> (f32, bool) {
    open_progress(opened, closing, anim_scale())
}

/// [`progress`] for a menu closed by tapping one of its items (120 ms).
pub fn progress_tap(opened: Instant, closing: Option<Instant>) -> (f32, bool) {
    tang_ui::menu::open_progress_dur(opened, closing, anim_scale(), tang_ui::menu::CLOSE_TAP)
}

/// Network / Sensors use the slashed variant only when not granted.
pub fn perm_glyph(p: launcher_core::Perm, granted: bool) -> Glyph {
    use launcher_core::Perm;
    match p {
        Perm::Network if granted => Glyph::Wifi,
        Perm::Network => Glyph::WifiOff,
        Perm::Sensors if granted => Glyph::Sensors,
        Perm::Sensors => Glyph::SensorsOff,
        Perm::Camera => Glyph::Camera,
        Perm::Microphone => Glyph::Mic,
        Perm::Location => Glyph::Pin,
        Perm::Nearby => Glyph::Nearby,
        Perm::Notifications => Glyph::Bell,
        Perm::Contacts => Glyph::Person,
    }
}

/// Glyph for a glance / forecast weather kind.
pub fn weather_glyph(g: launcher_core::glance::WeatherGlyph) -> Glyph {
    use launcher_core::glance::WeatherGlyph as W;
    match g {
        W::Clear => Glyph::Sun,
        W::Cloud => Glyph::Cloud,
        W::Rain => Glyph::Rain,
        W::Snow => Glyph::Snow,
        W::Fog => Glyph::Fog,
        W::Storm => Glyph::Storm,
    }
}
