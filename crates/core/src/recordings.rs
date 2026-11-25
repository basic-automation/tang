//! Call recordings (GrapheneOS Phone app): the data model behind the
//! recordings screen. The Phone app writes
//! `Recordings/CallRecordings/CallRecord_yyyyMMdd-HHmmss_<number>.m4a|.amr|.wav`
//! and has no API, so the bridge lists the files and everything else
//! (parsing, grouping, filters, search, cleanup sets) happens here.
//!
//! Times are "local epoch seconds": wall-clock time in the device's zone,
//! counted as if it were UTC. The file name already carries local wall time,
//! and grouping by day only needs local calendar days, so no time-zone
//! database is needed on this side. The bridge converts MediaStore UTC
//! timestamps with the zone offset of that instant.

use std::collections::BTreeMap;

/// Field separator of the bridge's flat listing (same as the apps listing).
pub const SEP: char = '\u{1f}';
/// Fields per record in [`decode`].
pub const STRIDE: usize = 10;

pub const DAY: i64 = 86_400;
/// "Long" filter: longer than 10 minutes.
pub const LONG_MS: u64 = 10 * 60 * 1000;
/// Review set "older than 90 days".
pub const OLD_DAYS: i64 = 90;
/// Review set "short unknown calls": under 30 s and not in contacts.
pub const SHORT_MS: u64 = 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    In,
    Out,
    Missed,
}

impl Direction {
    /// Bridge code: `i`, `o`, `m`; anything else is unknown.
    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "i" => Some(Self::In),
            "o" => Some(Self::Out),
            "m" => Some(Self::Missed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Format {
    M4a,
    Wav,
    Amr,
    /// Vendor recorders only (Xiaomi, some OnePlus / Oppo builds).
    Mp3,
    Aac,
}

impl Format {
    pub fn from_ext(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "m4a" => Some(Self::M4a),
            "wav" => Some(Self::Wav),
            "amr" => Some(Self::Amr),
            "mp3" => Some(Self::Mp3),
            "aac" => Some(Self::Aac),
            _ => None,
        }
    }
}

/// What a recording's file name says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    /// Local epoch seconds.
    pub time: i64,
    /// As written in the name (may be empty for a withheld number).
    pub number: String,
    pub format: Format,
}

/// Parse `CallRecord_yyyyMMdd-HHmmss_<number>.(m4a|amr|wav)`.
pub fn parse_name(name: &str) -> Option<Parsed> {
    let rest = name.strip_prefix("CallRecord_")?;
    let (stem, ext) = rest.rsplit_once('.')?;
    let format = Format::from_ext(ext).filter(|f| matches!(f, Format::M4a | Format::Amr | Format::Wav))?;
    let (stamp, number) = match stem.split_once('_') {
        Some((s, n)) => (s, n),
        None => (stem, ""),
    };
    let (date, clock) = stamp.split_once('-')?;
    if date.len() != 8 || clock.len() != 6 || !date.bytes().chain(clock.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = |s: &str| s.parse::<i64>().ok();
    let (y, mo, d) = (n(&date[..4])?, n(&date[4..6])?, n(&date[6..])?);
    let (h, mi, s) = (n(&clock[..2])?, n(&clock[2..4])?, n(&clock[4..])?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    Some(Parsed { time: days_from_civil(y, mo, d) * DAY + h * 3600 + mi * 60 + s, number: number.to_string(), format })
}

/// Where call recorders write, by vendor. The bridge lists audio files in
/// these MediaStore relative paths (plus a granted SAF folder, any name).
/// The Google Phone app keeps its recordings in app-private storage: no
/// other app can read them, so it is unsupported.
pub const SOURCES: &[(Vendor, &str)] = &[
    // [Certain] GrapheneOS Phone app.
    (Vendor::GrapheneOs, "Recordings/CallRecordings/"),
    // [Likely] Samsung One UI Phone app (One UI 4+).
    (Vendor::Samsung, "Recordings/Call/"),
    // [Likely] OnePlus / Oppo / Realme (ColorOS, OxygenOS 12+ dialer).
    (Vendor::Oppo, "Recordings/Call Recordings/"),
    (Vendor::Oppo, "Music/Recordings/Call Recordings/"),
    // [Guessing] Xiaomi MIUI / HyperOS call recorder.
    (Vendor::Xiaomi, "MIUI/sound_recorder/call_rec/"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    GrapheneOs,
    Samsung,
    Oppo,
    Xiaomi,
}

/// What any recorder's file name says. Fields are best effort: the bridge's
/// file time stands in for a missing `time`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Guess {
    /// Local epoch seconds.
    pub time: Option<i64>,
    pub number: String,
    /// Contact name some recorders write into the name (Samsung, Oppo, Xiaomi).
    pub name: Option<String>,
    pub format: Option<Format>,
}

fn civil_secs(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> Option<i64> {
    ((1..=12).contains(&mo) && (1..=31).contains(&d) && h <= 23 && mi <= 59 && s <= 60)
        .then(|| days_from_civil(y, mo, d) * DAY + h * 3600 + mi * 60 + s)
}

/// Trailing time stamp: (time, stem without it and its separator).
/// Patterns: `yyyyMMddHHmmss` [Likely Oppo / Xiaomi], `yyMMdd_HHmmss`
/// [Likely Samsung / older Oppo], `yyyyMMdd_HHmmss` / `yyyyMMdd-HHmmss`.
fn split_stamp(stem: &str) -> Option<(i64, &str)> {
    let b = stem.as_bytes();
    let digits = |r: std::ops::Range<usize>| r.clone().all(|i| b[i].is_ascii_digit());
    let num = |r: std::ops::Range<usize>| stem[r].parse::<i64>().ok();
    let n = b.len();
    let lead_ok = |at: usize| at == 0 || !b[at - 1].is_ascii_digit();
    let (time, at) = if n >= 15 && digits(n - 6..n) && (b[n - 7] == b'_' || b[n - 7] == b'-') && digits(n - 15..n - 7) && lead_ok(n - 15) {
        let d = n - 15;
        (civil_secs(num(d..d + 4)?, num(d + 4..d + 6)?, num(d + 6..d + 8)?, num(n - 6..n - 4)?, num(n - 4..n - 2)?, num(n - 2..n)?)?, d)
    } else if n >= 13 && digits(n - 6..n) && b[n - 7] == b'_' && digits(n - 13..n - 7) && lead_ok(n - 13) {
        let d = n - 13;
        (civil_secs(2000 + num(d..d + 2)?, num(d + 2..d + 4)?, num(d + 4..d + 6)?, num(n - 6..n - 4)?, num(n - 4..n - 2)?, num(n - 2..n)?)?, d)
    } else if n >= 14 && digits(n - 14..n) && lead_ok(n - 14) {
        let d = n - 14;
        (civil_secs(num(d..d + 4)?, num(d + 4..d + 6)?, num(d + 6..d + 8)?, num(d + 8..d + 10)?, num(d + 10..d + 12)?, num(d + 12..n)?)?, d)
    } else {
        return None;
    };
    Some((time, stem[..at].trim_end_matches(['_', '-', ' '])))
}

/// Only phone-number characters, with at least 3 digits.
fn phoneish(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii_digit() || " +-()".contains(c)) && s.chars().filter(char::is_ascii_digit).count() >= 3
}

/// Parse any supported recorder's file name. None only for non-audio files.
/// GrapheneOS names go through [`parse_name`]; vendor patterns:
/// - [Likely] Samsung: `Call recording <name or number>_yyMMdd_HHmmss.m4a`
/// - [Likely] OnePlus / Oppo / Realme: `<number or name>_yyyyMMddHHmmss.(m4a|amr|aac)`,
///   `<name>@<number>_yyMMdd_HHmmss.m4a`
/// - [Guessing] Xiaomi: `<name or number>(<number>)_yyyyMMddHHmmss.mp3`
/// - anything else: no number; no time (file time used). A bare digit run is
///   not taken as a number (dates, memo counters).
pub fn parse_any(file: &str) -> Option<Guess> {
    if let Some(p) = parse_name(file) {
        return Some(Guess { time: Some(p.time), number: p.number, name: None, format: Some(p.format) });
    }
    let (stem, ext) = file.rsplit_once('.')?;
    let format = Format::from_ext(ext);
    if format.is_none() && !matches!(ext.to_ascii_lowercase().as_str(), "3gp" | "ogg" | "opus") {
        return None;
    }
    let stem = stem.trim();
    let stem = ["Call recording ", "Call_recording_"].iter().find_map(|p| stem.strip_prefix(p)).unwrap_or(stem);
    let (time, rest) = match split_stamp(stem) {
        Some((t, r)) => (Some(t), r),
        None => (None, stem),
    };
    let rest = rest.trim();
    let name_of = |s: &str| Some(s.trim().trim_matches(['_', '-']).trim().to_string()).filter(|s| !s.is_empty() && !phoneish(s));
    let (number, name) = if let Some((a, b)) = rest.strip_suffix(')').and_then(|r| r.rsplit_once('(')).filter(|(_, b)| phoneish(b)) {
        (b.trim().to_string(), name_of(a))
    } else if let Some((a, b)) = rest.rsplit_once('@').filter(|(_, b)| phoneish(b)) {
        (b.trim().to_string(), name_of(a))
    } else if phoneish(rest) {
        (rest.to_string(), None)
    } else if time.is_some() {
        (String::new(), name_of(rest))
    } else {
        (String::new(), None)
    };
    Some(Guess { time, number, name, format })
}

/// Whether the recordings page belongs in the pager / settings: always on
/// GrapheneOS (its Phone app records natively); elsewhere only once a source
/// is granted and something was found. The search entry stays available
/// everywhere so access can be set up.
pub fn page_available(grapheneos: bool, has_access: bool, count: usize) -> bool {
    grapheneos || (has_access && count > 0)
}

/// Days since 1970-01-01 (proleptic Gregorian; Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// (year, month 1-12, day 1-31) for days since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    /// `content://` URI (MediaStore item or SAF document): the identity.
    pub uri: String,
    /// File name; also the key of persisted notes (stable across access modes).
    pub display_name: String,
    pub number: String,
    /// Local epoch seconds.
    pub time: i64,
    pub duration_ms: u64,
    pub size: u64,
    pub mime: String,
    pub format: Option<Format>,
    pub contact_name: Option<String>,
    pub direction: Option<Direction>,
    pub note: Option<String>,
    /// Backed by MediaStore, so it can go through a system trash request.
    /// SAF-only documents can only be shared or opened.
    pub trashable: bool,
}

impl Recording {
    pub fn is_contact(&self) -> bool {
        self.contact_name.is_some()
    }
    /// Contact name, else the number, else "Unknown".
    pub fn title(&self) -> &str {
        match (&self.contact_name, self.number.is_empty()) {
            (Some(n), _) => n,
            (None, false) => &self.number,
            (None, true) => "Stranger",
        }
    }
    pub fn day(&self) -> i64 {
        self.time.div_euclid(DAY)
    }
    /// Same call: same number and start time, whatever the format.
    pub fn call_key(&self) -> (i64, &str) {
        (self.time, &self.number)
    }
}

/// Decode the bridge listing: stride [`STRIDE`] joined by [`SEP`]:
/// uri, displayName, size, durationMs, mime, fallbackLocalMs, mediaStore(1/0),
/// contactName, direction(i/o/m/""), (reserved).
/// Files whose names don't parse are kept (time from the fallback, number "").
/// Notes are attached from `notes` (keyed by display name).
pub fn decode(flat: &str, notes: &BTreeMap<String, String>) -> Vec<Recording> {
    if flat.is_empty() {
        return vec![];
    }
    let f: Vec<&str> = flat.split(SEP).collect();
    let mut out: Vec<Recording> = f
        .chunks_exact(STRIDE)
        .map(|c| {
            let parsed = parse_any(c[1]).unwrap_or_default();
            let fallback = c[5].parse::<i64>().unwrap_or(0).div_euclid(1000);
            let format = parsed.format;
            Recording {
                uri: c[0].into(),
                display_name: c[1].into(),
                size: c[2].parse().unwrap_or(0),
                duration_ms: c[3].parse().unwrap_or(0),
                mime: c[4].into(),
                time: parsed.time.unwrap_or(fallback),
                number: parsed.number,
                format,
                trashable: c[6] == "1",
                // Contacts lookup wins; else the name a vendor recorder wrote.
                contact_name: Some(c[7]).filter(|s| !s.is_empty()).map(String::from).or(parsed.name),
                direction: Direction::from_code(c[8]),
                note: notes.get(c[1]).filter(|s| !s.is_empty()).cloned(),
            }
        })
        .collect();
    sort_newest_first(&mut out);
    out
}

pub fn sort_newest_first(recs: &mut [Recording]) {
    recs.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.display_name.cmp(&b.display_name)));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Contacts,
    Unknown,
    /// Longer than 10 minutes.
    Long,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Contacts, Filter::Unknown, Filter::Long];
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "The whole gang",
            Filter::Contacts => "Contacts",
            Filter::Unknown => "Strangers",
            Filter::Long => "Long > 10 min",
        }
    }
    pub fn matches(self, r: &Recording) -> bool {
        match self {
            Filter::All => true,
            Filter::Contacts => r.is_contact(),
            Filter::Unknown => !r.is_contact(),
            Filter::Long => r.duration_ms > LONG_MS,
        }
    }
}

fn digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Case-insensitive substring over name, number, note and file name; a query
/// with 3+ digits also matches numbers ignoring spaces, dashes and `+`.
pub fn matches_query(r: &Recording, q: &str) -> bool {
    let q = q.trim();
    if q.is_empty() {
        return true;
    }
    let ql = q.to_lowercase();
    let hit = |s: &str| s.to_lowercase().contains(&ql);
    if r.contact_name.as_deref().is_some_and(hit) || hit(&r.number) || r.note.as_deref().is_some_and(hit) || hit(&r.display_name) {
        return true;
    }
    let qd = digits(q);
    qd.len() >= 3 && qd.len() * 2 >= q.chars().filter(|c| !c.is_whitespace()).count() && digits(&r.number).contains(&qd)
}

/// Indices into `recs` passing `filter` and `query`, order kept.
pub fn select(recs: &[Recording], filter: Filter, query: &str) -> Vec<usize> {
    (0..recs.len()).filter(|&i| filter.matches(&recs[i]) && matches_query(&recs[i], query)).collect()
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Today", "Yesterday", "Mon 20 Nov", or "Mon 20 Nov 2025" outside the
/// current year. `day` and `today` are local day numbers.
pub fn day_label(day: i64, today: i64) -> String {
    if day == today {
        return "Today".into();
    }
    if day == today - 1 {
        return "Yesterday".into();
    }
    let wd = WEEKDAYS[(day + 3).rem_euclid(7) as usize]; // 1970-01-01 was a Thursday
    let (y, m, d) = civil_from_days(day);
    let (ty, _, _) = civil_from_days(today);
    if y == ty {
        format!("{wd} {d} {}", MONTHS[m as usize - 1])
    } else {
        format!("{wd} {d} {} {y}", MONTHS[m as usize - 1])
    }
}

/// Consecutive runs of the same local day in an already sorted selection:
/// (label, indices into `recs`).
pub fn group_by_day(recs: &[Recording], sel: &[usize], now: i64) -> Vec<(String, Vec<usize>)> {
    let today = now.div_euclid(DAY);
    let mut out: Vec<(i64, Vec<usize>)> = vec![];
    for &i in sel {
        let d = recs[i].day();
        match out.last_mut() {
            Some((ld, v)) if *ld == d => v.push(i),
            _ => out.push((d, vec![i])),
        }
    }
    out.into_iter().map(|(d, v)| (day_label(d, today), v)).collect()
}

/// "4:12", "1:02:03".
pub fn fmt_duration(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// "812 KB", "4.2 MB", "1.3 GB" (1000-based, like Android's Files).
pub fn fmt_size(b: u64) -> String {
    let f = b as f64;
    if b < 1_000 {
        format!("{b} B")
    } else if b < 1_000_000 {
        format!("{:.0} KB", f / 1e3)
    } else if b < 1_000_000_000 {
        format!("{:.1} MB", f / 1e6)
    } else {
        format!("{:.1} GB", f / 1e9)
    }
}

/// "14:05" from local epoch seconds.
pub fn fmt_clock(t: i64) -> String {
    let s = t.rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

/// Storage breakdown for the stacked bar. Buckets are exclusive: older than
/// 90 days wins, then contacts / unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Storage {
    pub total: u64,
    pub count: usize,
    pub contacts: u64,
    pub unknown: u64,
    pub old: u64,
}

pub fn is_old(r: &Recording, now: i64) -> bool {
    now - r.time > OLD_DAYS * DAY
}

pub fn storage(recs: &[Recording], now: i64) -> Storage {
    let mut s = Storage { count: recs.len(), ..Default::default() };
    for r in recs {
        s.total += r.size;
        if is_old(r, now) {
            s.old += r.size;
        } else if r.is_contact() {
            s.contacts += r.size;
        } else {
            s.unknown += r.size;
        }
    }
    s
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewSet {
    Old,
    ShortUnknown,
    Duplicates,
}

impl ReviewSet {
    pub const ALL: [ReviewSet; 3] = [ReviewSet::Old, ReviewSet::ShortUnknown, ReviewSet::Duplicates];
    pub fn label(self) -> &'static str {
        match self {
            ReviewSet::Old => "Older than 90 days",
            ReviewSet::ShortUnknown => "Strangers, under 1 min",
            ReviewSet::Duplicates => "Doubles (same call, two formats)",
        }
    }
}

/// Members of a review set (indices into `recs`). Only ever a proposal: the
/// user reviews it and deletion goes through the system trash request.
/// Duplicates: for each call recorded in several formats, every copy but the
/// one kept (preferring m4a, then wav, then amr; then the larger file).
pub fn review(recs: &[Recording], set: ReviewSet, now: i64) -> Vec<usize> {
    match set {
        ReviewSet::Old => (0..recs.len()).filter(|&i| is_old(&recs[i], now)).collect(),
        ReviewSet::ShortUnknown => {
            // Only what the name says is a call (a number or a time stamp)
            // with a known length: never voice memos, ringtones, unknowns.
            let call = |r: &Recording| !r.number.is_empty() || parse_any(&r.display_name).is_some_and(|g| g.time.is_some());
            (0..recs.len()).filter(|&i| !recs[i].is_contact() && recs[i].duration_ms > 0 && recs[i].duration_ms < SHORT_MS && call(&recs[i])).collect()
        }
        ReviewSet::Duplicates => {
            let mut calls: BTreeMap<(i64, &str), Vec<usize>> = BTreeMap::new();
            for (i, r) in recs.iter().enumerate() {
                if r.format.is_some() && parse_name(&r.display_name).is_some() {
                    calls.entry(r.call_key()).or_default().push(i);
                }
            }
            let mut out = vec![];
            for (_, mut v) in calls {
                if v.len() < 2 {
                    continue;
                }
                v.sort_by(|&a, &b| recs[a].format.cmp(&recs[b].format).then(recs[b].size.cmp(&recs[a].size)));
                out.extend_from_slice(&v[1..]);
            }
            out.sort_unstable();
            out
        }
    }
}

pub fn total_size(recs: &[Recording], idx: &[usize]) -> u64 {
    idx.iter().map(|&i| recs[i].size).sum()
}

/// Set (or with an empty/blank note, clear) a note in the persisted map.
/// Returns whether anything changed.
pub fn set_note(notes: &mut BTreeMap<String, String>, display_name: &str, note: &str) -> bool {
    let note = note.trim();
    if note.is_empty() {
        notes.remove(display_name).is_some()
    } else if notes.get(display_name).map(String::as_str) == Some(note) {
        false
    } else {
        notes.insert(display_name.to_string(), note.to_string());
        true
    }
}

/// Drop notes whose file is gone. Call only with a complete listing (never
/// while access is missing), or notes would be lost on a transient error.
pub fn prune_notes(notes: &mut BTreeMap<String, String>, recs: &[Recording]) -> bool {
    let before = notes.len();
    notes.retain(|k, _| recs.iter().any(|r| &r.display_name == k));
    notes.len() != before
}


// ---------- UI helpers (wave 2b) ----------

/// Folder the GrapheneOS Phone app writes to.
pub const FOLDER: &str = "Recordings/CallRecordings";
/// Remind (while Tang is open) at most this often.
pub const REMIND_EVERY: i64 = 30 * DAY;
/// Waveform buckets drawn in a playing row (design: 54 bars).
pub const WAVE_BARS: usize = 54;

/// "1 recording" / "143 recordings".
pub fn count_label(n: usize) -> String {
    if n == 1 { "1 recording".into() } else { format!("{n} recordings") }
}

/// Header subline: "143 recordings · 412 MB · Recordings/CallRecordings".
pub fn header_subline(recs: &[Recording]) -> String {
    let total: u64 = recs.iter().map(|r| r.size).sum();
    format!("{} · {} · {FOLDER}", count_label(recs.len()), fmt_size(total))
}

/// Lower-case day for inline text: "today", "yesterday", "Mon 20 Nov".
pub fn rel_day(day: i64, today: i64) -> String {
    match day_label(day, today).as_str() {
        "Today" => "today".into(),
        "Yesterday" => "yesterday".into(),
        s => s.into(),
    }
}

/// Second line of a main-search result: "call recording · 4:12 · today".
pub fn search_subtitle(r: &Recording, now: i64) -> String {
    format!("call on tape · {} · {}", fmt_duration(r.duration_ms), rel_day(r.day(), now.div_euclid(DAY)))
}

/// Row detail line: "+33 6 12 34 56 78 · 14:25", or "not in contacts · 11:02"
/// for a number without a contact (the number is already the title).
pub fn row_detail(r: &Recording) -> String {
    let who = if r.is_contact() {
        r.number.clone()
    } else if r.number.is_empty() {
        "number's hidin'".into()
    } else {
        "not in the gang".into()
    };
    format!("{who} · {}", fmt_clock(r.time))
}

/// Recordings for the main search (at least 2 characters), newest first, capped.
pub fn search_hits(recs: &[Recording], query: &str, max: usize) -> Vec<usize> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return vec![];
    }
    (0..recs.len()).filter(|&i| matches_query(&recs[i], q)).take(max).collect()
}

/// Whether Enter on a main-search query opens the "Call recordings" entry:
/// it is offered and either nothing else matched (`other_hits` false) or the
/// query names it outright ("call recordings", "recordings", ...).
pub fn entry_on_enter(query: &str, other_hits: bool) -> bool {
    let q = query.trim().to_lowercase();
    entry_matches(&q) && (!other_hits || ["call recordings", "recordings", "call recorder", "recorder"].contains(&q.as_str()))
}

/// Whether a main-search query should offer the "Call recordings" entry.
pub fn entry_matches(query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.chars().count() < 3 {
        return false;
    }
    ["call recordings", "recordings", "recorder", "call recorder"].iter().any(|k| k.starts_with(&q))
        || q.split_whitespace().all(|w| "call recordings".split(' ').any(|k| k.starts_with(w)))
}

/// Split `total` px among labels in proportion to their natural width
/// (chars × `char_w` + `pad`), with `gap` px between: never overflows.
pub fn split_widths(labels: &[&str], total: f32, gap: f32, char_w: f32, pad: f32) -> Vec<f32> {
    if labels.is_empty() {
        return vec![];
    }
    let nat: Vec<f32> = labels.iter().map(|l| l.chars().count() as f32 * char_w + pad).collect();
    let avail = (total - gap * (labels.len() - 1) as f32).max(0.0);
    let sum: f32 = nat.iter().sum();
    nat.iter().map(|n| n * avail / sum).collect()
}

/// Seek target for a scrub at `x` within a waveform `width` px wide.
pub fn scrub_ms(x: f32, width: f32, duration_ms: u64) -> u64 {
    if width <= 0.0 {
        return 0;
    }
    ((x / width).clamp(0.0, 1.0) as f64 * duration_ms as f64) as u64
}

/// 1× → 1.5× → 2× → 1×.
pub fn next_speed(s: f32) -> f32 {
    if s < 1.25 { 1.5 } else if s < 1.75 { 2.0 } else { 1.0 }
}

pub fn speed_label(s: f32) -> &'static str {
    if s < 1.25 { "1×" } else if s < 1.75 { "1.5×" } else { "2×" }
}

/// Resample decoded peaks to `n` bars (max per bar); empty input → flat bars.
pub fn resample(peaks: &[u8], n: usize) -> Vec<u8> {
    if peaks.is_empty() {
        return vec![24; n];
    }
    (0..n)
        .map(|k| {
            let a = k * peaks.len() / n;
            let b = ((k + 1) * peaks.len() / n).max(a + 1).min(peaks.len());
            peaks[a..b].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

/// The optional review reminder: on, something old to review, and not shown
/// (or acted on) in the last [`REMIND_EVERY`]. Only evaluated while Tang is open.
pub fn should_remind(enabled: bool, old_count: usize, last: i64, now: i64) -> bool {
    enabled && old_count > 0 && now - last >= REMIND_EVERY
}

#[cfg(test)]
mod tests {
    #[test]
    fn enter_opens_the_entry() {
        assert!(super::entry_on_enter("Call recordings", true));
        assert!(super::entry_on_enter("call rec", false));
        assert!(!super::entry_on_enter("call rec", true));
        assert!(!super::entry_on_enter("maps", false));
    }

    use super::*;

    fn t(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
        days_from_civil(y, mo, d) * DAY + h * 3600 + mi * 60 + s
    }

    fn rec(name: &str, contact: Option<&str>, dur_s: u64, size: u64) -> Recording {
        let p = parse_name(name).unwrap();
        Recording {
            uri: format!("content://media/{name}"),
            display_name: name.into(),
            number: p.number,
            time: p.time,
            duration_ms: dur_s * 1000,
            size,
            mime: "audio/mp4".into(),
            format: Some(p.format),
            contact_name: contact.map(String::from),
            direction: None,
            note: None,
            trashable: true,
        }
    }

    #[test]
    fn calendar_round_trips() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 11, 24), 20_781);
        for z in [-800_000, -1, 0, 59, 11_016, 20_781, 300_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
    }

    #[test]
    fn parses_names() {
        let p = parse_name("CallRecord_20261120-143005_+15551234567.m4a").unwrap();
        assert_eq!(p.time, t(2026, 11, 20, 14, 30, 5));
        assert_eq!(p.number, "+15551234567");
        assert_eq!(p.format, Format::M4a);
        assert_eq!(parse_name("CallRecord_20261120-143005_555.AMR").unwrap().format, Format::Amr);
        assert_eq!(parse_name("CallRecord_20261120-143005_555.wav").unwrap().format, Format::Wav);
        // Withheld number: no suffix.
        assert_eq!(parse_name("CallRecord_20261120-143005.m4a").unwrap().number, "");
        for bad in [
            "CallRecord_20261120-143005_555.mp3",
            "Record_20261120-143005_555.m4a",
            "CallRecord_2026112-143005_555.m4a",
            "CallRecord_20261320-143005_555.m4a",
            "CallRecord_20261120-253005_555.m4a",
            "CallRecord_20261120_143005_555.m4a",
            "CallRecord_20261120-143005_555",
        ] {
            assert!(parse_name(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn page_availability() {
        assert!(page_available(true, false, 0));
        assert!(!page_available(false, false, 3));
        assert!(!page_available(false, true, 0));
        assert!(page_available(false, true, 1));
    }

    #[test]
    fn parses_vendor_names() {
        let g = |n: &str| parse_any(n).unwrap();
        // GrapheneOS goes through parse_name.
        let p = g("CallRecord_20261120-143005_+15551234567.m4a");
        assert_eq!((p.time, p.number.as_str(), p.name), (Some(t(2026, 11, 20, 14, 30, 5)), "+15551234567", None));
        // Samsung: name or number, yyMMdd_HHmmss.
        let p = g("Call recording Ada Lovelace_261120_143005.m4a");
        assert_eq!((p.time, p.number.as_str(), p.name.as_deref()), (Some(t(2026, 11, 20, 14, 30, 5)), "", Some("Ada Lovelace")));
        let p = g("Call recording +1 555-010-4477_261120_143005.m4a");
        assert_eq!((p.number.as_str(), p.name), ("+1 555-010-4477", None));
        // Oppo / OnePlus: number_yyyyMMddHHmmss, name@number_yyMMdd_HHmmss.
        let p = g("+15550104477_20261120143005.amr");
        assert_eq!((p.time, p.number.as_str(), p.format), (Some(t(2026, 11, 20, 14, 30, 5)), "+15550104477", Some(Format::Amr)));
        let p = g("Ada@+15550104477_261120_143005.m4a");
        assert_eq!((p.number.as_str(), p.name.as_deref()), ("+15550104477", Some("Ada")));
        let p = g("Grace Hopper_20261120143005.aac");
        assert_eq!((p.name.as_deref(), p.format), (Some("Grace Hopper"), Some(Format::Aac)));
        // Xiaomi: name(number)_yyyyMMddHHmmss.mp3.
        let p = g("Ada(+15550104477)_20261120143005.mp3");
        assert_eq!((p.time, p.number.as_str(), p.name.as_deref(), p.format), (Some(t(2026, 11, 20, 14, 30, 5)), "+15550104477", Some("Ada"), Some(Format::Mp3)));
        let p = g("15550104477(15550104477)_20261120143005.mp3");
        assert_eq!((p.number.as_str(), p.name), ("15550104477", None));
        // No stamp, no phone-only name: no number (dates, memo counters).
        let p = g("rec call 5550104477 final.m4a");
        assert_eq!((p.time, p.number.as_str()), (None, ""));
        assert_eq!(g("Recording_20240101.m4a").number, "");
        assert_eq!(g("memo 12.ogg").number, "");
        // Bad dates don't count as stamps; non-audio is rejected.
        assert_eq!(g("x_20261340143005.m4a").time, None);
        assert!(parse_any("notes.txt").is_none());
        assert!(parse_any("CallRecord_20261120-143005_555.mp3").is_some());
    }

    /// Same vectors as the Java parser (Recordings.parseName).
    #[test]
    fn shared_name_vectors() {
        for line in include_str!("rec_name_vectors.tsv").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let c: Vec<&str> = line.split('\t').collect();
            let got = parse_any(c[0]);
            if c[2] == "-" {
                assert!(got.is_none(), "{line}");
                continue;
            }
            let g = got.unwrap_or_else(|| panic!("{line}"));
            assert_eq!((g.number.as_str(), g.time.is_some()), (c[1], c[2] == "1"), "{line}");
        }
    }

    #[test]
    fn short_unknown_skips_non_calls() {
        let now = t(2026, 11, 24, 12, 0, 0);
        let any = |name: &str, dur_s: u64| {
            let mut r = rec("CallRecord_20261121-120000_2.m4a", None, dur_s, 1);
            r.display_name = name.into();
            r.number = parse_any(name).unwrap().number;
            r
        };
        let recs = vec![
            any("Recording_20240101.m4a", 10),
            any("CallRecord_20261121-120000_2.m4a", 0), // unknown length
            any("Grace_20261120143005.aac", 10),
        ];
        assert_eq!(review(&recs, ReviewSet::ShortUnknown, now), vec![2]);
    }

    #[test]
    fn decodes_bridge_listing() {
        let row = |uri: &str, name: &str, ms: &str, contact: &str, dir: &str| {
            [uri, name, "1000", "65000", "audio/mp4", "1700000000123", ms, contact, dir, ""].join(&SEP.to_string())
        };
        let flat = [
            row("u1", "CallRecord_20261120-143005_555.m4a", "1", "Ada", "i"),
            row("u2", "CallRecord_20261121-090000_777.amr", "0", "", "x"),
            row("u3", "voice memo.m4a", "1", "", "o"),
        ]
        .join(&SEP.to_string());
        let mut notes = BTreeMap::new();
        notes.insert("CallRecord_20261120-143005_555.m4a".to_string(), "landlord".to_string());
        let r = decode(&flat, &notes);
        assert_eq!(r.len(), 3);
        // Newest first; the unparsable one falls back to its timestamp (2023).
        assert_eq!(r[0].uri, "u2");
        assert!(!r[0].trashable);
        assert_eq!(r[0].direction, None);
        assert_eq!(r[1].contact_name.as_deref(), Some("Ada"));
        assert_eq!(r[1].direction, Some(Direction::In));
        assert_eq!(r[1].note.as_deref(), Some("landlord"));
        assert_eq!(r[1].duration_ms, 65_000);
        assert_eq!(r[2].time, 1_700_000_000);
        assert_eq!(r[2].number, "");
        assert_eq!(r[2].format, Some(Format::M4a));
        assert_eq!(r[2].title(), "Stranger");
        assert!(decode("", &notes).is_empty());
    }

    #[test]
    fn filters_and_search() {
        let mut a = rec("CallRecord_20261120-143005_+1 555-123-4567.m4a", Some("Ada Lovelace"), 700, 10);
        a.note = Some("Lease renewal".into());
        let b = rec("CallRecord_20261121-090000_0800111222.m4a", None, 20, 10);
        let recs = vec![a, b];
        assert_eq!(select(&recs, Filter::All, ""), vec![0, 1]);
        assert_eq!(select(&recs, Filter::Contacts, ""), vec![0]);
        assert_eq!(select(&recs, Filter::Unknown, ""), vec![1]);
        assert_eq!(select(&recs, Filter::Long, ""), vec![0]);
        assert_eq!(select(&recs, Filter::All, "ada"), vec![0]);
        assert_eq!(select(&recs, Filter::All, "LEASE"), vec![0]);
        assert_eq!(select(&recs, Filter::All, "5551234"), vec![0]); // digits ignore separators
        assert_eq!(select(&recs, Filter::All, "0800"), vec![1]);
        assert_eq!(select(&recs, Filter::Contacts, "0800"), Vec::<usize>::new());
        assert_eq!(select(&recs, Filter::All, "  "), vec![0, 1]);
    }

    #[test]
    fn day_labels_and_groups() {
        let today = days_from_civil(2026, 11, 24);
        assert_eq!(day_label(today, today), "Today");
        assert_eq!(day_label(today - 1, today), "Yesterday");
        assert_eq!(day_label(days_from_civil(2026, 11, 20), today), "Fri 20 Nov");
        assert_eq!(day_label(days_from_civil(2023, 11, 20), today), "Mon 20 Nov 2023");
        let mut recs = vec![
            rec("CallRecord_20261124-080000_1.m4a", None, 1, 1),
            rec("CallRecord_20261123-235959_2.m4a", None, 1, 1),
            rec("CallRecord_20261124-120000_3.m4a", None, 1, 1),
            rec("CallRecord_20261120-120000_4.m4a", None, 1, 1),
        ];
        sort_newest_first(&mut recs);
        let sel = select(&recs, Filter::All, "");
        let g = group_by_day(&recs, &sel, t(2026, 11, 24, 18, 0, 0));
        let labels: Vec<_> = g.iter().map(|(l, v)| (l.as_str(), v.len())).collect();
        assert_eq!(labels, vec![("Today", 2), ("Yesterday", 1), ("Fri 20 Nov", 1)]);
        assert_eq!(recs[g[0].1[0]].number, "3");
    }

    #[test]
    fn formatting() {
        assert_eq!(fmt_duration(252_000), "4:12");
        assert_eq!(fmt_duration(3_723_000), "1:02:03");
        assert_eq!(fmt_duration(999), "0:00");
        assert_eq!(fmt_size(812_000), "812 KB");
        assert_eq!(fmt_size(4_200_000), "4.2 MB");
        assert_eq!(fmt_size(12), "12 B");
        assert_eq!(fmt_clock(t(2026, 1, 1, 14, 5, 59)), "14:05");
    }

    #[test]
    fn storage_and_review_sets() {
        let now = t(2026, 11, 24, 12, 0, 0);
        let recs = vec![
            rec("CallRecord_20261120-120000_1.m4a", Some("Ada"), 5, 100), // contact, short but known
            rec("CallRecord_20261121-120000_2.m4a", None, 10, 20),        // short unknown
            rec("CallRecord_20261121-120000_2.amr", None, 10, 5),         // its duplicate
            rec("CallRecord_20260101-120000_3.m4a", None, 900, 1000),     // old
            rec("CallRecord_20261122-120000_4.wav", None, 60, 50),
        ];
        let s = storage(&recs, now);
        assert_eq!(s, Storage { total: 1175, count: 5, contacts: 100, unknown: 75, old: 1000 });
        assert_eq!(review(&recs, ReviewSet::Old, now), vec![3]);
        assert_eq!(review(&recs, ReviewSet::ShortUnknown, now), vec![1, 2]);
        assert_eq!(review(&recs, ReviewSet::Duplicates, now), vec![2]); // m4a kept
        assert_eq!(total_size(&recs, &[1, 2]), 25);
        // Exactly 90 days is not "older than".
        let mut edge = recs[0].clone();
        edge.time = now - OLD_DAYS * DAY;
        assert!(!is_old(&edge, now));
    }

    #[test]
    fn notes_persist_by_name() {
        let mut notes = BTreeMap::new();
        assert!(set_note(&mut notes, "a.m4a", "  hi "));
        assert!(!set_note(&mut notes, "a.m4a", "hi"));
        assert_eq!(notes["a.m4a"], "hi");
        assert!(set_note(&mut notes, "b.m4a", "x"));
        let recs = vec![rec("CallRecord_20261120-120000_1.m4a", None, 1, 1)];
        assert!(set_note(&mut notes, "CallRecord_20261120-120000_1.m4a", "keep"));
        assert!(prune_notes(&mut notes, &recs));
        assert_eq!(notes.len(), 1);
        assert!(set_note(&mut notes, "CallRecord_20261120-120000_1.m4a", ""));
        assert!(notes.is_empty());
    }

    #[test]
    fn ui_helpers() {
        assert_eq!(count_label(1), "1 recording");
        assert_eq!(count_label(143), "143 recordings");
        let today = days_from_civil(2026, 11, 24);
        assert_eq!(rel_day(today, today), "today");
        assert_eq!(rel_day(today - 1, today), "yesterday");
        assert_eq!(rel_day(days_from_civil(2026, 11, 20), today), "Fri 20 Nov");
        let w = split_widths(&["1.5×", "Share", "Open in…", "Note", "Delete"], 352.0, 4.0, 7.0, 16.0);
        assert_eq!(w.len(), 5);
        assert!((w.iter().sum::<f32>() + 16.0 - 352.0).abs() < 0.01);
        assert!(w[2] > w[1] && w[1] > w[3]);
        assert_eq!(scrub_ms(50.0, 100.0, 1000), 500);
        assert_eq!(scrub_ms(-5.0, 100.0, 1000), 0);
        assert_eq!(scrub_ms(500.0, 100.0, 1000), 1000);
        assert_eq!(next_speed(1.0), 1.5);
        assert_eq!(next_speed(1.5), 2.0);
        assert_eq!(next_speed(2.0), 1.0);
        assert_eq!(speed_label(1.5), "1.5×");
        assert_eq!(resample(&[1, 9, 3, 4], 2), vec![9, 4]);
        assert_eq!(resample(&[5], 3), vec![5, 5, 5]);
        assert_eq!(resample(&[], 2).len(), 2);
        assert!(should_remind(true, 3, 0, REMIND_EVERY));
        assert!(!should_remind(true, 3, 10, REMIND_EVERY));
        assert!(!should_remind(false, 3, 0, REMIND_EVERY));
        assert!(!should_remind(true, 0, 0, REMIND_EVERY));
        assert!(entry_matches("call rec"));
        assert!(entry_matches("recor"));
        assert!(!entry_matches("ca"));
        assert!(!entry_matches("calendar"));
    }

    #[test]
    fn search_rows() {
        let now = t(2026, 11, 24, 18, 0, 0);
        let a = rec("CallRecord_20261124-142500_+33612345678.m4a", Some("Alice Moreau"), 252, 1_000_000);
        let b = rec("CallRecord_20261124-110200_+15550104477.m4a", None, 48, 190_000);
        assert_eq!(search_subtitle(&a, now), "call on tape · 4:12 · today");
        assert_eq!(row_detail(&a), "+33612345678 · 14:25");
        assert_eq!(row_detail(&b), "not in the gang · 11:02");
        let recs = vec![a, b];
        assert_eq!(search_hits(&recs, "alice", 5), vec![0]);
        assert_eq!(search_hits(&recs, "a", 5), Vec::<usize>::new());
        assert_eq!(search_hits(&recs, "4477", 5), vec![1]);
        assert!(header_subline(&recs).starts_with("2 recordings · 1.2 MB · Recordings/CallRecordings"));
    }
}
