//! The Lowdown facts from `LauncherBridge.lowdownFacts()` (tab-separated
//! lines). The parser is platform-free so it runs under `cargo test`.

use std::sync::atomic::{AtomicU8, Ordering};
use tang_core::lowdown::{Battery, Event, Facts, Instant, SelfStatus};

/// Most `event` lines kept (the bridge query asks for ≤ 30 too).
pub const MAX_EVENTS: usize = 30;

/// READ_CALENDAR as of the last `cal` line: 0 unknown, 1 granted, 2 not granted.
static CAL: AtomicU8 = AtomicU8::new(0);

/// Event notes from the last facts read (`note` lines, only sent while "Event notes" is on).
/// In memory only: never written to disk or logged (decision 3).
static NOTES: std::sync::Mutex<Vec<(i64, String)>> = std::sync::Mutex::new(Vec::new());

/// The last facts read's event notes (event id → description's first line).
pub fn notes() -> Vec<(i64, String)> {
    NOTES.lock().map(|n| n.clone()).unwrap_or_default()
}

/// `Some(false)` once a facts read said READ_CALENDAR isn't granted (asked and denied, or revoked).
pub fn calendar_allowed() -> Option<bool> {
    match CAL.load(Ordering::Relaxed) { 1 => Some(true), 2 => Some(false), _ => None }
}

/// Parse the bridge's lines. `now` is turned into local wall-clock seconds
/// (UTC millis / 1000 + zone offset) so the core can format clock times.
/// The `event` column of a Phase 9 ranking line: `rank:<kind>:<score>:<rank>:<compose_us>:<outcome>`
/// (outcome shown / tapped / muted). Counts and kinds only.
pub fn rank_event(kind: &str, score: f64, rank: usize, compose_us: u128, outcome: &str) -> String {
    format!("rank:{kind}:{score:.1}:{rank}:{compose_us}:{outcome}")
}

pub fn parse(s: &str) -> Facts {
    let mut f = Facts { now: Instant { secs: 0 }, date: String::new(), date_short: String::new(), date_long: String::new(), event: None, day: vec![], alarm: None, battery: None, weather: None };
    let mut off = 0i64;
    let local = |ms: i64, off: i64| Instant { secs: ms.div_euclid(1000) + off };
    // `now` comes first; the other lines use its offset.
    for l in s.lines() {
        let p: Vec<&str> = l.split('\t').collect();
        if p[0] == "now" && p.len() >= 3 {
            off = p[2].parse().unwrap_or(0);
            f.now = local(p[1].parse().unwrap_or(0), off);
        }
    }
    let mut notes = Vec::new();
    for l in s.lines() {
        let p: Vec<&str> = l.split('\t').collect();
        if p[0] == "note" && p.len() >= 3 {
            if let Ok(id) = p[1].parse::<i64>() { notes.push((id, p[2].to_string())) }
            continue;
        }
        let n = |i: usize| p.get(i).and_then(|v| v.parse::<i64>().ok());
        match p[0] {
            "date" if p.len() >= 2 => f.date = p[1].to_string(),
            "dshort" if p.len() >= 2 => f.date_short = p[1].to_string(),
            "dlong" if p.len() >= 2 => f.date_long = p[1].to_string(),
            "cal" if p.len() >= 2 => CAL.store(if p[1].trim() == "1" { 1 } else { 2 }, Ordering::Relaxed),
            "bat" => {
                if let (Some(pct), Some(ch)) = (n(1), n(2)) {
                    let full = n(3).filter(|m| *m > 0).map(|m| (m / 60_000) as u32);
                    f.battery = Some(Battery { percent: pct.clamp(0, 100) as u8, charging: ch != 0, full_in_min: full });
                }
            }
            "alarm" if p.len() >= 3 => {
                if let Some(ms) = n(1) {
                    f.alarm = Some((local(ms, off), p[2].to_string()));
                }
            }
            "event" if p.len() >= 5 => {
                if let (Some(id), Some(st)) = (n(1), n(3)) {
                    let loc = p.get(5).map(|s| s.trim()).filter(|s| !s.is_empty()).map(str::to_string);
                    let calendar_id = p.get(6).unwrap_or(&"dev-0");
                    let all_day = p.get(7).map(|s| s.trim() == "1").unwrap_or(false);
                    let end_ms = n(8);
                    let self_status_val = p.get(9).map(|s| s.trim()).unwrap_or("");
                    let self_status = match self_status_val {
                        "1" => Some(SelfStatus::Accepted),
                        "2" => Some(SelfStatus::Declined),
                        "3" => Some(SelfStatus::Tentative),
                        "4" => Some(SelfStatus::Cancelled),
                        _ => None,
                    };
                    let colour = n(6).map(|c| c as u32 & 0xFF_FFFF);
                    // Re-parse: colour moved to field 10 (old was 6)
                    let colour = n(10).map(|c| c as u32 & 0xFF_FFFF).or(colour);
                    let ev = Event {
                        id,
                        title: p[2].to_string(),
                        start: local(st, off),
                        time_range: p[4].to_string(),
                        location: loc,
                        colour,
                        end: end_ms.map(|ms| local(ms, off)),
                        all_day,
                        calendar_id: calendar_id.to_string(),
                        self_status: self_status.unwrap_or(SelfStatus::None),
                    };
                    if f.day.len() < MAX_EVENTS { f.day.push(ev) }
                }
            }
            _ => {}
        }
    }
    if let Ok(mut g) = NOTES.lock() { *g = notes }
    // Repeated `event` lines (today + tomorrow, timed and all-day): sorted, and the first timed,
    // not declined, not ended one is the single next event older callers read.
    f.day.sort_by_key(|e| (e.start.secs, !e.all_day));
    f.event = f.day.iter()
        .find(|e| !e.all_day && !e.self_status.is_rejected() && e.end.is_none_or(|end| end.secs > f.now.secs))
        .cloned();
    f
}

#[cfg(target_os = "android")]
mod jni_calls {
    use crate::refs::{call_bridge, jstring};
    use jni::objects::JValue;

    /// Current facts; `None` on a JNI failure (the lowdown keeps its last state).
    pub fn facts() -> Option<tang_core::lowdown::Facts> {
        call_bridge("lowdownFacts", |env, cls| {
            let v = env
                .call_static_method(cls, jni::jni_str!("lowdownFacts"), jni::jni_sig!("()Ljava/lang/String;"), &[])
                .and_then(|v| v.l())
                .map_err(|e| e.to_string())?;
            Ok(jstring(env, v))
        })
        .map(|s| super::parse(&s))
        .map_err(|e| log::error!("lowdownFacts: {e}"))
        .ok()
    }

    /// One `lowdown-log.csv` line (LowdownLog.java): kind, score, rank, compose µs, outcome.
    /// Never any event or notification text.
    pub fn log_rank(kind: &str, score: f64, rank: usize, compose_us: u128, outcome: &str) {
        let line = super::rank_event(kind, score, rank, compose_us, outcome);
        let _ = call_bridge("lowdownLog", |env, cls| {
            let a = env.new_string(&line).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("lowdownLog"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&a)]).map(|_| ()).map_err(|e| e.to_string())
        });
    }

    /// Event notes opt-in: Java reads DESCRIPTION only while this is on.
    pub fn set_descriptions(on: bool) {
        let _ = call_bridge("lowdownDescriptions", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("lowdownDescriptions"), jni::jni_sig!("(Z)V"), &[JValue::Bool(on)]).map(|_| ()).map_err(|e| e.to_string())
        });
    }

    /// Screen-off reminders: schedule the one alarm at `at_ms` (≤ 0 cancels) with its notification text.
    pub fn reminder(at_ms: i64, text: &str) {
        let _ = call_bridge("lowdownReminder", |env, cls| {
            let a = env.new_string(text).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("lowdownReminder"), jni::jni_sig!("(JLjava/lang/String;)V"), &[JValue::Long(at_ms), JValue::Object(&a)]).map(|_| ()).map_err(|e| e.to_string())
        });
    }

    /// Ask for POST_NOTIFICATIONS (screen-off reminders turned on).
    pub fn ask_notify() {
        let _ = call_bridge("lowdownAskNotify", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("lowdownAskNotify"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
        });
    }

    /// Receivers on while home is visible, off otherwise.
    pub fn watch(on: bool) {
        let _ = call_bridge("lowdownWatch", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("lowdownWatch"), jni::jni_sig!("(Z)V"), &[JValue::Bool(on)]).map(|_| ()).map_err(|e| e.to_string())
        })
        .map_err(|e| log::error!("lowdownWatch: {e}"));
    }

    /// Open-Meteo geocoding body for `city` ("" on failure). Blocking: call
    /// from a background executor.
    pub fn geocode(city: &str) -> String {
        call_bridge("weatherGeocode", |env, cls| {
            let a = env.new_string(city).map_err(|e| e.to_string())?;
            let v = env
                .call_static_method(cls, jni::jni_str!("weatherGeocode"), jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"), &[JValue::Object(&a)])
                .and_then(|v| v.l())
                .map_err(|e| e.to_string())?;
            Ok(jstring(env, v))
        })
        .unwrap_or_else(|e| {
            log::error!("weatherGeocode: {e}");
            String::new()
        })
    }

    /// Schedule (charging + unmetered, every `hours`) and fetch once, or cancel.
    pub fn configure_weather(on: bool, url: &str, hours: u8) {
        let _ = call_bridge("weatherConfigure", |env, cls| {
            let a = env.new_string(url).map_err(|e| e.to_string())?;
            env.call_static_method(
                cls,
                jni::jni_str!("weatherConfigure"),
                jni::jni_sig!("(ZLjava/lang/String;I)V"),
                &[JValue::Bool(on), JValue::Object(&a), JValue::Int(hours as i32)],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        })
        .map_err(|e| log::error!("weatherConfigure: {e}"));
    }

    /// Home is visible and the weather cache is stale: one background fetch on
    /// any network (Java drops it if one is already in flight). No scheduling.
    pub fn weather_fetch_on_view() {
        let _ = call_bridge("weatherFetchOnView", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("weatherFetchOnView"), jni::jni_sig!("()V"), &[])
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .map_err(|e| log::error!("weatherFetchOnView: {e}"));
    }

    pub fn open_weather_app() {
        let _ = call_bridge("openWeatherApp", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("openWeatherApp"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
        })
        .map_err(|e| log::error!("openWeatherApp: {e}"));
    }

    /// Ask for READ_CALENDAR once (no-op if granted or already asked).
    pub fn request_calendar() {
        let _ = call_bridge("requestCalendar", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("requestCalendar"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
        })
        .map_err(|e| log::error!("requestCalendar: {e}"));
    }

    /// 0 calendar, 1 event `id`, 2 battery, 3 alarms.
    pub fn open(kind: i32, id: i64) {
        let _ = call_bridge("lowdownOpen", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("lowdownOpen"), jni::jni_sig!("(IJ)V"), &[JValue::Int(kind), JValue::Long(id)])
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .map_err(|e| log::error!("lowdownOpen: {e}"));
    }
}
#[cfg(target_os = "android")]
pub use jni_calls::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_lines() {
        // 2026-11-23 12:35 UTC, zone +1 h.
        let now = 1_795_437_300_000i64;
        let s = format!(
            "now\t{now}\t3600\ndate\tMon, Nov 23\nbat\t64\t1\t9300000\nalarm\t{}\t07:00\nevent\t7\tStandup\t{}\t13:00 – 13:30\tRoom 3\n",
            now + 3_600_000,
            now + 25 * 60_000
        );
        let f = parse(&s);
        assert_eq!(f.date, "Mon, Nov 23");
        assert_eq!(f.battery, Some(Battery { percent: 64, charging: true, full_in_min: Some(155) }));
        assert_eq!(f.now.minutes_until(f.event.as_ref().unwrap().start), 25);
        assert_eq!(f.event.unwrap().location.as_deref(), Some("Room 3"));
        assert_eq!(tang_core::lowdown::hhmm(f.now), "1:35 PM");
    }

    #[test]
    fn takes_repeated_events_all_day_and_status() {
        let now = 1_795_437_300_000i64;
        let s = format!(
            "now\t{now}\t0\ncal\t1\n\
             event\t9\tLater\t{}\t15:00 – 16:00\t\tdev-2\t0\t{}\t1\t255\n\
             event\t8\tSkipped\t{}\t13:00 – 14:00\t\tdev-1\t0\t{}\t2\n\
             event\t7\tBirthday\t{}\tAll day\t\tdev-1\t1\t{}\t0\n",
            now + 7_200_000, now + 10_800_000,
            now + 1_800_000, now + 5_400_000,
            now - 3_600_000, now + 82_800_000,
        );
        let f = parse(&s);
        assert_eq!(f.day.iter().map(|e| e.id).collect::<Vec<_>>(), vec![7, 8, 9]);
        assert!(f.day[0].all_day);
        assert_eq!(f.day[1].self_status, SelfStatus::Declined);
        assert_eq!(f.event.as_ref().map(|e| e.id), Some(9), "declined and all-day skipped");
        assert_eq!(f.day[2].colour, Some(255));
        assert_eq!(f.day[2].calendar_id, "dev-2");
        assert_eq!(calendar_allowed(), Some(true));
        let many: String = (0..40).map(|i| format!("event\t{i}\tE\t{}\tx\t\n", now + i * 60_000)).collect();
        assert_eq!(parse(&format!("now\t{now}\t0\n{many}")).day.len(), MAX_EVENTS);
        parse("now\t0\t0\ncal\t0\n");
        assert_eq!(calendar_allowed(), Some(false));
    }

    #[test]
    fn note_lines_stay_in_memory() {
        parse("now\t0\t0\nevent\t5\tStandup\t60000\t00:01 – 00:30\t\nnote\t5\tGrab the deck\n");
        assert_eq!(notes(), vec![(5, "Grab the deck".to_string())]);
        parse("now\t0\t0\n");
        assert!(notes().is_empty(), "a read without notes clears them");
    }

    #[test]
    fn tolerates_missing_and_bad_lines() {
        let f = parse("now\t0\t0\nbat\tx\nevent\t1\tNo loc\t60000\t00:01 – 00:30\t\n");
        assert!(f.battery.is_none());
        assert_eq!(f.event.unwrap().location, None);
    }
}

/// Desktop: the clock and a fixed battery; no weather, alarms or calendar.
#[cfg(not(target_os = "android"))]
mod desktop {
    pub fn facts() -> Option<tang_core::lowdown::Facts> {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let s = std::fs::read_to_string(crate::host::data_dir().join("lowdown.txt")).unwrap_or_default();
        let mut lines = format!("now\t{ms}\t0\n");
        lines.push_str(&s);
        Some(super::parse(&lines))
    }
    pub fn watch(_on: bool) {}
    pub fn set_descriptions(on: bool) { crate::host::record(format!("lowdown descriptions {on}")); }
    pub fn reminder(at_ms: i64, _text: &str) { crate::host::record(format!("lowdown reminder {}", if at_ms > 0 { "scheduled" } else { "cancelled" })); }
    pub fn ask_notify() { crate::host::record("request notification permission"); }
    pub fn log_rank(kind: &str, score: f64, rank: usize, compose_us: u128, outcome: &str) {
        crate::host::record(super::rank_event(kind, score, rank, compose_us, outcome));
    }
    pub fn geocode(_city: &str) -> String { String::new() }
    pub fn configure_weather(_on: bool, _url: &str, _hours: u8) {}
    pub fn weather_fetch_on_view() {}
    pub fn open_weather_app() { crate::host::record("open weather app"); }
    pub fn request_calendar() { crate::host::record("request calendar permission"); }
    pub fn open(kind: i32, id: i64) { crate::host::record(format!("lowdown open {kind} {id}")); }
}
#[cfg(not(target_os = "android"))]
pub use desktop::*;
