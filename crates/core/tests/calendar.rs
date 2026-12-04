//! ICS parsing, recurrence, time zones, merge/dedup (docs/design/calendars.md).
use tang_core::calendar::ics::{self, When};
use tang_core::calendar::time::*;
use tang_core::calendar::zones::Zones;
use tang_core::calendar::*;

fn utc(y: i32, m: u32, d: u32, h: i64, mi: i64) -> i64 { days_from_civil(y, m, d) * DAY + h * 3600 + mi * 60 }

fn wrap(body: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Test gang\r\n{body}END:VCALENDAR\r\n")
}

const BERLIN: &str = "BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:DAYLIGHT\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nDTSTART:19700329T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";

fn all(text: &str) -> Vec<ics::Occurrence> {
    ics::expand(&ics::parse(text), &Zones::default(), utc(2026, 1, 1, 0, 0), utc(2028, 1, 1, 0, 0), 500)
}

#[test]
fn civil_round_trip_and_weekday() {
    for d in [-1000i64, 0, 59, 10_000, 20_785] {
        let (y, m, dd) = civil_from_days(d);
        assert_eq!(days_from_civil(y, m, dd), d);
    }
    assert_eq!(weekday(days_from_civil(2026, 11, 28)), 5); // Saturday
    assert_eq!(nth_weekday(2026, 3, 6, -1), Some(29)); // last Sunday of March 2026
    assert_eq!(nth_weekday(2026, 2, 0, 5), None);
}

#[test]
fn parses_folded_escaped_utc_event() {
    let t = wrap("BEGIN:VEVENT\r\nUID:a@x\r\nSUMMARY:Stand\r\n up\\, then lunch\\nok\r\nLOCATION:Room 1\\; B\r\nDTSTART:20261130T090000Z\r\nDTEND:20261130T093000Z\r\nEND:VEVENT\r\n");
    let cal = ics::parse(&t);
    assert_eq!(cal.name.as_deref(), Some("Test gang"));
    let o = all(&t);
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].title, "Standup, then lunch\nok");
    assert_eq!(o[0].location.as_deref(), Some("Room 1; B"));
    assert_eq!(o[0].start_utc, utc(2026, 11, 30, 9, 0));
    assert_eq!(o[0].end_utc, utc(2026, 11, 30, 9, 30));
}

#[test]
fn all_day_and_duration() {
    let o = all(&wrap("BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Mom's birthday\r\nDTSTART;VALUE=DATE:20261205\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Run\r\nDTSTART:20261201T070000Z\r\nDURATION:PT1H15M\r\nEND:VEVENT\r\n"));
    assert_eq!(o.len(), 2);
    assert!(o[1].all_day);
    assert_eq!(o[1].end_utc - o[1].start_utc, DAY);
    assert_eq!(o[0].end_utc - o[0].start_utc, 75 * 60);
    assert_eq!(ics::parse_duration("-P1W2DT3H"), Some(-(9 * DAY + 3 * 3600)));
}

#[test]
fn vtimezone_handles_dst_both_sides() {
    let t = wrap(&format!("{BERLIN}BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Winter\r\nDTSTART;TZID=Europe/Berlin:20261210T090000\r\nDTEND;TZID=Europe/Berlin:20261210T100000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nSUMMARY:Summer\r\nDTSTART;TZID=Europe/Berlin:20270710T090000\r\nDTEND;TZID=Europe/Berlin:20270710T100000\r\nEND:VEVENT\r\n"));
    let o = all(&t);
    assert_eq!(o[0].start_utc, utc(2026, 12, 10, 8, 0));
    assert_eq!(o[1].start_utc, utc(2027, 7, 10, 7, 0));
    assert!(o.iter().all(|x| x.zone_known));
}

#[test]
fn weekly_series_keeps_wall_time_across_dst() {
    // 09:00 Berlin every Monday from 2027-03-15, 4 times: crosses 2027-03-28.
    let t = wrap(&format!("{BERLIN}BEGIN:VEVENT\r\nUID:r\r\nSUMMARY:Sync\r\nDTSTART;TZID=Europe/Berlin:20270315T090000\r\nDTEND;TZID=Europe/Berlin:20270315T093000\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\nEND:VEVENT\r\n"));
    let o = all(&t);
    let starts: Vec<i64> = o.iter().map(|x| x.start_utc).collect();
    assert_eq!(starts, vec![utc(2027, 3, 15, 8, 0), utc(2027, 3, 22, 8, 0), utc(2027, 3, 29, 7, 0), utc(2027, 4, 5, 7, 0)]);
}

#[test]
fn host_table_and_windows_alias() {
    // New York: -5 h until 2026-03-08 07:00Z, then -4 h.
    let mut z = Zones::default();
    z.host.insert("America/New_York".into(), vec![(0, -5 * 3600), (utc(2026, 3, 8, 7, 0), -4 * 3600), (utc(2026, 11, 1, 6, 0), -5 * 3600)]);
    let t = wrap("BEGIN:VEVENT\r\nUID:ny\r\nSUMMARY:Call\r\nDTSTART;TZID=Eastern Standard Time:20260710T090000\r\nDTEND;TZID=Eastern Standard Time:20260710T100000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:mars\r\nSUMMARY:Odd zone\r\nDTSTART;TZID=Mars/Olympus:20260711T090000\r\nEND:VEVENT\r\n");
    let cal = ics::parse(&t);
    assert_eq!(z.missing(cal.tzids.iter()), vec!["Eastern Standard Time".to_string(), "Mars/Olympus".to_string()]);
    let o = ics::expand(&cal, &z, utc(2026, 1, 1, 0, 0), utc(2027, 1, 1, 0, 0), 50);
    assert_eq!(o[0].start_utc, utc(2026, 7, 10, 13, 0));
    assert!(o[0].zone_known);
    assert!(!o[1].zone_known, "unknown zone is flagged, assumed UTC");
}

#[test]
fn floating_uses_phone_zone() {
    let mut z = Zones::default();
    z.local = vec![(0, 3600)];
    let cal = ics::parse(&wrap("BEGIN:VEVENT\r\nUID:f\r\nSUMMARY:Float\r\nDTSTART:20261201T120000\r\nEND:VEVENT\r\n"));
    let o = ics::expand(&cal, &z, 0, utc(2030, 1, 1, 0, 0), 5);
    assert_eq!(o[0].start_utc, utc(2026, 12, 1, 11, 0));
}

#[test]
fn monthly_last_friday_until_and_exdate() {
    let t = wrap("BEGIN:VEVENT\r\nUID:m\r\nSUMMARY:Retro\r\nDTSTART:20260130T150000Z\r\nDTEND:20260130T160000Z\r\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL=20260601T000000Z\r\nEXDATE:20260327T150000Z\r\nEND:VEVENT\r\n");
    let days: Vec<(i32, u32, u32)> = all(&t).iter().map(|o| civil_from_days(o.start_utc / DAY)).collect();
    assert_eq!(days, vec![(2026, 1, 30), (2026, 2, 27), (2026, 4, 24), (2026, 5, 29)]);
}

#[test]
fn weekly_byday_interval_and_monthday_and_yearly() {
    let t = wrap("BEGIN:VEVENT\r\nUID:g\r\nSUMMARY:Gym\r\nDTSTART:20261102T180000Z\r\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH;COUNT=5\r\nEND:VEVENT\r\n");
    let d: Vec<u32> = all(&t).iter().map(|o| civil_from_days(o.start_utc / DAY).2).collect();
    assert_eq!(d, vec![2, 5, 16, 19, 30]);
    let t = wrap("BEGIN:VEVENT\r\nUID:p\r\nSUMMARY:Rent\r\nDTSTART;VALUE=DATE:20260131\r\nRRULE:FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3\r\nEND:VEVENT\r\n");
    let d: Vec<(i32, u32, u32)> = all(&t).iter().map(|o| civil_from_days(o.start_utc / DAY)).collect();
    assert_eq!(d, vec![(2026, 1, 31), (2026, 2, 28), (2026, 3, 31)]);
    let t = wrap("BEGIN:VEVENT\r\nUID:y\r\nSUMMARY:Anniv\r\nDTSTART;VALUE=DATE:20200229\r\nRRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n");
    let d: Vec<(i32, u32, u32)> = all(&t).iter().map(|o| civil_from_days(o.start_utc / DAY)).collect();
    assert_eq!(d, vec![], "Feb 29 skips non-leap years (2026, 2027)");
}

#[test]
fn override_and_cancelled_instance() {
    let t = wrap("BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Daily\r\nDTSTART:20261201T080000Z\r\nDTEND:20261201T081500Z\r\nRRULE:FREQ=DAILY;COUNT=4\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:d\r\nRECURRENCE-ID:20261202T080000Z\r\nSUMMARY:Daily (moved)\r\nDTSTART:20261202T100000Z\r\nDTEND:20261202T101500Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:d\r\nRECURRENCE-ID:20261203T080000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:Daily\r\nDTSTART:20261203T080000Z\r\nEND:VEVENT\r\n");
    let o = all(&t);
    let v: Vec<(String, i64)> = o.iter().map(|x| (x.title.clone(), x.start_utc)).collect();
    assert_eq!(v, vec![
        ("Daily".into(), utc(2026, 12, 1, 8, 0)),
        ("Daily (moved)".into(), utc(2026, 12, 2, 10, 0)),
        ("Daily".into(), utc(2026, 12, 4, 8, 0)),
    ]);
}

#[test]
fn runaway_rule_is_bounded_and_windowed() {
    let t = wrap("BEGIN:VEVENT\r\nUID:z\r\nSUMMARY:Pill\r\nDTSTART:19900101T080000Z\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n");
    let o = ics::expand(&ics::parse(&t), &Zones::default(), utc(2026, 11, 28, 0, 0), utc(2026, 12, 6, 0, 0), 500);
    assert_eq!(o.len(), 8);
}

#[test]
fn junk_is_skipped_not_fatal() {
    let t = wrap("BEGIN:VEVENT\r\nUID:bad\r\nDTSTART:nonsense\r\nEND:VEVENT\r\nGARBAGE LINE\r\nBEGIN:VEVENT\r\nUID:ok\r\nSUMMARY:Fine\r\nDTSTART:20261201T080000Z\r\nRRULE:FREQ=SECONDLY\r\nEND:VEVENT\r\n");
    let o = all(&t);
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].title, "Fine");
    assert!(matches!(ics::parse_value("20261301", None), None));
    assert_eq!(ics::parse_value("20261201", None), Some(When::Date(days_from_civil(2026, 12, 1))));
}

fn src(id: &str, device: bool, enabled: bool) -> Source {
    Source { id: id.into(), name: id.into(), colour: 0x112233, enabled, kind: if device { SourceKind::Device { calendar_id: 7, account: "a".into() } } else { SourceKind::Ics { provider: Provider::Proton } } }
}

fn inst(src: &str, uid: &str, title: &str, s: i64, e: i64, id: Option<i64>) -> Instance {
    Instance { source: src.into(), uid: uid.into(), title: title.into(), location: None, start_utc: s, end_utc: e, all_day: false, event_id: id }
}

#[test]
fn merge_dedups_by_uid_and_by_title_time_and_prefers_device() {
    let sources = vec![src("proton", false, true), src("dev-7", true, true), src("holidays", false, false)];
    let t0 = utc(2026, 12, 1, 9, 0);
    let m = merge(&sources, vec![
        ("proton".into(), vec![inst("proton", "u1", "Q3 Budget review", t0, t0 + 3600, None), inst("proton", "p2", "Dentist", t0 + 7200, t0 + 9000, None)]),
        ("dev-7".into(), vec![inst("dev-7", "999", "q3 budget  REVIEW!", t0 + 120, t0 + 3600 + 120, Some(42)), inst("dev-7", "p2", "Dentist", t0 + 7200, t0 + 9000, Some(43))]),
        ("holidays".into(), vec![inst("holidays", "h", "Holiday", t0, t0 + 60, None)]),
    ]);
    assert_eq!(m.len(), 2, "{m:#?}");
    assert_eq!(m[0].event.event_id, Some(42), "device copy wins");
    assert_eq!(m[0].also_in, vec!["proton".to_string()]);
    assert_eq!(m[1].event.event_id, Some(43));
}

#[test]
fn merge_keeps_distinct_events() {
    let sources = vec![src("a", false, true), src("b", false, true)];
    let t0 = utc(2026, 12, 1, 9, 0);
    let m = merge(&sources, vec![
        ("a".into(), vec![inst("a", "1", "Standup", t0, t0 + 900, None)]),
        ("b".into(), vec![inst("b", "2", "Standup", t0 + 3600, t0 + 4500, None), inst("b", "3", "Standup", t0, t0 + 3600, None)]),
    ]);
    assert_eq!(m.len(), 3, "different start or duration stays separate");
}

#[test]
fn next_event_formats_local_range() {
    let sources = vec![src("a", false, true)];
    let t0 = utc(2026, 12, 1, 9, 0);
    let m = merge(&sources, vec![("a".into(), vec![inst("a", "1", "Old", t0 - 7200, t0 - 3600, None), inst("a", "2", "Standup", t0, t0 + 1800, None)])]);
    let e = next_event(&m, t0 - 60, 3600).unwrap();
    assert_eq!(e.title, "Standup");
    assert_eq!(e.time_range, "10:00 – 10:30");
    assert_eq!(e.id, -1);
}

#[test]
fn url_rules() {
    assert_eq!(normalize_url(" webcal://calendar.proton.me/api/x?y#z ").unwrap(), "https://calendar.proton.me/api/x?y#z");
    assert!(normalize_url("http://x.com/a.ics").is_err());
    assert!(normalize_url("not a url").is_err());
}

#[test]
fn prefs_round_trip_and_device_sync() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("calendars.toml");
    let mut prefs = CalendarPrefs::default();
    prefs.sync_device(&[(1, "Work".into(), "me@x".into(), 0xff0000), (2, "Holidays".into(), "g".into(), 0x00ff00)]);
    prefs.sources[1].enabled = false;
    let id = prefs.new_link_id();
    prefs.sources.push(Source { id: id.clone(), name: "Proton".into(), colour: LINK_COLOURS[0], enabled: true, kind: SourceKind::Ics { provider: Provider::Proton } });
    prefs.save(&p).unwrap();
    let mut back = CalendarPrefs::load(&p);
    assert_eq!(back, prefs);
    assert_eq!(back.hidden_device_ids(), vec![2]);
    back.sync_device(&[(2, "Holidays".into(), "g".into(), 0)]);
    assert_eq!(back.sources.len(), 2, "vanished calendar dropped, link kept");
    assert!(!back.sources[0].enabled, "toggle survives a resync");
    assert_eq!(back.new_link_id(), "ics-2");
    assert!(!std::fs::read_to_string(&p).unwrap().contains("https"), "no URL in the toml");
}

#[test]
fn rename_and_recolour_link() {
    use tang_core::calendar::{CalendarPrefs, Provider, Source, SourceKind, LINK_COLOURS};
    let mut p = CalendarPrefs::default();
    p.sources.push(Source { id: "ics-1".into(), name: "Work".into(), colour: LINK_COLOURS[0], enabled: true, kind: SourceKind::Ics { provider: Provider::Other } });
    assert!(!p.rename("ics-1", "   "));
    assert!(p.rename("ics-1", "  Team "));
    assert_eq!(p.sources[0].name, "Team");
    assert!(!p.rename("ics-1", "Team"));
    assert!(p.recolour("ics-1", LINK_COLOURS[3]));
    assert!(!p.recolour("nope", LINK_COLOURS[3]));
    let back: CalendarPrefs = toml::from_str(&toml::to_string(&p).unwrap()).unwrap();
    assert_eq!(back.sources[0].colour, LINK_COLOURS[3]);
    assert_eq!(back.sources[0].name, "Team");
}
