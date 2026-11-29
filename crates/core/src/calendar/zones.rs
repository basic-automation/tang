//! TZID → UTC offset. Order: the feed's own VTIMEZONE, then a host table
//! (Android: java.time transitions for the window), then a Windows-name alias,
//! then UTC (and the caller flags the event as guessed).

use super::rrule::Rule;
use super::time::*;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Observance {
    /// Onset in naive local time (of the offset before it).
    pub start: i64,
    pub offset_from: i32,
    pub offset_to: i32,
    pub rule: Option<Rule>,
    pub rdates: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct VTimezone {
    pub observances: Vec<Observance>,
}

impl VTimezone {
    /// Offset in effect at naive local time `t`.
    pub fn offset_at(&self, t: i64) -> Option<i32> {
        let mut best: Option<(i64, i32)> = None;
        for o in &self.observances {
            let onset = latest_onset(o, t);
            if let Some(on) = onset {
                if best.map_or(true, |(b, _)| on > b) { best = Some((on, o.offset_to)) }
            }
        }
        best.map(|(_, off)| off).or_else(|| self.observances.iter().min_by_key(|o| o.start).map(|o| o.offset_from))
    }
}

fn latest_onset(o: &Observance, t: i64) -> Option<i64> {
    if o.start > t { return None }
    let mut best = Some(o.start);
    for r in &o.rdates { if *r <= t && best.map_or(true, |b| *r > b) { best = Some(*r) } }
    if let Some(rule) = &o.rule {
        // Yearly rules: only this year's and last year's onsets can be latest.
        let (y, _, _) = civil_from_days(t.div_euclid(DAY));
        for yy in [y - 1, y] {
            for on in rule.onsets_in_year(o.start, yy) {
                if on <= t && on >= o.start && best.map_or(true, |b| on > b) {
                    if rule.until_naive.map_or(true, |u| on <= u) { best = Some(on) }
                }
            }
        }
    }
    best
}

/// Transitions from the host: sorted (utc_secs, offset_secs) — the offset in
/// effect from that instant on.
pub type HostTable = Vec<(i64, i32)>;

#[derive(Debug, Clone, Default)]
pub struct Zones {
    pub vtz: HashMap<String, VTimezone>,
    pub host: HashMap<String, HostTable>,
    /// The phone's zone, for floating times and all-day dates.
    pub local: HostTable,
}

/// Outlook/Exchange feeds use Windows zone names.
pub fn windows_alias(tzid: &str) -> Option<&'static str> {
    Some(match tzid {
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "GMT Standard Time" => "Europe/London",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Romance Standard Time" => "Europe/Paris",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "India Standard Time" => "Asia/Kolkata",
        "UTC" | "Coordinated Universal Time" => "Etc/UTC",
        _ => return None,
    })
}

fn table_offset(t: &HostTable, utc: i64) -> Option<i32> {
    let i = t.partition_point(|(at, _)| *at <= utc);
    if i == 0 { t.first().map(|x| x.1) } else { Some(t[i - 1].1) }
}

fn table_naive(t: &HostTable, naive: i64) -> Option<i64> {
    // Guess with the offset at naive-as-UTC, then correct once (DST edges).
    let o1 = table_offset(t, naive)?;
    let o2 = table_offset(t, naive - o1 as i64)?;
    Some(naive - o2 as i64)
}

impl Zones {
    /// UTC seconds for naive local time in `tzid` (None tzid = floating = phone).
    /// The bool is false when the zone was unknown and UTC was assumed.
    pub fn to_utc(&self, tzid: Option<&str>, naive: i64) -> (i64, bool) {
        let Some(id) = tzid else { return (table_naive(&self.local, naive).unwrap_or(naive), true) };
        let id = id.trim_matches('"');
        if let Some(v) = self.vtz.get(id) {
            if let Some(o) = v.offset_at(naive) { return (naive - o as i64, true) }
        }
        for key in [Some(id), windows_alias(id)] {
            if let Some(t) = key.and_then(|k| self.host.get(k)) {
                if let Some(u) = table_naive(t, naive) { return (u, true) }
            }
        }
        if matches!(id, "UTC" | "Etc/UTC" | "GMT" | "Z") || windows_alias(id) == Some("Etc/UTC") { return (naive, true) }
        (naive, false)
    }

    /// Phone-local offset at `utc`.
    pub fn local_offset(&self, utc: i64) -> i32 { table_offset(&self.local, utc).unwrap_or(0) }

    /// TZIDs the parser saw that neither the feed nor the host table covers
    /// (the Android bridge asks java.time for these).
    pub fn missing<'a>(&self, ids: impl IntoIterator<Item = &'a String>) -> Vec<String> {
        let mut v: Vec<String> = ids.into_iter()
            .filter(|id| !self.vtz.contains_key(id.as_str()) && !self.host.contains_key(id.as_str()))
            .cloned().collect();
        v.sort();
        v.dedup();
        v
    }
}
