//! Clock format for every time Tang shows (Lowdown v2, 2026-12-11): 12-hour with AM/PM by
//! default ("9:30 AM", a range "9:30 – 9:45 AM" shares one suffix, "11:30 AM – 1:00 PM"
//! when it crosses noon), or 24-hour ("09:30", "09:30 – 09:45") when Settings › Home ›
//! "24-hour time" is on. Instants are local-time seconds (see [`crate::lowdown::Instant`]).

use std::sync::atomic::{AtomicBool, Ordering};

static H24: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Test hook: a per-thread mode, so tests never race on the global.
    static FORCE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Set the app-wide mode (from settings). Off = 12-hour.
pub fn set_24h(on: bool) {
    H24.store(on, Ordering::Relaxed);
}

/// The current mode.
pub fn is_24h() -> bool {
    FORCE.with(|f| f.get()).unwrap_or_else(|| H24.load(Ordering::Relaxed))
}

/// Run `f` with this thread in a given mode (tests).
pub fn with_24h<T>(on: bool, f: impl FnOnce() -> T) -> T {
    let prev = FORCE.with(|c| c.replace(Some(on)));
    let out = f();
    FORCE.with(|c| c.set(prev));
    out
}

fn minute_of_day(secs: i64) -> i64 {
    secs.div_euclid(60).rem_euclid(1440)
}

fn parts(secs: i64) -> (String, &'static str) {
    let m = minute_of_day(secs);
    let (h, mm) = (m / 60, m % 60);
    if is_24h() {
        return (format!("{h:02}:{mm:02}"), "");
    }
    let h12 = match h % 12 { 0 => 12, x => x };
    (format!("{h12}:{mm:02}"), if h < 12 { "AM" } else { "PM" })
}

/// "9:30 AM" / "09:30".
pub fn time(secs: i64) -> String {
    match parts(secs) {
        (t, "") => t,
        (t, s) => format!("{t} {s}"),
    }
}

/// "9:30 – 9:45 AM", "11:30 AM – 1:00 PM" / "09:30 – 09:45".
pub fn range(start: i64, end: i64) -> String {
    let (a, sa) = parts(start);
    let (b, sb) = parts(end);
    match (sa, sb) {
        ("", _) => format!("{a} – {b}"),
        _ if sa == sb => format!("{a} – {b} {sb}"),
        _ => format!("{a} {sa} – {b} {sb}"),
    }
}

/// An hour label: "9 AM", "12 PM" / "09:00". `h` is 0–23.
pub fn hour(h: u8) -> String {
    let h = h % 24;
    if is_24h() {
        return format!("{h:02}:00");
    }
    let h12 = match h % 12 { 0 => 12, x => x };
    format!("{h12} {}", if h < 12 { "AM" } else { "PM" })
}

#[cfg(test)]
mod tests {
    use super::*;
    const D: i64 = 20_000 * 86_400;
    fn at(h: i64, m: i64) -> i64 { D + h * 3600 + m * 60 }

    #[test]
    fn twelve_hour_by_default() {
        with_24h(false, || {
            assert_eq!(time(at(9, 30)), "9:30 AM");
            assert_eq!(time(at(0, 5)), "12:05 AM");
            assert_eq!(time(at(12, 0)), "12:00 PM");
            assert_eq!(range(at(9, 30), at(9, 45)), "9:30 – 9:45 AM");
            assert_eq!(range(at(11, 30), at(13, 0)), "11:30 AM – 1:00 PM");
            assert_eq!(hour(9), "9 AM");
            assert_eq!(hour(21), "9 PM");
            assert_eq!(hour(12), "12 PM");
        });
    }

    #[test]
    fn twenty_four_hour_when_on() {
        with_24h(true, || {
            assert_eq!(time(at(9, 30)), "09:30");
            assert_eq!(range(at(11, 30), at(13, 0)), "11:30 – 13:00");
            assert_eq!(hour(21), "21:00");
        });
    }
}
