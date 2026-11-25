//! The motion vocabulary. Every spring in Tang is one of these (or `scaled`).

use crate::spring::SpringCfg;

/// Press / hold feedback (ζ ≈ 0.45, lively).
pub const HOLD: SpringCfg = SpringCfg::new(600.0, 22.0, 1.0);
/// Lift, focus, selection slides (ζ ≈ 0.7).
pub const LIFT: SpringCfg = SpringCfg::new(400.0, 28.0, 1.0);
/// Launch squash (ζ ≈ 0.46).
pub const LAUNCH: SpringCfg = SpringCfg::new(300.0, 16.0, 1.0);
/// Drop / settle bounce (ζ ≈ 0.4).
pub const SETTLE: SpringCfg = SpringCfg::new(500.0, 18.0, 1.0);
/// Re-rank / scroll slide (ζ ≈ 0.63, ~250 ms, a little overshoot).
pub const SLIDE: SpringCfg = SpringCfg::new(500.0, 28.0, 1.0);
/// Page settle, page edge release, folder open (ζ ≈ 0.795, < 280 ms to 2 %).
pub const PAGE: SpringCfg = SpringCfg::new(380.0, 31.0, 1.0);
/// Alpha, scrim, colour: critically damped, never overshoots (~200 ms).
pub const FADE: SpringCfg = SpringCfg::new(800.0, 57.0, 1.0);
/// Exits and folder close: ≈ PAGE scaled 1.36× (< 210 ms to 2 %).
pub const CLOSE: SpringCfg = SpringCfg::new(700.0, 42.0, 1.0);
/// Drawer sheet: k = 400, ζ = 0.8.
pub const DRAWER: SpringCfg = SpringCfg::new(400.0, 32.0, 1.0);

/// Tween durations (ms) for non-spatial values.
pub const FADE_MS: u32 = 100;
pub const CROSSFADE_MS: u32 = 150;

/// The named tokens, for tests and debug overlays.
pub const ALL: [(&str, SpringCfg); 9] =
    [("HOLD", HOLD), ("LIFT", LIFT), ("LAUNCH", LAUNCH), ("SETTLE", SETTLE), ("SLIDE", SLIDE), ("PAGE", PAGE), ("FADE", FADE), ("CLOSE", CLOSE), ("DRAWER", DRAWER)];
