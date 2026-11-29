//! RFC 5545 reader: VEVENT + VTIMEZONE, the parts a day view needs. Unknown
//! properties and broken events are skipped, never fatal.

use super::rrule::Rule;
use super::time::*;
use super::zones::{Observance, VTimezone, Zones};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub enum When {
    Utc(i64),
    Local { naive: i64, tzid: Option<String> },
    /// All-day: days since epoch.
    Date(i64),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct VEvent {
    pub uid: String,
    pub summary: String,
    pub location: Option<String>,
    pub start: Option<When>,
    pub end: Option<When>,
    /// DURATION in seconds.
    pub duration: Option<i64>,
    pub rule: Option<Rule>,
    pub exdates: Vec<When>,
    pub rdates: Vec<When>,
    pub recurrence_id: Option<When>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Calendar {
    /// X-WR-CALNAME.
    pub name: Option<String>,
    pub events: Vec<VEvent>,
    pub zones: HashMap<String, VTimezone>,
    /// Every TZID referenced by an event.
    pub tzids: HashSet<String>,
}

/// Unfold continuation lines (CRLF + space/tab).
fn unfold(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for raw in s.split('\n') {
        let l = raw.strip_suffix('\r').unwrap_or(raw);
        if (l.starts_with(' ') || l.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap().push_str(&l[1..]);
        } else if !l.is_empty() {
            out.push(l.to_string());
        }
    }
    out
}

/// "NAME;P=V;Q=\"a:b\":value" → (NAME, params, value).
fn split_line(l: &str) -> Option<(String, HashMap<String, String>, String)> {
    let mut q = false;
    let mut colon = None;
    for (i, ch) in l.char_indices() {
        match ch { '"' => q = !q, ':' if !q => { colon = Some(i); break } _ => {} }
    }
    let colon = colon?;
    let (head, value) = (&l[..colon], &l[colon + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    let mut params = HashMap::new();
    for p in parts {
        if let Some((k, v)) = p.split_once('=') { params.insert(k.trim().to_ascii_uppercase(), v.trim().trim_matches('"').to_string()); }
    }
    Some((name, params, value.to_string()))
}

pub fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() { Some('n') | Some('N') => o.push('\n'), Some(x) => o.push(x), None => {} }
        } else { o.push(c) }
    }
    o
}

fn num(s: &str) -> Option<i64> { s.parse().ok() }

/// One date/date-time value. `tzid` from the property's TZID param.
pub fn parse_value(v: &str, tzid: Option<&str>) -> Option<When> {
    let v = v.trim();
    let date = |d: &str| -> Option<i64> {
        if d.len() != 8 || !d.bytes().all(|b| b.is_ascii_digit()) { return None }
        let (y, m, dd) = (num(&d[0..4])? as i32, num(&d[4..6])? as u32, num(&d[6..8])? as u32);
        if !(1..=12).contains(&m) || dd == 0 || dd > days_in_month(y, m) { return None }
        Some(days_from_civil(y, m, dd))
    };
    if v.len() == 8 { return date(v).map(When::Date) }
    let (d, t) = v.split_once('T')?;
    let days = date(d)?;
    let z = t.ends_with('Z');
    let t = t.trim_end_matches('Z');
    if t.len() < 6 { return None }
    let (h, mi, s) = (num(&t[0..2])?, num(&t[2..4])?, num(&t[4..6])?);
    if h > 23 || mi > 59 || s > 60 { return None }
    let naive = days * DAY + h * 3600 + mi * 60 + s.min(59);
    Some(if z { When::Utc(naive) } else { When::Local { naive, tzid: tzid.map(str::to_string) } })
}

/// "P1W", "P1DT2H", "-PT15M" → seconds.
pub fn parse_duration(v: &str) -> Option<i64> {
    let v = v.trim();
    let (neg, v) = match v.strip_prefix('-') { Some(r) => (true, r), None => (false, v.strip_prefix('+').unwrap_or(v)) };
    let v = v.strip_prefix('P')?;
    let mut total = 0i64;
    let mut n = String::new();
    let mut in_time = false;
    for ch in v.chars() {
        match ch {
            '0'..='9' => n.push(ch),
            'T' => in_time = true,
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let x: i64 = n.parse().ok()?;
                n.clear();
                total += x * match (ch, in_time) { ('W', _) => 7 * DAY, ('D', _) => DAY, ('H', true) => 3600, ('M', true) => 60, ('S', true) => 1, _ => return None };
            }
            _ => return None,
        }
    }
    Some(if neg { -total } else { total })
}

fn offset(v: &str) -> Option<i32> {
    let v = v.trim();
    let sign = if v.starts_with('-') { -1 } else { 1 };
    let d = v.trim_start_matches(['+', '-']);
    if d.len() < 4 { return None }
    let h: i32 = d[0..2].parse().ok()?;
    let m: i32 = d[2..4].parse().ok()?;
    let s: i32 = d.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
    Some(sign * (h * 3600 + m * 60 + s))
}

fn naive_of(w: &When) -> Option<i64> {
    match w { When::Local { naive, .. } | When::Utc(naive) => Some(*naive), When::Date(d) => Some(d * DAY) }
}

pub fn parse(text: &str) -> Calendar {
    let mut cal = Calendar::default();
    let mut stack: Vec<String> = vec![];
    let mut ev: Option<VEvent> = None;
    let mut tz: Option<(String, VTimezone)> = None;
    let mut obs: Option<Observance> = None;
    for l in unfold(text) {
        let Some((name, params, value)) = split_line(&l) else { continue };
        match name.as_str() {
            "BEGIN" => {
                let what = value.trim().to_ascii_uppercase();
                match what.as_str() {
                    "VEVENT" => ev = Some(VEvent::default()),
                    "VTIMEZONE" => tz = Some((String::new(), VTimezone::default())),
                    "STANDARD" | "DAYLIGHT" if tz.is_some() => obs = Some(Observance { start: 0, offset_from: 0, offset_to: 0, rule: None, rdates: vec![] }),
                    _ => {}
                }
                stack.push(what);
                continue;
            }
            "END" => {
                let what = value.trim().to_ascii_uppercase();
                match what.as_str() {
                    "VEVENT" => if let Some(e) = ev.take() { if e.start.is_some() { cal.events.push(e) } },
                    "VTIMEZONE" => if let Some((id, z)) = tz.take() { if !id.is_empty() { cal.zones.insert(id, z); } },
                    "STANDARD" | "DAYLIGHT" => if let (Some(o), Some((_, z))) = (obs.take(), tz.as_mut()) { z.observances.push(o) },
                    _ => {}
                }
                stack.pop();
                continue;
            }
            _ => {}
        }
        let top = stack.last().map(String::as_str).unwrap_or("");
        let tzid = params.get("TZID").map(String::as_str);
        if let (Some(o), "STANDARD" | "DAYLIGHT") = (obs.as_mut(), top) {
            match name.as_str() {
                "DTSTART" => if let Some(w) = parse_value(&value, None).and_then(|w| naive_of(&w)) { o.start = w },
                "TZOFFSETFROM" => o.offset_from = offset(&value).unwrap_or(0),
                "TZOFFSETTO" => o.offset_to = offset(&value).unwrap_or(0),
                "RRULE" => o.rule = Rule::parse(&value),
                "RDATE" => o.rdates.extend(value.split(',').filter_map(|v| parse_value(v, None)).filter_map(|w| naive_of(&w))),
                _ => {}
            }
            continue;
        }
        if let (Some((id, _)), "VTIMEZONE") = (tz.as_mut(), top) {
            if name == "TZID" { *id = value.trim().to_string() }
            continue;
        }
        if let (Some(e), "VEVENT") = (ev.as_mut(), top) {
            if let Some(t) = tzid { cal.tzids.insert(t.to_string()); }
            match name.as_str() {
                "UID" => e.uid = value.trim().to_string(),
                "SUMMARY" => e.summary = unescape(&value).trim().to_string(),
                "LOCATION" => e.location = Some(unescape(&value).trim().to_string()).filter(|s| !s.is_empty()),
                "DTSTART" => e.start = parse_value(&value, tzid),
                "DTEND" => e.end = parse_value(&value, tzid),
                "DURATION" => e.duration = parse_duration(&value),
                "RRULE" => e.rule = Rule::parse(&value),
                "EXDATE" => e.exdates.extend(value.split(',').filter_map(|v| parse_value(v, tzid))),
                "RDATE" => e.rdates.extend(value.split(',').filter_map(|v| parse_value(v, tzid))),
                "RECURRENCE-ID" => e.recurrence_id = parse_value(&value, tzid),
                "STATUS" => e.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
                _ => {}
            }
            continue;
        }
        if name == "X-WR-CALNAME" && top == "VCALENDAR" { cal.name = Some(unescape(&value).trim().to_string()).filter(|s| !s.is_empty()) }
    }
    cal
}

/// One occurrence in UTC.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub uid: String,
    pub title: String,
    pub location: Option<String>,
    pub start_utc: i64,
    pub end_utc: i64,
    pub all_day: bool,
    /// False when a TZID could not be resolved and UTC was assumed.
    pub zone_known: bool,
}

/// Instances overlapping [from_utc, to_utc), sorted, at most `cap`.
pub fn expand(cal: &Calendar, zones: &Zones, from_utc: i64, to_utc: i64, cap: usize) -> Vec<Occurrence> {
    let mut z = zones.clone();
    for (k, v) in &cal.zones { z.vtz.entry(k.clone()).or_insert_with(|| v.clone()); }
    let utc = |w: &When| -> (i64, bool) {
        match w {
            When::Utc(u) => (*u, true),
            When::Local { naive, tzid } => z.to_utc(tzid.as_deref(), *naive),
            When::Date(d) => z.to_utc(None, d * DAY),
        }
    };
    // RECURRENCE-ID overrides, keyed by (uid, original start UTC).
    let mut overridden: HashSet<(String, i64)> = HashSet::new();
    for e in &cal.events {
        if let Some(r) = &e.recurrence_id { overridden.insert((e.uid.clone(), utc(r).0)); }
    }
    let mut out = vec![];
    for e in &cal.events {
        let Some(start) = &e.start else { continue };
        let all_day = matches!(start, When::Date(_));
        let Some(s_naive) = naive_of(start) else { continue };
        let dur = match (&e.end, e.duration) {
            (Some(end), _) => naive_of(end).map(|en| en - s_naive).unwrap_or(0),
            (None, Some(d)) => d,
            (None, None) => if all_day { DAY } else { 0 },
        }.max(0);
        let tzid = match start { When::Local { tzid, .. } => tzid.clone(), _ => None };
        let to_utc_naive = |n: i64| -> (i64, bool) {
            match start {
                When::Utc(_) => (n, true),
                When::Date(_) => z.to_utc(None, n),
                When::Local { .. } => z.to_utc(tzid.as_deref(), n),
            }
        };
        let mut starts: Vec<i64> = match &e.rule {
            Some(r) if e.recurrence_id.is_none() => {
                // Generous naive bound: window end + 2 days of slack for offsets.
                let stop = to_utc + 2 * DAY;
                r.occurrences(s_naive, stop, |n| to_utc_naive(n).0, 50_000)
            }
            _ => vec![s_naive],
        };
        for rd in &e.rdates { if let Some(n) = naive_of(rd) { starts.push(n) } }
        let ex: HashSet<i64> = e.exdates.iter().map(|w| utc(w).0).collect();
        let ex_days: HashSet<i64> = e.exdates.iter().filter_map(|w| if let When::Date(d) = w { Some(*d) } else { None }).collect();
        if e.cancelled { continue }
        for n in starts {
            let (su, known) = to_utc_naive(n);
            if ex.contains(&su) || (all_day && ex_days.contains(&n.div_euclid(DAY))) { continue }
            if e.recurrence_id.is_none() && e.rule.is_some() && overridden.contains(&(e.uid.clone(), su)) { continue }
            let (eu, _) = to_utc_naive(n + dur);
            let eu = eu.max(su);
            let ends = if eu == su { su + 1 } else { eu };
            if ends <= from_utc || su >= to_utc { continue }
            out.push(Occurrence { uid: e.uid.clone(), title: e.summary.clone(), location: e.location.clone(), start_utc: su, end_utc: eu, all_day, zone_known: known });
        }
    }
    // Cancelled overrides remove their instance.
    let cancelled: HashSet<(String, i64)> = cal.events.iter().filter(|e| e.cancelled).filter_map(|e| e.recurrence_id.as_ref().map(|r| (e.uid.clone(), utc(r).0))).collect();
    out.retain(|o| !cancelled.contains(&(o.uid.clone(), o.start_utc)));
    out.sort_by(|a, b| (a.start_utc, &a.title).cmp(&(b.start_utc, &b.title)));
    out.truncate(cap);
    out
}
