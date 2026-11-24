//! Daily-driver soak log: the facts the soak gates need, one record per
//! local day, kept in `soak.toml` (machine-written) and judged here.
//!
//! Gates (ROADMAP "Daily-driver soak"):
//! - daily driver: 7 consecutive days on which Tang was the default home
//!   every time it was checked, with zero crash-loop-guard fallbacks;
//! - folders: 7 consecutive days on which at least 3 distinct folders were
//!   used (opened, or an app launched from one).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// One local day ("YYYY-MM-DD").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// Process starts (cold launches of the launcher).
    pub starts: u32,
    /// Starts that fell back to the plain app list.
    pub fallbacks: u32,
    /// Default-home checks (on each resume) and how many found Tang not default.
    pub home_checks: u32,
    pub not_default: u32,
    /// Distinct folders used (opened, or launched from).
    pub folders: BTreeSet<String>,
    /// App launches (any surface), for context in the report.
    pub launches: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Soak {
    #[serde(default)]
    pub days: BTreeMap<String, Day>,
}

/// Outcome of one gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    pub passed: bool,
    /// Longest streak of consecutive qualifying days so far.
    pub streak: u32,
    /// Days that broke a streak, with why.
    pub breaks: Vec<(String, String)>,
}

/// Days needed for each gate.
pub const SOAK_DAYS: u32 = 7;
/// Distinct folders a day needs for the folders gate.
pub const FOLDERS_PER_DAY: usize = 3;

impl Soak {
    fn day(&mut self, date: &str) -> &mut Day {
        // Keep the file small: ~60 days is plenty for a 7-day gate.
        while self.days.len() >= 60 {
            let first = self.days.keys().next().cloned().unwrap();
            self.days.remove(&first);
        }
        self.days.entry(date.to_string()).or_default()
    }

    pub fn start(&mut self, date: &str, fallback: bool) {
        let d = self.day(date);
        d.starts += 1;
        if fallback {
            d.fallbacks += 1;
        }
    }

    pub fn home_check(&mut self, date: &str, is_default: bool) {
        let d = self.day(date);
        d.home_checks += 1;
        if !is_default {
            d.not_default += 1;
        }
    }

    pub fn folder_used(&mut self, date: &str, folder: &str) {
        self.day(date).folders.insert(folder.to_string());
    }

    pub fn launched(&mut self, date: &str) {
        self.day(date).launches += 1;
    }

    /// Daily-driver gate: a day qualifies when Tang was checked at least once,
    /// was default every time, and had no fallback. Days must be consecutive
    /// calendar days (a day with no record breaks the streak).
    pub fn daily_driver(&self) -> Gate {
        self.streak(|d| {
            if d.home_checks == 0 {
                Err("never checked (launcher not opened)".into())
            } else if d.not_default > 0 {
                Err(format!("not default home in {}/{} checks", d.not_default, d.home_checks))
            } else if d.fallbacks > 0 {
                Err(format!("{} crash-loop fallback(s)", d.fallbacks))
            } else {
                Ok(())
            }
        })
    }

    /// Folders gate: ≥ 3 distinct folders used each day.
    pub fn folders(&self) -> Gate {
        self.streak(|d| {
            if d.folders.len() >= FOLDERS_PER_DAY {
                Ok(())
            } else {
                Err(format!("{} folder(s) used", d.folders.len()))
            }
        })
    }

    fn streak(&self, ok: impl Fn(&Day) -> Result<(), String>) -> Gate {
        let (mut best, mut cur, mut prev): (u32, u32, Option<i64>) = (0, 0, None);
        let mut breaks = vec![];
        for (date, d) in &self.days {
            let Some(n) = day_number(date) else { continue };
            if prev.is_some_and(|p| n != p + 1) {
                breaks.push((date.clone(), "gap: no record for the previous day".into()));
                cur = 0;
            }
            prev = Some(n);
            match ok(d) {
                Ok(()) => {
                    cur += 1;
                    best = best.max(cur);
                }
                Err(why) => {
                    breaks.push((date.clone(), why));
                    cur = 0;
                }
            }
        }
        Gate { passed: best >= SOAK_DAYS, streak: best, breaks }
    }
}

/// Days since 1970-01-01 for "YYYY-MM-DD" (proleptic Gregorian).
fn day_number(date: &str) -> Option<i64> {
    let mut it = date.split('-');
    let (y, m, d): (i64, i64, i64) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good(s: &mut Soak, date: &str) {
        s.start(date, false);
        s.home_check(date, true);
        for f in ["f1", "f2", "f3"] {
            s.folder_used(date, f);
        }
    }

    #[test]
    fn seven_good_days_pass_both_gates() {
        let mut s = Soak::default();
        for d in 24..=30 {
            good(&mut s, &format!("2026-11-{d}"));
        }
        assert!(s.daily_driver().passed);
        assert!(s.folders().passed);
        assert_eq!(s.daily_driver().streak, 7);
    }

    #[test]
    fn month_boundary_is_consecutive() {
        assert_eq!(day_number("2026-12-01").unwrap() - day_number("2026-11-30").unwrap(), 1);
        assert_eq!(day_number("2027-01-01").unwrap() - day_number("2026-12-31").unwrap(), 1);
    }

    #[test]
    fn fallback_revert_gap_and_few_folders_break_streaks() {
        let mut s = Soak::default();
        for d in 24..=27 {
            good(&mut s, &format!("2026-11-{d}"));
        }
        s.start("2026-11-27", true); // fallback
        good(&mut s, "2026-11-29"); // gap on the 28th
        s.home_check("2026-11-29", false); // reverted
        let g = s.daily_driver();
        assert!(!g.passed);
        assert_eq!(g.streak, 3);
        assert!(g.breaks.iter().any(|(d, w)| d == "2026-11-27" && w.contains("fallback")));
        assert!(g.breaks.iter().any(|(d, w)| d == "2026-11-29" && w.contains("gap")));
        let mut f = Soak::default();
        f.folder_used("2026-11-24", "f1");
        assert_eq!(f.folders().breaks[0].1, "1 folder(s) used");
    }

    #[test]
    fn round_trips_as_toml() {
        let mut s = Soak::default();
        good(&mut s, "2026-11-24");
        s.launched("2026-11-24");
        let text = toml::to_string_pretty(&s).unwrap();
        assert_eq!(toml::from_str::<Soak>(&text).unwrap(), s);
    }
}
