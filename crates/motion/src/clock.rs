//! Per-window frame clock: animation time from vsync timestamps.
//!
//! The platform hands each frame a [`FrameStamp`] (choreographer
//! `frameTimeNanos` + measured refresh interval). Animation time targets the
//! frame's expected *presentation* (`vsync + interval`, or the API 33
//! expected-present time when available). `dt` is never clamped below the
//! [`STALL_CAP`], so after a hitch animations catch up instead of lagging.
//!
//! The clock never forces a refresh rate. Android's adaptive refresh picks the
//! rate; the clock measures whatever it is and stays exact at any of them.

use crate::stats::FrameStats;

/// Longest single step (resume from background, debugger pause).
pub const STALL_CAP: f32 = 0.250;
/// Interval assumed until one is measured (120 Hz: the tightest budget).
pub const DEFAULT_INTERVAL_NS: i64 = 8_333_333;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStamp {
    /// Choreographer `frameTimeNanos` (CLOCK_MONOTONIC).
    pub vsync_ns: i64,
    /// API 33+ expected presentation time, if the platform has it.
    pub present_ns: Option<i64>,
    /// Measured refresh interval (8_333_333 at 120 Hz). 0 = unknown.
    pub interval_ns: i64,
    /// Monotonic per vsync; repeats mean "same frame".
    pub frame_index: u64,
}

#[derive(Debug)]
pub struct FrameClock {
    now_ns: i64,
    prev_ns: Option<i64>,
    dt: f32,
    interval_ns: i64,
    frame_index: u64,
    active: u32,
    touching: bool,
    /// The previous frame asked for a successor (false = we were idle).
    was_active: bool,
    /// The last frame woke from idle: its stamp may be a stale vsync (a render
    /// off a notify reuses the last vsync), so the next gap is not trusted.
    woke: bool,
    pub stats: FrameStats,
}

impl Default for FrameClock {
    fn default() -> Self {
        FrameClock {
            now_ns: 0,
            prev_ns: None,
            dt: DEFAULT_INTERVAL_NS as f32 * 1e-9,
            interval_ns: DEFAULT_INTERVAL_NS,
            frame_index: 0,
            active: 0,
            touching: false,
            was_active: false,
            woke: false,
            stats: FrameStats::default(),
        }
    }
}

impl FrameClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a frame. Call once per drawn frame, before any `Animator::tick`.
    /// A stamp whose `frame_index` equals the current one is ignored (a view
    /// rendered twice in one frame must not double-step).
    pub fn begin_frame(&mut self, s: FrameStamp) {
        if s.frame_index == self.frame_index && self.prev_ns.is_some() {
            return;
        }
        if s.interval_ns > 0 {
            self.interval_ns = s.interval_ns;
        }
        let now = s.present_ns.unwrap_or(s.vsync_ns + self.interval_ns);
        let interval = self.interval_ns as f32 * 1e-9;
        self.dt = match self.prev_ns {
            // First frame after idle, and the one after it (the wake frame's stamp
            // can be a stale vsync): one interval, never the idle gap. Without the
            // second, an entrance started on the wake frame took a 250 ms step and
            // landed in one frame (read-aloud player, 10a).
            Some(p) if self.was_active && !self.woke => (((now - p) as f32) * 1e-9).clamp(0.0, STALL_CAP),
            _ => interval,
        };
        let trusted = self.was_active && !self.woke;
        self.woke = !self.was_active;
        if trusted {
            if let Some(p) = self.prev_ns {
                self.stats.frame(now - p, self.interval_ns);
            }
        }
        self.prev_ns = Some(now);
        self.now_ns = now;
        self.frame_index = s.frame_index;
        self.active = 0;
    }

    /// Fallback when the platform gives no stamp (desktop preview, tests):
    /// a monotonic nanosecond reading, snapped to the measured interval.
    pub fn begin_frame_at(&mut self, mono_ns: i64) {
        let idx = (mono_ns / self.interval_ns.max(1)) as u64;
        let idx = if idx == self.frame_index { idx + 1 } else { idx };
        self.begin_frame(FrameStamp { vsync_ns: mono_ns, present_ns: None, interval_ns: 0, frame_index: idx });
    }

    /// Seconds to advance this frame (0 < dt ≤ STALL_CAP).
    pub fn dt(&self) -> f32 {
        self.dt
    }
    /// Animation time of this frame (expected present), ns.
    pub fn now_ns(&self) -> i64 {
        self.now_ns
    }
    pub fn frame_index(&self) -> u64 {
        self.frame_index
    }
    pub fn interval_ns(&self) -> i64 {
        self.interval_ns
    }
    /// Measured refresh rate, Hz.
    pub fn refresh_hz(&self) -> f32 {
        1e9 / self.interval_ns.max(1) as f32
    }

    /// A view reports how many of its values are still moving.
    pub fn report(&mut self, moving: u32) {
        self.active += moving;
    }
    pub fn report_moving(&mut self, moving: bool) {
        self.active += moving as u32;
    }
    /// A finger is down on an animated surface (keeps frames coming).
    pub fn set_touching(&mut self, on: bool) {
        self.touching = on;
    }
    pub fn active(&self) -> u32 {
        self.active
    }

    /// Whether the window needs another frame. Call at the end of the frame;
    /// if true, the driver makes exactly ONE `request_animation_frame`.
    /// False means zero idle frames: no request, no choreographer callback.
    pub fn end_frame(&mut self) -> bool {
        let want = self.active > 0 || self.touching;
        if self.was_active && !want {
            self.stats.burst_end(self.interval_ns);
        }
        self.was_active = want;
        want
    }

    pub fn wants_frame(&self) -> bool {
        self.active > 0 || self.touching
    }
}
