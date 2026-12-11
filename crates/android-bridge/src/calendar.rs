//! Calendars (docs/design/calendars.md): device calendar list, Keystore-boxed
//! ICS links, fetch status, java.time zones, and the merged ICS day. Parsers
//! and the merge cache are platform-free so they run under `cargo test`.

use tang_core::calendar::zones::{HostTable, Zones};
use tang_core::calendar::{self as cal, merge::norm_title, CalendarPrefs, Merged, SourceKind};
use tang_core::lowdown::Event;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceCal { pub id: i64, pub name: String, pub account: String, pub colour: u32, pub account_type: String }

pub fn parse_list(s: &str) -> Vec<DeviceCal> {
    s.lines().filter_map(|l| {
        let p: Vec<&str> = l.split('\t').collect();
        Some(DeviceCal { id: p.first()?.parse().ok()?, name: p.get(1)?.to_string(), account: p.get(2).unwrap_or(&"").to_string(), colour: p.get(3).and_then(|c| c.parse::<i64>().ok()).unwrap_or(0) as u32 & 0xFF_FFFF, account_type: p.get(4).unwrap_or(&"").to_string() })
    }).collect()
}

/// id → (status, fetched_at_s). Status "" = never fetched, "ok", or the error.
pub fn parse_status(s: &str) -> HashMap<String, (String, i64)> {
    s.lines().filter_map(|l| {
        let p: Vec<&str> = l.split('\t').collect();
        Some((p.first()?.to_string(), (p.get(1).unwrap_or(&"").to_string(), p.get(2).and_then(|x| x.parse().ok()).unwrap_or(0))))
    }).collect()
}

pub fn parse_zone(s: &str) -> HostTable {
    s.lines().filter_map(|l| { let (a, b) = l.split_once('\t')?; Some((a.parse().ok()?, b.parse().ok()?)) }).collect()
}

/// The lowdown's one event (pre-Phase 9): the device event and the soonest ICS
/// event; the same event in both → the device copy (its tap opens the event).
pub fn pick_next(device: Option<Event>, ics: Option<Event>) -> Option<Event> {
    match (device, ics) {
        (Some(d), Some(i)) => {
            let same = norm_title(&d.title) == norm_title(&i.title) && (d.start.secs - i.start.secs).abs() <= cal::merge::DEDUP_SLACK_S;
            if same || d.start.secs <= i.start.secs { Some(d) } else { Some(i) }
        }
        (d, i) => d.or(i),
    }
}

pub fn dir(files: &Path) -> PathBuf { files.join("calendars") }
pub fn prefs_path(files: &Path) -> PathBuf { files.join("calendars.toml") }

/// Window the day view and lowdown read: yesterday … +8 days.
pub fn window(now_utc: i64) -> (i64, i64) { (now_utc - cal::time::DAY, now_utc + 8 * cal::time::DAY) }

#[derive(Default)]
struct Cache { key: Vec<(String, bool, u64)>, day: i64, merged: Vec<Merged>, counts: HashMap<String, (usize, Option<String>)> }

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// Merged ICS instances (enabled links only), cached until a file, toggle or
/// the day changes. `zone(tzid, from, to)` supplies host transitions;
/// `local` is the phone's zone table. Also returns per-link (count, feed name).
pub fn ics_day(files: &Path, prefs: &CalendarPrefs, now_utc: i64, local: HostTable, zone: impl Fn(&str, i64, i64) -> String) -> (Vec<Merged>, HashMap<String, (usize, Option<String>)>) {
    let d = dir(files);
    let key: Vec<(String, bool, u64)> = prefs.cached().map(|s| {
        let m = std::fs::metadata(d.join(format!("{}.ics", s.id))).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |x| x.as_millis() as u64);
        (s.id.clone(), s.enabled, m)
    }).collect();
    let day = now_utc.div_euclid(3600); // hourly: drops ended events, cheap
    let mut g = CACHE.lock().unwrap();
    if let Some(c) = g.as_ref() { if c.key == key && c.day == day { return (c.merged.clone(), c.counts.clone()) } }
    let (from, to) = window(now_utc);
    let mut zones = Zones { local, ..Default::default() };
    let mut per = vec![];
    let mut counts = HashMap::new();
    for s in prefs.cached() {
        let Ok(text) = std::fs::read_to_string(d.join(format!("{}.ics", s.id))) else { continue };
        let parsed = cal::ics::parse(&text);
        for id in zones.missing(parsed.tzids.iter().filter(|t| !parsed.zones.contains_key(*t))) {
            let t = parse_zone(&zone(tang_core::calendar::zones::windows_alias(&id).unwrap_or(&id), from - cal::time::DAY, to + cal::time::DAY));
            if !t.is_empty() { zones.host.insert(id, t); }
        }
        let occ = cal::ics::expand(&parsed, &zones, from, to, 500);
        counts.insert(s.id.clone(), (occ.iter().filter(|o| o.end_utc > now_utc).count(), parsed.name.clone()));
        per.push((s.id.clone(), occ.into_iter().map(|o| cal::Instance { source: s.id.clone(), uid: o.uid, title: o.title, location: o.location, start_utc: o.start_utc, end_utc: o.end_utc, all_day: o.all_day, event_id: None }).collect()));
    }
    let merged = cal::merge(&prefs.sources, per);
    *g = Some(Cache { key, day, merged: merged.clone(), counts: counts.clone() });
    (merged, counts)
}

static LATEST: Mutex<Option<Vec<Merged>>> = Mutex::new(None);

/// Last merged ICS day computed in the background (empty before the first pass).
pub fn latest() -> Vec<Merged> { LATEST.lock().unwrap().clone().unwrap_or_default() }

/// Store a new result; true when it differs from the last one.
pub fn set_latest(m: Vec<Merged>) -> bool {
    let mut g = LATEST.lock().unwrap();
    if g.as_ref() == Some(&m) { return false }
    *g = Some(m);
    true
}

/// Is a stale-link fetch due? `status` from the bridge, `refresh_h` from prefs.
pub fn fetch_due(prefs: &CalendarPrefs, status: &HashMap<String, (String, i64)>, now_utc: i64) -> bool {
    let h = prefs.refresh_h.max(1) as i64 * 3600;
    prefs.links().filter(|s| s.enabled).any(|s| status.get(&s.id).map_or(true, |(_, at)| now_utc - at >= h))
}

/// Device calendar ids that are switched off (passed to lowdownFacts).
pub fn hidden_csv(prefs: &CalendarPrefs) -> String {
    prefs.hidden_device_ids().iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

/// Reconcile prefs with the phone's list (keeps toggles).
pub fn sync_device(prefs: &mut CalendarPrefs, list: &[DeviceCal]) {
    let v: Vec<(i64, String, String, u32)> = list.iter().map(|d| (d.id, d.name.clone(), d.account.clone(), d.colour)).collect();
    prefs.sync_device(&v);
}

/// Adopt a waiting import (picker or "Open with Tang") into the prefs file.
/// None when nothing waits; else the new id and event count, or a reason.
pub fn adopt_import(files: &Path) -> Option<(CalendarPrefs, Result<(String, usize), &'static str>)> {
    let d = dir(files);
    if !d.join(cal::INBOX).is_file() { return None }
    let name = std::fs::read_to_string(d.join(cal::INBOX_NAME)).unwrap_or_default();
    let mut prefs = CalendarPrefs::load(&prefs_path(files));
    let r = prefs.adopt_inbox(&d, &name)?;
    if r.is_ok() { let _ = prefs.save(&prefs_path(files)); }
    Some((prefs, r))
}

pub fn is_device(s: &cal::Source) -> bool { matches!(s.kind, SourceKind::Device { .. }) }

#[cfg(target_os = "android")]
mod jni_calls {
    use crate::refs::{call_bridge, jstring};
    use jni::objects::JValue;

    macro_rules! s0 {
        ($name:literal) => {
            call_bridge($name, |env, cls| {
                let v = env.call_static_method(cls, jni::jni_str!($name), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
                Ok(jstring(env, v))
            }).unwrap_or_else(|e| { log::error!("{}: {e}", $name); String::new() })
        };
    }

    pub fn granted() -> bool {
        call_bridge("hasCalendar", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("hasCalendar"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
        }).unwrap_or(false)
    }

    pub fn list() -> Vec<super::DeviceCal> { super::parse_list(&s0!("calList")) }
    pub fn status() -> std::collections::HashMap<String, (String, i64)> { super::parse_status(&s0!("calStatus")) }

    pub fn set_hidden(csv: &str) {
        let _ = call_bridge("calSetHidden", |env, cls| {
            let a = env.new_string(csv).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("calSetHidden"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&a)]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("calSetHidden: {e}"));
    }

    pub fn request_permission() {
        let _ = call_bridge("calRequestPermission", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("calRequestPermission"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("calRequestPermission: {e}"));
    }

    /// "Import a file": the system picker; the copy lands in the import inbox.
    pub fn import_pick() -> bool {
        call_bridge("calImportPick", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("calImportPick"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("calImportPick: {e}")).unwrap_or(false)
    }

    /// Seal a link in the Keystore box. Blocking.
    pub fn put(id: &str, url: &str) -> bool {
        call_bridge("calPut", |env, cls| {
            let a = env.new_string(id).map_err(|e| e.to_string())?;
            let b = env.new_string(url).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("calPut"), jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Z"), &[JValue::Object(&a), JValue::Object(&b)]).and_then(|v| v.z()).map_err(|e| e.to_string())
        }).unwrap_or(false)
    }

    pub fn remove(id: &str) {
        let _ = call_bridge("calRemove", |env, cls| {
            let a = env.new_string(id).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("calRemove"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&a)]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("calRemove: {e}"));
    }

    /// Blocking fetch ("" = every link): -1 failed, 0 unchanged, 1 new.
    pub fn fetch_now(id: &str) -> i32 {
        call_bridge("calFetchNow", |env, cls| {
            let a = env.new_string(id).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("calFetchNow"), jni::jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&a)]).and_then(|v| v.i()).map_err(|e| e.to_string())
        }).unwrap_or(-1)
    }

    pub fn fetch_on_view() {
        let _ = call_bridge("calFetchOnView", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("calFetchOnView"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("calFetchOnView: {e}"));
    }

    /// Schedule (or cancel when no links) the CalendarJob.
    pub fn configure(hours: u8) {
        let _ = call_bridge("calConfigure", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("calConfigure"), jni::jni_sig!("(I)V"), &[JValue::Int(hours as i32)]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("calConfigure: {e}"));
    }

    pub fn zone(tzid: &str, from: i64, to: i64) -> String {
        call_bridge("calZone", |env, cls| {
            let a = env.new_string(tzid).map_err(|e| e.to_string())?;
            let v = env.call_static_method(cls, jni::jni_str!("calZone"), jni::jni_sig!("(Ljava/lang/String;JJ)Ljava/lang/String;"), &[JValue::Object(&a), JValue::Long(from), JValue::Long(to)]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
            Ok(jstring(env, v))
        }).unwrap_or_default()
    }

    /// Background pass: hidden ids → Java, stale links → fetch-on-view, ICS
    /// parse/merge → `latest()`; a changed result re-runs the lowdown.
    pub fn refresh_async(files: std::path::PathBuf) {
        static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if BUSY.swap(true, std::sync::atomic::Ordering::AcqRel) { return }
        std::thread::Builder::new().name("calendar".into()).spawn(move || {
            let prefs = tang_core::calendar::CalendarPrefs::load(&super::prefs_path(&files));
            set_hidden(&super::hidden_csv(&prefs));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            if prefs.links().next().is_some() && super::fetch_due(&prefs, &status(), now) { fetch_on_view() }
            let (from, to) = super::window(now);
            let (m, _) = super::ics_day(&files, &prefs, now, local(from - 86_400, to + 86_400), zone);
            if super::set_latest(m) { crate::events::send(crate::events::BridgeEvent::LowdownChanged) }
            BUSY.store(false, std::sync::atomic::Ordering::Release);
        }).ok();
    }

    /// Phone's zone table for the window.
    pub fn local(from: i64, to: i64) -> tang_core::calendar::zones::HostTable {
        let id = s0!("calLocalZone");
        super::parse_zone(&zone(&id, from, to))
    }
}
#[cfg(target_os = "android")]
pub use jni_calls::*;

#[cfg(test)]
mod tests {
    use super::*;
    use tang_core::calendar::{Provider, Source};
    use tang_core::lowdown::{Instant, SelfStatus};

    #[test]
    fn parses_bridge_lines() {
        let l = parse_list("3\tWork\tme@x.com\t16711680\tcom.google\nbad\n9\tDAVx\tnc\t-1\tbitfire.at.davdroid\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].colour, 0xFF0000);
        assert_eq!(l[1].colour, 0xFFFFFF);
        let s = parse_status("ics-1\tok\t1700000000\nics-2\tHTTP 404\t0\n");
        assert_eq!(s["ics-2"].0, "HTTP 404");
        assert_eq!(parse_zone("0\t3600\n100\t7200\nx\n"), vec![(0, 3600), (100, 7200)]);
    }

    fn ev(t: &str, s: i64, id: i64) -> Event { Event { title: t.into(), start: Instant { secs: s }, time_range: String::new(), location: None, id, colour: None, end: None, all_day: false, calendar_id: "dev-0".into(), self_status: SelfStatus::None } }

    #[test]
    fn fetch_due_by_age() {
        let mut p = CalendarPrefs::default();
        p.sources.push(Source { id: "ics-1".into(), name: "x".into(), colour: 0, enabled: true, kind: SourceKind::Ics { provider: Provider::Other } });
        let mut st = HashMap::new();
        assert!(fetch_due(&p, &st, 10_000), "never fetched");
        st.insert("ics-1".to_string(), ("ok".to_string(), 10_000));
        assert!(!fetch_due(&p, &st, 10_000 + 3600));
        assert!(fetch_due(&p, &st, 10_000 + 6 * 3600));
        p.sources[0].enabled = false;
        assert!(!fetch_due(&p, &st, 10_000 + 6 * 3600));
    }

    #[test]
    fn pick_next_dedups_and_takes_earlier() {
        assert_eq!(pick_next(Some(ev("Standup", 1000, 5)), Some(ev("standup", 1100, -1))).unwrap().id, 5);
        assert_eq!(pick_next(Some(ev("Lunch", 5000, 5)), Some(ev("Standup", 1000, -1))).unwrap().id, -1);
        assert_eq!(pick_next(None, Some(ev("Standup", 1000, -1))).unwrap().id, -1);
    }

    #[test]
    fn ics_day_reads_enabled_links_and_caches() {
        let tmp = std::env::temp_dir().join(format!("tang-cal-{}", std::process::id()));
        std::fs::create_dir_all(dir(&tmp)).unwrap();
        let now = tang_core::calendar::time::days_from_civil(2026, 12, 1) * 86_400 + 8 * 3600;
        std::fs::write(dir(&tmp).join("ics-1.ics"), "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Proton\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Standup\r\nDTSTART;TZID=Eastern Standard Time:20261201T090000\r\nDURATION:PT15M\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n").unwrap();
        std::fs::write(dir(&tmp).join("ics-2.ics"), "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Hidden\r\nDTSTART:20261201T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n").unwrap();
        let mut p = CalendarPrefs::default();
        for (id, on) in [("ics-1", true), ("ics-2", false)] {
            p.sources.push(Source { id: id.into(), name: id.into(), colour: 1, enabled: on, kind: SourceKind::Ics { provider: Provider::Proton } });
        }
        let asked = std::cell::Cell::new(0);
        let zone = |id: &str, _f: i64, _t: i64| { asked.set(asked.get() + 1); assert_eq!(id, "America/New_York"); "0\t-18000\n".to_string() };
        let (m, counts) = ics_day(&tmp, &p, now, vec![], zone);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].event.start_utc, now + 6 * 3600);
        assert_eq!(counts["ics-1"], (1, Some("Proton".into())));
        let (m2, _) = ics_day(&tmp, &p, now + 60, vec![], |_: &str, _, _| panic!("cached"));
        assert_eq!(m2, m);
        assert_eq!(asked.get(), 1);
        std::fs::remove_dir_all(&tmp).ok();
    }
}

/// Desktop: no device calendars; ICS links in `files/calendars` still merge (UTC).
#[cfg(not(target_os = "android"))]
mod desktop {
    pub fn granted() -> bool { false }
    pub fn list() -> Vec<super::DeviceCal> { vec![] }
    pub fn status() -> std::collections::HashMap<String, (String, i64)> { Default::default() }
    pub fn set_hidden(_csv: &str) {}
    pub fn request_permission() { crate::host::record("calendar permission"); }
    /// Desktop: no picker; drop a file at `calendars/inbox.ics` (scripts do).
    pub fn import_pick() -> bool { crate::host::record("calendar import pick"); false }
    pub fn put(_id: &str, _url: &str) -> bool { true }
    pub fn remove(_id: &str) {}
    pub fn fetch_now(_id: &str) -> i32 { 0 }
    pub fn fetch_on_view() {}
    pub fn configure(_hours: u8) {}
    pub fn zone(_tzid: &str, _from: i64, _to: i64) -> String { String::new() }
    pub fn refresh_async(files: std::path::PathBuf) {
        std::thread::Builder::new().name("calendar".into()).spawn(move || {
            let prefs = tang_core::calendar::CalendarPrefs::load(&super::prefs_path(&files));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            let (from, to) = super::window(now);
            let (m, _) = super::ics_day(&files, &prefs, now, local(from, to), zone);
            if super::set_latest(m) { crate::events::send(crate::events::BridgeEvent::LowdownChanged) }
        }).ok();
    }
    pub fn local(_from: i64, _to: i64) -> tang_core::calendar::zones::HostTable {
        super::parse_zone("")
    }
}
#[cfg(not(target_os = "android"))]
pub use desktop::*;
