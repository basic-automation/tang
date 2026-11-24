//! Crash-loop guard: if the launcher starts too often without ever running
//! long enough to be called stable, the next start shows a plain app list.

use serde::{Deserialize, Serialize};

/// Starts inside this window (seconds) count toward a loop.
pub const WINDOW: u64 = 180;
/// This many unstable starts in the window trip the guard.
pub const LIMIT: usize = 3;
/// Running this long (seconds) marks the start stable.
pub const STABLE_AFTER: u64 = 30;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Guard {
    /// Unix seconds of recent starts that never became stable.
    #[serde(default)]
    pub starts: Vec<u64>,
}

impl Guard {
    /// Record a start at `now`; returns whether to fall back to the plain list.
    pub fn on_start(&mut self, now: u64) -> bool {
        self.starts.retain(|t| now.saturating_sub(*t) < WINDOW);
        let trip = self.starts.len() >= LIMIT;
        self.starts.push(now);
        trip
    }

    /// The current start survived `STABLE_AFTER`: forget the streak.
    pub fn on_stable(&mut self) {
        self.starts.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trips_after_repeated_unstable_starts() {
        let mut g = Guard::default();
        assert!(!g.on_start(100));
        assert!(!g.on_start(110));
        assert!(!g.on_start(120));
        assert!(g.on_start(130));
    }

    #[test]
    fn old_starts_and_stable_runs_reset() {
        let mut g = Guard::default();
        g.on_start(0);
        g.on_start(10);
        g.on_start(20);
        assert!(!g.on_start(500));
        g.on_stable();
        assert!(!g.on_start(501));
    }
}
