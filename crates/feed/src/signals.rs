//! Reading signals: read ratio and the personal reading speed estimate.
use crate::store::Entry;

pub const DEFAULT_WPM: f64 = 230.0;
pub const MIN_WPM: f64 = 120.0;
pub const MAX_WPM: f64 = 500.0;
/// Articles under this many words don't produce a read ratio (title-only posts, link posts).
pub const MIN_WORDS: u32 = 50;
const MAX_SAMPLES: usize = 51;

/// Visible reader time ÷ expected time at `wpm`, capped at 1. None for very short articles.
pub fn read_ratio(read_secs: f64, words: u32, wpm: f64) -> Option<f64> {
    if words < MIN_WORDS { return None }
    let expected = words as f64 / wpm * 60.0;
    Some((read_secs.max(0.0) / expected).min(1.0))
}

/// Uncapped ratio, used to decide whether an article was clearly finished.
fn raw_ratio(read_secs: f64, words: u32, wpm: f64) -> f64 { read_secs / (words as f64 / wpm * 60.0) }

/// Reader visible-time accounting: only foreground, on-screen intervals count, and a
/// single interval is capped (a phone left on the table isn't reading).
#[derive(Debug, Clone)]
pub struct ReadClock { started: Option<f64>, pub total: f64 }
pub const MAX_INTERVAL_SECS: f64 = 120.0;
impl ReadClock {
    pub fn new() -> Self { Self { started: None, total: 0.0 } }
    pub fn visible(&mut self, now: f64) { if self.started.is_none() { self.started = Some(now) } }
    pub fn hidden(&mut self, now: f64) {
        if let Some(s) = self.started.take() { self.total += (now - s).clamp(0.0, MAX_INTERVAL_SECS) }
    }
    /// Any input (scroll) splits the interval so long reads aren't cut by the cap.
    pub fn activity(&mut self, now: f64) { if self.started.is_some() { self.hidden(now); self.visible(now) } }
}
impl Default for ReadClock { fn default() -> Self { Self::new() } }

/// Running-median reading speed learned from clearly finished articles.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Speed { pub samples: Vec<f64> }

impl Speed {
    pub fn wpm(&self) -> f64 {
        if self.samples.is_empty() { return DEFAULT_WPM }
        let mut s = self.samples.clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let m = if s.len() % 2 == 1 { s[s.len() / 2] } else { (s[s.len() / 2 - 1] + s[s.len() / 2]) / 2.0 };
        m.clamp(MIN_WPM, MAX_WPM)
    }
    pub fn learned(&self) -> bool { !self.samples.is_empty() }

    /// Feed a finished reading session. Counts only when scrolled to the end and the raw
    /// ratio at the current estimate is 0.6–1.5. Returns whether it was used.
    pub fn observe(&mut self, read_secs: f64, words: u32, depth: f64) -> bool {
        if words < MIN_WORDS || depth < 0.95 || read_secs <= 0.0 { return false }
        let r = raw_ratio(read_secs, words, self.wpm());
        if !(0.6..=1.5).contains(&r) { return false }
        let sample = (words as f64 / (read_secs / 60.0)).clamp(MIN_WPM, MAX_WPM);
        self.samples.push(sample);
        if self.samples.len() > MAX_SAMPLES { self.samples.remove(0); }
        true
    }
    pub fn reset(&mut self) { self.samples.clear() }
}

/// Per-entry read ratio at a given speed.
pub fn entry_ratio(e: &Entry, wpm: f64) -> Option<f64> {
    if !e.opened { return None }
    read_ratio(e.read_secs, e.item.words, wpm)
}
