//! Long-press popup wiring. The component (card, notch, rows, round
//! buttons, glyphs, scroll cue, scrim, layout and motion maths) lives in
//! `tang_ui::menu`; this module adds only what needs app types (permission
//! and weather glyph mapping) and the animator scale.

pub use tang_ui::menu::*;

/// Animator duration scale (0 = reduce motion), set by the view on resume.
pub static ANIM_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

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

/// Glyph for a lowdown / forecast weather kind.
pub fn weather_glyph(g: launcher_core::lowdown::WeatherGlyph) -> Glyph {
    use launcher_core::lowdown::WeatherGlyph as W;
    match g {
        W::Clear => Glyph::Sun,
        W::Cloud => Glyph::Cloud,
        W::Rain => Glyph::Rain,
        W::Snow => Glyph::Snow,
        W::Fog => Glyph::Fog,
        W::Storm => Glyph::Storm,
    }
}
