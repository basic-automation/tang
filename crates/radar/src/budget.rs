//! Monthly request budgets for metered keys (Rainbow, WeatherAPI). Neither API says
//! what plan a key is on, so the user enters the limit; the engine counts every
//! request, paces the month (about a day's share ahead at most), and stops on the
//! service's own "out of quota" answer (HTTP 429 / 403).

use std::sync::Mutex;

/// Saved between runs (the app keeps it in state.toml).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Billing period the count is for: yyyymm of the day it started.
    pub month: u32,
    pub used: u32,
    /// Epoch seconds: no requests before this (the service said stop).
    pub blocked_until: i64,
}

pub struct Budget {
    /// Requests per month; 0 = no limit (still counted).
    pub limit: u32,
    /// Day of the month the plan resets (1–31; 0 = the 1st). Past the month's end
    /// it falls on the last day.
    pub reset_day: u8,
    u: Mutex<Usage>,
}

impl Budget {
    pub fn new(limit: u32, usage: Usage) -> Self { Self::with_reset(limit, 0, usage) }
    pub fn with_reset(limit: u32, reset_day: u8, usage: Usage) -> Self { Self { limit, reset_day, u: Mutex::new(usage) } }

    pub fn usage(&self, now: i64) -> Usage { let mut u = self.u.lock().unwrap(); roll(&mut u, now, self.reset_day); *u }

    /// May one more request go out now? Spread over the month: by any moment at most
    /// the elapsed share of the limit plus one day's worth.
    pub fn allow(&self, now: i64) -> bool {
        let mut u = self.u.lock().unwrap();
        roll(&mut u, now, self.reset_day);
        if u.blocked_until > now { return false }
        if self.limit == 0 { return true }
        let (a, b) = period_bounds(now, self.reset_day);
        let frac = (now - a) as f64 / (b - a) as f64;
        let paced = (self.limit as f64 * frac + self.limit as f64 / 30.0).min(self.limit as f64);
        (u.used as f64) < paced
    }

    pub fn spend(&self, now: i64) { let mut u = self.u.lock().unwrap(); roll(&mut u, now, self.reset_day); u.used += 1 }

    /// The service refused: 429 (rate) waits an hour, 403 (quota or key) six; with
    /// a reset day set, 403 means the plan is used up and waits for the reset day.
    /// The service may reset late in its own time zone, so through the reset day and
    /// the day after a refusal only waits an hour.
    pub fn refused(&self, now: i64, err: &str) {
        let until = if err.contains("HTTP 429") { now + 3600 }
            else if err.contains("HTTP 403") {
                if self.reset_day == 0 { now + 6 * 3600 } else {
                    let (start, end) = period_bounds(now, self.reset_day);
                    if now < start + 2 * 86_400 { now + 3600 } else { end }
                }
            }
            else { return };
        let mut u = self.u.lock().unwrap();
        u.blocked_until = u.blocked_until.max(until);
    }
}

fn roll(u: &mut Usage, now: i64, rd: u8) {
    let m = period(now, rd);
    if u.month != m { *u = Usage { month: m, used: 0, blocked_until: u.blocked_until } }
}

/// The billing period `now` is in, as yyyymm of its first day.
pub fn period(now: i64, reset_day: u8) -> u32 { yyyymm(period_bounds(now, reset_day).0) }

fn month_len(y: i64, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}

/// Start and end (epoch s, UTC) of the billing period holding `now`, from the
/// reset day of one month to the reset day of the next.
fn period_bounds(now: i64, reset_day: u8) -> (i64, i64) {
    let rd = u32::from(reset_day.max(1));
    let at = |y: i64, m: u32| days_from_civil(y, m, rd.min(month_len(y, m))) * 86_400;
    let next = |y: i64, m: u32| if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let prev = |y: i64, m: u32| if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    let (y, m, _) = civil(now.div_euclid(86_400));
    let (sy, sm) = if now >= at(y, m) { (y, m) } else { prev(y, m) };
    let (ny, nm) = next(sy, sm);
    (at(sy, sm), at(ny, nm))
}

/// Days since 1970-01-01 → (year, month 1–12, day). Howard Hinnant's civil_from_days.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn yyyymm(now: i64) -> u32 { let (y, m, _) = civil(now.div_euclid(86_400)); y as u32 * 100 + m }

#[cfg(test)]
fn month_bounds(now: i64) -> (i64, i64) { period_bounds(now, 0) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months() {
        assert_eq!(yyyymm(0), 197001);
        let dec6 = days_from_civil(2026, 12, 6) * 86_400;
        assert_eq!(yyyymm(dec6), 202612);
        let (a, b) = month_bounds(dec6);
        assert_eq!((b - a) / 86_400, 31);
        assert_eq!(yyyymm(b), 202701);
    }

    #[test]
    fn paces_the_month_and_resets() {
        let start = days_from_civil(2026, 12, 1) * 86_400;
        let b = Budget::new(310, Usage::default());
        // Day one: about a day's share (310 / 30 ≈ 10) is allowed.
        let mut n = 0;
        while b.allow(start + 60) { b.spend(start + 60); n += 1 }
        assert!((10..=11).contains(&n), "{n}");
        // Halfway through, about half plus a day.
        let mid = start + 15 * 86_400 + 43_200;
        while b.allow(mid) { b.spend(mid); n += 1 }
        assert!((165..=167).contains(&n), "{n}");
        // Next month starts from zero.
        let next = days_from_civil(2027, 1, 1) * 86_400 + 60;
        assert!(b.allow(next));
        assert_eq!(b.usage(next).used, 0);
    }

    #[test]
    fn reset_day_periods() {
        let d = |y, m, dd| days_from_civil(y, m, dd) * 86_400;
        // Resets on the 5th: Dec 6 is in Dec 5 – Jan 5; Dec 4 in Nov 5 – Dec 5.
        assert_eq!(period_bounds(d(2026, 12, 6), 5), (d(2026, 12, 5), d(2027, 1, 5)));
        assert_eq!(period_bounds(d(2026, 12, 4), 5), (d(2026, 11, 5), d(2026, 12, 5)));
        assert_eq!(period(d(2026, 12, 4), 5), 202611);
        // The 31st falls on February's last day.
        assert_eq!(period_bounds(d(2027, 3, 1), 31), (d(2027, 2, 28), d(2027, 3, 31)));
        // Used up (403) with a reset day: paused until the reset, then counted from 0.
        let b = Budget::with_reset(100, 5, Usage { month: 202612, used: 7, blocked_until: 0 });
        b.refused(d(2026, 12, 20), "HTTP 403");
        assert!(!b.allow(d(2027, 1, 5) - 1));
        assert!(b.allow(d(2027, 1, 5) + 60));
        assert_eq!(b.usage(d(2027, 1, 5) + 60).used, 0);
        // Refused again on the 5th or 6th (the service resets late): retry hourly.
        b.refused(d(2027, 1, 6) + 80_000, "HTTP 403");
        assert!(b.allow(d(2027, 1, 6) + 80_000 + 3600));
        // From the 7th on, used up means the next reset.
        b.refused(d(2027, 1, 7) + 60, "HTTP 403");
        assert!(!b.allow(d(2027, 2, 5) - 1));
    }

    #[test]
    fn stops_when_refused_and_never_past_the_limit() {
        let b = Budget::new(0, Usage::default());
        b.refused(1000, "HTTP 429");
        assert!(!b.allow(1000 + 3599));
        assert!(b.allow(1000 + 3600));
        b.refused(1000, "HTTP 500");
        assert!(b.allow(5000));
        let end = days_from_civil(2026, 12, 31) * 86_400 + 80_000;
        let c = Budget::new(5, Usage { month: 202612, used: 5, blocked_until: 0 });
        assert!(!c.allow(end));
    }
}
