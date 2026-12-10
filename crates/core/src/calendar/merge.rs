//! Many calendars → one de-duplicated day.

use super::{Source, SourceKind};

/// One occurrence from one source, in UTC.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    /// `Source::id`.
    pub source: String,
    /// ICS UID, or the CalendarContract event id as text.
    pub uid: String,
    pub title: String,
    pub location: Option<String>,
    pub start_utc: i64,
    pub end_utc: i64,
    pub all_day: bool,
    /// CalendarContract event id (device sources), for the tap.
    pub event_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Merged {
    pub event: Instance,
    pub colour: u32,
    /// Other sources that carry the same event.
    pub also_in: Vec<String>,
}

/// Same-event tolerance for start and duration.
pub const DEDUP_SLACK_S: i64 = 5 * 60;

/// Lowercase, letters and digits only, single spaces.
pub fn norm_title(s: &str) -> String {
    let mut o = String::new();
    for w in s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        if !o.is_empty() { o.push(' ') }
        o.extend(w.chars().flat_map(char::to_lowercase));
    }
    o
}

fn same(a: &Instance, b: &Instance) -> bool {
    if a.all_day != b.all_day { return false }
    if !a.uid.is_empty() && a.uid == b.uid && a.start_utc == b.start_utc { return true }
    let t = norm_title(&a.title);
    !t.is_empty()
        && t == norm_title(&b.title)
        && (a.start_utc - b.start_utc).abs() <= DEDUP_SLACK_S
        && ((a.end_utc - a.start_utc) - (b.end_utc - b.start_utc)).abs() <= DEDUP_SLACK_S
}

/// Merge enabled sources (in user order) into one list sorted by start.
/// Duplicates keep one copy: a device source wins (its tap opens the real
/// event), else the earlier source in user order.
pub fn merge(sources: &[Source], per_source: Vec<(String, Vec<Instance>)>) -> Vec<Merged> {
    let rank = |id: &str| -> Option<(u8, usize)> {
        let (i, s) = sources.iter().enumerate().find(|(_, s)| s.id == id)?;
        if !s.enabled { return None }
        Some((if matches!(s.kind, SourceKind::Device { .. }) { 0 } else { 1 }, i))
    };
    let mut all: Vec<((u8, usize), Instance)> = per_source.into_iter()
        .filter_map(|(id, v)| rank(&id).map(|r| (r, v)))
        .flat_map(|(r, v)| v.into_iter().map(move |i| (r, i)))
        .collect();
    all.sort_by(|(ra, a), (rb, b)| (a.start_utc, *ra).cmp(&(b.start_utc, *rb)));
    let mut out: Vec<(( u8, usize), Merged)> = vec![];
    for (r, inst) in all {
        // Candidates are near in start time; scan back while within slack.
        let mut hit = None;
        for (j, (_, m)) in out.iter().enumerate().rev() {
            if inst.start_utc - m.event.start_utc > DEDUP_SLACK_S { break }
            if same(&m.event, &inst) { hit = Some(j); break }
        }
        let colour = sources.get(r.1).map_or(0, |s| s.colour);
        match hit {
            Some(j) => {
                let (kr, m) = &mut out[j];
                if r < *kr {
                    let old = std::mem::replace(&mut m.event, inst);
                    m.also_in.push(old.source);
                    m.colour = colour;
                    *kr = r;
                } else if !m.also_in.contains(&inst.source) && m.event.source != inst.source {
                    m.also_in.push(inst.source);
                }
            }
            None => out.push((r, Merged { event: inst, colour, also_in: vec![] })),
        }
    }
    let mut v: Vec<Merged> = out.into_iter().map(|(_, m)| m).collect();
    v.sort_by(|a, b| (a.event.start_utc, a.event.all_day).cmp(&(b.event.start_utc, b.event.all_day)));
    v
}

/// Soonest timed event not yet ended, as the lowdown's single event (pre-7.6).
/// `off` is the phone's UTC offset at `now_utc`; `id` is the device event id
/// or -1 (tap opens the calendar's day view).
pub fn next_event(merged: &[Merged], now_utc: i64, off: i32) -> Option<crate::lowdown::Event> {
    let m = merged.iter().find(|m| !m.event.all_day && m.event.end_utc.max(m.event.start_utc + 1) > now_utc)?;
    let e = &m.event;
    let loc = |u: i64| u + off as i64;
    Some(crate::lowdown::Event {
        title: e.title.clone(),
        start: crate::lowdown::Instant { secs: loc(e.start_utc) },
        time_range: format!("{} – {}", super::time::hhmm(loc(e.start_utc)), super::time::hhmm(loc(e.end_utc))),
        location: e.location.clone(),
        id: e.event_id.unwrap_or(-1),
        colour: Some(m.colour),
        end: Some(crate::lowdown::Instant { secs: loc(e.end_utc) }),
        all_day: false,
        calendar_id: e.source.clone(),
        self_status: crate::lowdown::SelfStatus::Accepted,
    })
}
