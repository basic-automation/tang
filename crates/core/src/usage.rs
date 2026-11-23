//! Launch history → a "frecency" score (frequency decayed by recency).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::AppId;

/// Seconds for a launch's weight to halve.
const HALF_LIFE_SECS: f64 = 7.0 * 24.0 * 3600.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// Decayed launch weight as of `updated`.
    weight: f64,
    /// Unix seconds of the last update.
    updated: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Usage {
    entries: HashMap<AppId, Entry>,
}

fn decay(weight: f64, from: u64, to: u64) -> f64 {
    let dt = to.saturating_sub(from) as f64;
    weight * 0.5f64.powf(dt / HALF_LIFE_SECS)
}

impl Usage {
    /// Record a launch at `now` (unix seconds).
    pub fn record(&mut self, id: &AppId, now: u64) {
        let e = self.entries.entry(id.clone()).or_default();
        e.weight = decay(e.weight, e.updated, now) + 1.0;
        e.updated = now;
    }

    /// Current frecency weight; 0 for never-launched apps.
    pub fn score(&self, id: &AppId, now: u64) -> f64 {
        self.entries.get(id).map_or(0.0, |e| decay(e.weight, e.updated, now))
    }

    /// Drop apps that are no longer installed.
    pub fn retain(&mut self, keep: impl Fn(&AppId) -> bool) {
        self.entries.retain(|id, _| keep(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    #[test]
    fn more_launches_score_higher() {
        let (a, b) = (AppId::from("a/A"), AppId::from("b/B"));
        let mut u = Usage::default();
        u.record(&a, 0);
        u.record(&a, 0);
        u.record(&b, 0);
        assert!(u.score(&a, 0) > u.score(&b, 0));
    }

    #[test]
    fn weight_halves_after_half_life() {
        let a = AppId::from("a/A");
        let mut u = Usage::default();
        u.record(&a, 0);
        let s = u.score(&a, 7 * DAY);
        assert!((s - 0.5).abs() < 1e-9, "{s}");
    }

    #[test]
    fn recent_beats_old_heavy_use() {
        let (old, new) = (AppId::from("o/O"), AppId::from("n/N"));
        let mut u = Usage::default();
        for _ in 0..4 {
            u.record(&old, 0);
        }
        u.record(&new, 30 * DAY);
        assert!(u.score(&new, 30 * DAY) > u.score(&old, 30 * DAY));
    }

    #[test]
    fn unknown_app_scores_zero() {
        assert_eq!(Usage::default().score(&"x/X".into(), 0), 0.0);
    }
}
