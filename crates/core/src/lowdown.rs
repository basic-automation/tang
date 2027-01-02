//! The Lowdown (Phase 6+9): what the two lowdown lines say, from facts the
//! platform layer gathers while home is visible. Pure; no clock, no I/O.

/// Minutes since local midnight is enough resolution; days are counted from
/// an arbitrary epoch so "tomorrow" comparisons work across midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instant {
    /// Unix seconds (local wall clock already applied by the caller).
    pub secs: i64,
}

impl Instant {
    pub fn minutes_until(self, later: Instant) -> i64 {
        (later.secs - self.secs).div_euclid(60)
    }
}

/// Attendee status from CalendarContract ATTENDEE_STATUS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfStatus {
    None,
    Accepted,
    Declined,
    Tentative,
    Cancelled,
}

impl SelfStatus {
    /// True for statuses that should be filtered out.
    pub fn is_rejected(self) -> bool {
        matches!(self, SelfStatus::Declined | SelfStatus::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub title: String,
    pub start: Instant,
    /// Preformatted "13:00 – 13:30" by the platform (locale-aware).
    pub time_range: String,
    pub location: Option<String>,
    /// CalendarContract event id, for the tap.
    pub id: i64,
    /// Source calendar colour (0xRRGGBB), drawn on the lowdown's calendar glyph.
    pub colour: Option<u32>,
    // Phase 9 additions:
    /// Event end (None for all-day).
    pub end: Option<Instant>,
    pub all_day: bool,
    /// Calendar source id ("dev-{calendarContractId}" or "ics-{n}").
    pub calendar_id: String,
    pub self_status: SelfStatus,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    /// Minutes until full, when the platform knows (API 28+).
    pub full_in_min: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    /// Preformatted temperature, e.g. "14°".
    pub temp: String,
    pub glyph: WeatherGlyph,
    /// Age of the cached value in minutes.
    pub age_min: u32,
    /// Phase 9 weather turn: the first wet hour later today (local hour 0–23, its sky), when the
    /// sky now is dry. Drives the WeatherTurn candidate ("Rain at 5").
    pub turn: Option<(u8, WeatherGlyph)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherGlyph {
    Clear,
    Cloud,
    Rain,
    Snow,
    Fog,
    Storm,
}

/// Everything the lowdown knows right now.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub now: Instant,
    /// Preformatted "Fri, Nov 23".
    pub date: String,
    /// Preformatted short date for narrow lowdowns, "Fri 23".
    pub date_short: String,
    /// Preformatted long date for roomy lowdowns, "Monday, November 30th".
    pub date_long: String,
    /// Next event, if any (Phase 6 compat; populated alongside `day`).
    pub event: Option<Event>,
    /// Today + tomorrow events (timed and all-day), sorted by start time.
    /// Phase 9 primary source. Rejected events (declined/cancelled) filtered.
    pub day: Vec<Event>,
    /// Next alarm and its formatted time ("07:00").
    pub alarm: Option<(Instant, String)>,
    pub battery: Option<Battery>,
    pub weather: Option<Weather>,
}

/// Next event accessor (Phase 6 compat): the soonest non-ended timed event.
impl Facts {
    /// Phase 9 bridge: the production feed fills only `event` (the Java side emits
    /// one event line at a time and the parser never touches `day`), while tests fill
    /// both. When `day` is empty, ranking treats a lone `event` as part of the day.
    pub fn day_events(&self) -> &[Event] {
        if !self.day.is_empty() {
            &self.day
        } else {
            match &self.event {
                Some(e) => std::slice::from_ref(e),
                None => &[],
            }
        }
    }

    pub fn next(&self) -> Option<&Event> {
        self.day_events()
            .iter()
            .find(|e| !e.all_day && e.end.map_or(true, |end| end.secs > self.now.secs))
    }
    pub fn next_event(&self) -> Option<Event> {
        self.next().cloned()
    }
}

/// A ranked candidate for the lowdown.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub kind: CandidateKind,
    pub score: f64,
    pub headline: String,
    pub line2: String,
    pub tap: Tap,
    /// The factors behind `score`, so a Rhai script (`lowdown_script`) can re-score it.
    pub feat: Feat,
}

/// Score inputs for one candidate: `score = base × urgency × moment × adj`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Feat {
    pub base: f64,
    pub urgency: f64,
    pub moment: f64,
    /// Seen penalty × sim bonus.
    pub adj: f64,
    /// Minutes until the event/alarm starts, when urgency came from it.
    pub t_until: Option<i64>,
}

impl Feat {
    pub fn score(&self) -> f64 { self.base * self.urgency * self.moment * self.adj }
}

fn feat(kind: CandidateKind, urgency: f64, moment: f64, adj: f64, t_until: Option<i64>) -> Feat {
    Feat { base: base_score(kind), urgency, moment, adj, t_until }
}

impl CandidateKind {
    pub const ALL: [CandidateKind; 13] = [
        CandidateKind::NextUp, CandidateKind::Now, CandidateKind::LeaveBy, CandidateKind::DayBrief,
        CandidateKind::Between, CandidateKind::Tomorrow, CandidateKind::AllDay, CandidateKind::Clash,
        CandidateKind::Related, CandidateKind::Alarm, CandidateKind::Battery,
        CandidateKind::WeatherTurn, CandidateKind::Date,
    ];
    pub fn name(self) -> &'static str {
        match self {
            CandidateKind::Now => "Now",
            CandidateKind::NextUp => "NextUp",
            CandidateKind::LeaveBy => "LeaveBy",
            CandidateKind::Clash => "Clash",
            CandidateKind::DayBrief => "DayBrief",
            CandidateKind::Alarm => "Alarm",
            CandidateKind::Between => "Between",
            CandidateKind::Related => "Related",
            CandidateKind::Tomorrow => "Tomorrow",
            CandidateKind::Battery => "Battery",
            CandidateKind::AllDay => "AllDay",
            CandidateKind::WeatherTurn => "WeatherTurn",
            CandidateKind::Date => "Date",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateKind {
    NextUp,
    Now,
    LeaveBy,
    DayBrief,
    Between,
    Tomorrow,
    AllDay,
    Clash,
    Related,
    Alarm,
    Battery,
    WeatherTurn,
    Date,
}

/// Inputs the rank function needs beyond `Facts`.
#[derive(Debug, Clone, Default)]
pub struct Signals {
    /// Leave-by buffer in minutes: 0 / 10 / 15 / 30.
    pub leave_buffer_min: i64,
    /// Event ids or UIDs that were shown 3+ opens without a tap — penalised.
    pub seen_ids: Vec<String>,
    /// How many times each seen id was shown. Use 1/2/3+.
    pub seen_count: usize,
    /// Minutes since the penalised event was last shown, when the caller knows it.
    /// The −50% penalty expires after `SCORE_TABLE.seen_penalty_min` (2 h); None
    /// means unknown age and the penalty applies as before.
    pub seen_age_min: Option<i64>,
    /// Similarity bonus (0–20%), 0 when smart is off.
    pub sim_bonus_pct: f64,
    /// Optional similarity scores per event (by event id).
    pub similarity: Vec<(i64, f64)>,
    /// Time-of-day moment factor overrides (testing/clocks).
    pub moment_override: Option<f64>,
    /// "Not this thang" mutes for today ([`mute_key`]); muted candidates are dropped.
    pub muted: Vec<MuteKey>,
    /// Evening look-ahead hour (None: 19).
    pub evening_hour: Option<i64>,
    /// Smart picks: event id → related read count (smart cache, events in the next 4 h).
    pub related: Vec<(i64, usize)>,
    /// Smart picks: a Digest read is ready for the Between gap.
    pub between_pick: bool,
    /// Event notes (opt-in): event id → first line of its description. Never stored or logged.
    pub notes: Vec<(i64, String)>,
    /// Notification text (opt-in): "3 from Sam before standup". Never stored or logged.
    pub notif_line: Option<String>,
}

const NOTE_MAX: usize = 40;

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max { return s.to_owned() }
    format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end())
}

/// An event description's first non-empty line, clipped for line 2 ("Grab the deck").
pub fn note_of(desc: &str) -> Option<String> {
    desc.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| clip(l, NOTE_MAX))
}

/// The notification line from per-app (count, newest title) summaries: the busiest app's sender,
/// "3 from Sam", plus "before <event>" when the next event starts within the hour.
pub fn notif_line(apps: &[(u32, String)], next: Option<&Event>, now: Instant) -> Option<String> {
    let (n, who) = apps.iter().filter(|(n, t)| *n > 0 && !t.trim().is_empty()).max_by_key(|(n, _)| *n)?;
    let mut s = format!("{n} from {}", clip(who, 20));
    if let Some(e) = next.filter(|e| (0..=60).contains(&now.minutes_until(e.start))) {
        s.push_str(&format!(" before {}", clip(&e.title.to_lowercase(), 20)));
    }
    Some(s)
}

/// Lowdown settings (ROADMAP Phase 9 › Settings sheet), stored in `layout.toml [lowdown]`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LowdownPrefs {
    /// "Your day in the lowdown": rank today's whole day; off = Phase 6 (next event only).
    pub day: bool,
    /// "Mornin' brief": the day brief ("3 thangs today").
    pub morning: bool,
    /// "Evenin' look-ahead": tomorrow's first thang from this hour (0 = off).
    pub evening_hour: u8,
    /// "Leave-by buffer" in minutes: 0 / 10 / 15 / 30.
    pub leave_buffer_min: u8,
    /// "Smart picks": related reads and the Between pick (needs smart topics).
    pub smart: bool,
    /// "Event notes": read event DESCRIPTION, in memory only (decision 3). Off by default.
    pub descriptions: bool,
    /// "Notification text": "3 from Sam before standup", in memory only. Off by default.
    pub notifications: bool,
    /// "Screen-off reminders": one exact alarm + a notification for the next leave-by/start. Off by default.
    pub screen_off: bool,
}

impl Default for LowdownPrefs {
    fn default() -> Self {
        LowdownPrefs { day: true, morning: true, evening_hour: 19, leave_buffer_min: 10, smart: true, descriptions: false, notifications: false, screen_off: false }
    }
}

pub const LEAVE_BUFFERS: [u8; 4] = [0, 10, 15, 30];
pub const EVENING_HOURS: [u8; 5] = [0, 18, 19, 20, 21];

impl LowdownPrefs {
    /// Apply the prefs to ranking signals and facts.
    pub fn apply(&self, f: &mut Facts, s: &mut Signals) {
        if !self.day {
            f.day.retain(|e| f.event.as_ref().is_some_and(|n| n.id == e.id));
        }
        if !self.morning {
            s.muted.push(MuteKey::Kind("DayBrief"));
        }
        if self.evening_hour == 0 {
            s.muted.push(MuteKey::Kind("Tomorrow"));
        } else {
            s.evening_hour = Some(self.evening_hour as i64);
        }
        s.leave_buffer_min = self.leave_buffer_min as i64;
    }
}

/// What a "Not this thang" mute matches: every candidate for one event, or one
/// non-event kind ("Battery", "Alarm", …). The date fallback is never muted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MuteKey {
    Event(i64),
    Kind(&'static str),
}

/// The mute that silences `c`, or None for the date fallback.
pub fn mute_key(c: &Candidate) -> Option<MuteKey> {
    match (&c.tap, c.kind) {
        (_, CandidateKind::Date) => None,
        (Tap::Event(id), _) => Some(MuteKey::Event(*id)),
        (_, k) => Some(MuteKey::Kind(k.name())),
    }
}

/// Kind name back to its `&'static str` (for mutes read from disk).
pub fn kind_name(s: &str) -> Option<&'static str> {
    CandidateKind::ALL.iter().map(|k| k.name()).find(|n| *n == s)
}

// ----------------------------------------------------------------
// Score table — all constants in one public const.
// ----------------------------------------------------------------

/// Every score constant in one place, with unit tests pinning values.
pub struct ScoreTable {
    /// Base score per kind.
    pub base: [(&'static str, f64); 13],
    /// Urgency ramp window in minutes.
    pub urgency_window_min: i64,
    /// Minutes past start that urgency drops to 0.
    pub urgency_decay_after_start: i64,
    /// Seen penalty: shown ≥ this many times without tap → −seen_penalty_fraction.
    pub seen_threshold: u32,
    pub seen_penalty_fraction: f64,
    /// Seen penalty duration in minutes.
    pub seen_penalty_min: i64,
    /// Sim bonus cap fraction.
    pub sim_max_fraction: f64,
    /// Moment factor by hour ranges (start_hour, end_hour, factor).
    pub moment_table: [(i64, i64, f64); 4],
}

/// The one score table. Unit tests pin every constant.
pub const SCORE_TABLE: ScoreTable = ScoreTable {
    base: [
        ("Now", 110.0),
        ("NextUp", 100.0),
        ("LeaveBy", 90.0),
        ("Clash", 70.0),
        ("DayBrief", 50.0),
        ("Alarm", 45.0),
        ("Between", 40.0),
        ("Related", 35.0),
        ("Tomorrow", 30.0),
        ("Battery", 25.0),
        ("AllDay", 20.0),
        ("WeatherTurn", 15.0),
        ("Date", 10.0),
    ],
    urgency_window_min: 90,
    urgency_decay_after_start: 10,
    seen_threshold: 3,
    seen_penalty_fraction: 0.5,
    seen_penalty_min: 120,
    sim_max_fraction: 0.2,
    moment_table: [
        (5, 12, 1.0),  // morning peak
        (12, 18, 0.8), // afternoon
        (18, 22, 0.5), // evening
        (22, 30, 0.3), // night (use 30 to cover 22-24 + 0-5)
    ],
};

/// Look up a base score by kind.
pub fn base_score(kind: CandidateKind) -> f64 {
    SCORE_TABLE
        .base
        .iter()
        .find(|(name, _)| {
            name == &match kind {
                CandidateKind::Now => "Now",
                CandidateKind::NextUp => "NextUp",
                CandidateKind::LeaveBy => "LeaveBy",
                CandidateKind::Clash => "Clash",
                CandidateKind::DayBrief => "DayBrief",
                CandidateKind::Alarm => "Alarm",
                CandidateKind::Between => "Between",
                CandidateKind::Related => "Related",
                CandidateKind::Tomorrow => "Tomorrow",
                CandidateKind::Battery => "Battery",
                CandidateKind::AllDay => "AllDay",
                CandidateKind::WeatherTurn => "WeatherTurn",
                CandidateKind::Date => "Date",
            }
        })
        .map(|(_, v)| *v)
        .unwrap_or(0.0)
}

/// Urgency factor: ramps from 0 at `window` min before, peaks at start,
/// stays at 1.0 for `decay` min after start, then drops to 0.
pub fn urgency(t_until: i64, window: i64, decay: i64) -> f64 {
    if t_until < -decay {
        return 0.0;
    }
    if t_until <= 0 {
        return 1.0;
    }
    if t_until >= window {
        return 0.0;
    }
    1.0 - (t_until as f64 / window as f64)
}

/// Moment factor: time-of-day multiplier from the table.
pub fn moment(hour: i64, table: &[(i64, i64, f64)]) -> f64 {
    for &(start, end, factor) in table.iter() {
        if hour >= start && hour < end {
            return factor;
        }
    }
    0.3 // default night
}

// ----------------------------------------------------------------
// Ranking engine
// ----------------------------------------------------------------

/// Apply seen-penalty and sim-bonus adjustments to an event-based score.
fn score_adjustment(e_id: i64, s: &Signals) -> f64 {
    let mut factor = 1.0;
    // Seen penalty: event shown ≥ threshold times without tap → −seen_penalty_fraction.
    if s.seen_count >= SCORE_TABLE.seen_threshold as usize
        && s.seen_ids.iter().any(|id| id == &e_id.to_string())
    {
        // −50% *for 2 h* (SCORE_TABLE.seen_penalty_min): once the caller reports a
        // known age at or beyond that, the penalty has expired. Unknown age keeps
        // the conservative behaviour (penalty applies).
        let expired = s
            .seen_age_min
            .is_some_and(|age| age >= SCORE_TABLE.seen_penalty_min);
        if !expired {
            factor *= 1.0 - SCORE_TABLE.seen_penalty_fraction;
        }
    }
    // Similarity bonus: capped at sim_max_fraction; 0 when smart is off (sim_bonus_pct == 0).
    if s.sim_bonus_pct > 0.0 {
        if let Some(&(_, sim)) = s.similarity.iter().find(|(id, _)| *id == e_id) {
            factor *= 1.0 + sim.min(SCORE_TABLE.sim_max_fraction);
        }
    }
    factor
}

/// Build the scored candidate list from facts and signals.
pub fn rank(f: &Facts, s: &Signals) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let hour = f.now.secs.div_euclid(3600).rem_euclid(24);
    let moment_factor = s
        .moment_override
        .unwrap_or_else(|| moment(hour, &SCORE_TABLE.moment_table));

    // Day boundaries for local wall-clock date partitioning
    let secs_into_day = f.now.secs.rem_euclid(86400);
    let today_start = Instant {
        secs: f.now.secs - secs_into_day,
    };
    let tomorrow_start = Instant {
        secs: today_start.secs + 86400,
    };

    // --- Calendar-event candidates within the window ---
    // Only events within EVENT_WINDOW_MIN generate NextUp/Now/LeaveBy.
    // Events beyond that contribute to DayBrief (a single morning brief for today only).
    let timed_events: Vec<&Event> = f
        .day_events()
        .iter()
        .filter(|e| !e.all_day && !e.self_status.is_rejected())
        .collect();
    let future_timed: Vec<&Event> = timed_events
        .iter()
        .filter(|e| {
            let since_end = e
                .end
                .map(|end| f.now.minutes_until(end))
                .unwrap_or(i64::MAX);
            since_end >= 0
        })
        .map(|e| *e)
        .collect();
    // Today's future timed events (not tomorrow)
    let today_timed: Vec<&Event> = future_timed
        .iter()
        .filter(|e| e.start.secs >= today_start.secs && e.start.secs < tomorrow_start.secs)
        .map(|e| *e)
        .collect();
    let soon: Vec<&Event> = today_timed
        .iter()
        .filter(|e| {
            let m = f.now.minutes_until(e.start);
            (0..=EVENT_WINDOW_MIN).contains(&m) || m <= 0
        })
        .map(|e| *e)
        .collect();

    for e in &soon {
        let t_until = f.now.minutes_until(e.start);
        let since_end = e.end.map(|end| f.now.minutes_until(end)).unwrap_or(0);

        // Clash: overlapping accepted events within the soon list
        if !e.all_day && soon.len() > 1 {
            let clash_count = soon
                .iter()
                .filter(|o| o.id != e.id)
                .filter(|o| {
                    let o_start = f.now.minutes_until(o.start);
                    let o_end = o
                        .end
                        .map(|end| f.now.minutes_until(end))
                        .unwrap_or(o_start + 60);
                    let e_end = e
                        .end
                        .map(|end| f.now.minutes_until(end))
                        .unwrap_or(t_until + 60);
                    t_until < o_end && o_start < e_end
                })
                .count();
            if clash_count > 0 {
                let headline = format!("{} & {} more clash", e.title, clash_count);
                let line2 = format!("{} · {}", e.range(), e.location.as_deref().unwrap_or(""));
                let ft = feat(CandidateKind::Clash, urgency(
                    t_until,
                    SCORE_TABLE.urgency_window_min,
                    SCORE_TABLE.urgency_decay_after_start,
                ), moment_factor, score_adjustment(e.id, s), Some(t_until));
                let score = ft.score();
                out.push(Candidate {
                    kind: CandidateKind::Clash,
                    score,
                    feat: ft,
                    headline,
                    line2: line2.trim().to_string(),
                    tap: Tap::Event(e.id),
                });
                continue;
            }
        }

        // Has location and within leave-by buffer?
        let is_leave_by = e.location.as_ref().is_some_and(|l| !l.is_empty())
            && s.leave_buffer_min > 0
            && t_until > 0
            && t_until <= s.leave_buffer_min;

        let kind = if since_end < 0 {
            // already ended — skip (handled by the filter, but be safe)
            continue;
        } else if t_until <= 0 {
            CandidateKind::Now
        } else if is_leave_by {
            CandidateKind::LeaveBy
        } else {
            CandidateKind::NextUp
        };

        let ft = feat(kind, urgency(
                t_until,
                SCORE_TABLE.urgency_window_min,
                SCORE_TABLE.urgency_decay_after_start,
            ), moment_factor, score_adjustment(e.id, s), Some(t_until));
        let score = ft.score();

        match kind {
            CandidateKind::Now => {
                let next = soon
                    .iter()
                    .filter(|o| o.id != e.id && f.now.minutes_until(o.start) > 0)
                    .min_by_key(|o| f.now.minutes_until(o.start));
                let line2 = next
                    .map(|n| format!("then {} at {}", n.title, n.range()))
                    .unwrap_or_else(|| String::new());
                out.push(Candidate {
                    kind,
                    score,
                    feat: ft,
                    headline: format!("{} now", e.title),
                    line2,
                    tap: Tap::Event(e.id),
                });
            }
            CandidateKind::NextUp if t_until == 0 => {
                out.push(Candidate {
                    kind,
                    score,
                    feat: ft,
                    headline: format!("{} now", e.title),
                    line2: format!("{} · {}", e.range(), e.location.as_deref().unwrap_or(""))
                        .trim()
                        .to_string(),
                    tap: Tap::Event(e.id),
                });
            }
            CandidateKind::NextUp => {
                out.push(Candidate {
                    kind,
                    score,
                    feat: ft,
                    headline: format!("{} in {} min", e.title, t_until),
                    line2: format!("{} · {}", e.range(), e.location.as_deref().unwrap_or(""))
                        .trim()
                        .to_string(),
                    tap: Tap::Event(e.id),
                });
            }
            CandidateKind::LeaveBy => {
                let leave_time = e.start.secs - s.leave_buffer_min * 60;
                let leave_instant = Instant { secs: leave_time };
                let line2 = format!(
                    "Leave by {} · {}",
                    hhmm(leave_instant),
                    e.location.as_deref().unwrap_or("")
                );
                out.push(Candidate {
                    kind,
                    score,
                    feat: ft,
                    headline: format!("{} in {} min", e.title, t_until),
                    line2: line2.trim().to_string(),
                    tap: Tap::Event(e.id),
                });
            }
            _ => {}
        }
    }

    // --- All-day event candidates ---
    for e in f
        .day_events()
        .iter()
        .filter(|e| e.all_day && !e.self_status.is_rejected())
    {
        let t_until = f.now.minutes_until(e.start);
        let is_today_or_tomorrow = t_until >= -1440 && t_until <= 1440;
        if !is_today_or_tomorrow {
            continue;
        }
        let ft = feat(CandidateKind::AllDay, 1.0, moment_factor, score_adjustment(e.id, s), None);
        let score = ft.score();
        out.push(Candidate {
            kind: CandidateKind::AllDay,
            score,
            feat: ft,
            headline: String::new(),
            line2: format!("All day: {}", e.title),
            tap: Tap::Event(e.id),
        });
    }

    // --- DayBrief: only when there are events today but none soon ---
    if soon.is_empty() && !today_timed.is_empty() {
        let timed_count = today_timed.len();
        let all_day_count = f
            .day_events()
            .iter()
            .filter(|e| e.all_day && !e.self_status.is_rejected() && e.start.secs < tomorrow_start.secs && e.end.map_or(true, |x| x.secs > today_start.secs))
            .count();
        let ft = feat(CandidateKind::DayBrief, 1.0, moment_factor, 1.0, None);
        let score = ft.score();
        let n_today = timed_count + all_day_count;
        let things = if n_today == 1 { "thang" } else { "thangs" };
        let mut headline = format!("{n_today} {things} today");
        if let Some(first) = today_timed
            .iter()
            .filter(|e| f.now.minutes_until(e.start) < 1440)
            .min_by_key(|e| e.start.secs)
        {
            let m = f.now.minutes_until(first.start);
            if m > 0 {
                headline = format!("{n_today} {things} today, first at {}", hhmm(first.start));
            }
        }
        let mut line2 = String::new();
        // The longest free stretch between today's events, in whole hours (≥ 1 h, same day only).
        if let Some(gap) = biggest_gap(f).filter(|g| (60..1440).contains(g)) {
            line2 = format!("{} h free between thangs", gap / 60);
        }
        out.push(Candidate {
            kind: CandidateKind::DayBrief,
            score,
            feat: ft,
            headline,
            line2,
            tap: Tap::Calendar,
        });
    }

    // --- Alarm candidate ---
    if let Some((at, label)) = &f.alarm {
        let m = f.now.minutes_until(*at);
        if (0..=ALARM_WINDOW_MIN).contains(&m) {
            let ft = feat(CandidateKind::Alarm, 1.0, moment_factor, 1.0, None);
        let score = ft.score();
            out.push(Candidate {
                kind: CandidateKind::Alarm,
                score,
                feat: ft,
                headline: String::new(),
                line2: alarm_text(*at, label),
                tap: Tap::Alarm,
            });
        }
    }

    // --- Battery candidate ---
    if let Some(b) = &f.battery {
        let ft = feat(CandidateKind::Battery, 1.0, moment_factor, 1.0, None);
        let score = ft.score();
        if b.charging {
            let mut line2 = format!("Chargin' · {} %", b.percent);
            if let (Some(m), true) = (b.full_in_min, b.percent < 100) {
                let full = Instant {
                    secs: f.now.secs + m as i64 * 60,
                };
                line2.push_str(&format!(" · full by {}", hhmm(full)));
            }
            out.push(Candidate {
                kind: CandidateKind::Battery,
                score,
                feat: ft,
                headline: String::new(),
                line2,
                tap: Tap::Battery,
            });
        } else if b.percent <= LOW_BATTERY {
            out.push(Candidate {
                kind: CandidateKind::Battery,
                score,
                feat: ft,
                headline: String::new(),
                line2: format!("{} %", b.percent),
                tap: Tap::Battery,
            });
        }
    }

    // --- Between candidate: gap ≥ 45 min ---
    // Only consider events whose end is not yet passed (still ongoing or future).
    let timed: Vec<&Event> = f
        .day_events()
        .iter()
        .filter(|e| {
            !e.self_status.is_rejected()
                && !e.all_day
                && e.end
                    .map(|end| f.now.minutes_until(end) >= 0)
                    .unwrap_or(false)
        })
        .collect();
    if timed.len() >= 2 {
        for i in 0..timed.len() - 1 {
            let gap = timed[i]
                .end
                .unwrap_or(timed[i].start)
                .minutes_until(timed[i + 1].start);
            if gap >= 45 {
                let ft = feat(CandidateKind::Between, 1.0, moment_factor, 1.0, None);
        let score = ft.score();
                out.push(Candidate {
                    kind: CandidateKind::Between,
                    score,
                    feat: ft,
                    headline: format!("Free till {} — catch that hang", hhmm(timed[i + 1].start)),
                    line2: if s.between_pick { "A read for the gap".to_owned() } else { format!("{} at {}", timed[i + 1].title, timed[i + 1].range()) },
                    tap: if s.between_pick { Tap::Reads(0) } else { Tap::Calendar },
                });
                break;
            }
        }
    }

    // --- Related reads: the soonest event in the next 4 h with reads (smart picks) ---
    if let Some((e, n)) = timed_events.iter().filter(|e| (0..=240).contains(&f.now.minutes_until(e.start)))
        .min_by_key(|e| e.start.secs)
        .and_then(|e| s.related.iter().find(|(id, n)| *id == e.id && *n > 0).map(|(_, n)| (e, *n)))
    {
        let ft = feat(CandidateKind::Related, 1.0, moment_factor, 1.0, None);
        let h = e.start.secs.div_euclid(3600).rem_euclid(24) as u8;
        let when = crate::clock::hour(h);
        out.push(Candidate {
            kind: CandidateKind::Related,
            score: ft.score(),
            feat: ft,
            headline: format!("{n} {} for your {when}", if n == 1 { "read" } else { "reads" }),
            line2: String::new(),
            tap: Tap::Reads(e.id),
        });
    }

    // --- Tomorrow candidate (evening: nothing left today) ---
    if today_timed.is_empty() && hour >= s.evening_hour.unwrap_or(19) && timed_events.len() > 0 {
        if let Some(first_tomorrow) = f
            .day_events()
            .iter()
            .filter(|e| !e.all_day && !e.self_status.is_rejected())
            .min_by_key(|e| e.start.secs)
        {
            let m = f.now.minutes_until(first_tomorrow.start);
            if m >= 720 && m < 2880 {
                let ft = feat(CandidateKind::Tomorrow, 1.0, moment_factor, 1.0, None);
        let score = ft.score();
                out.push(Candidate {
                    kind: CandidateKind::Tomorrow,
                    score,
                    feat: ft,
                    headline: "Day's done — no more thangs".into(),
                    line2: format!(
                        "Tomorrow: {} at {}",
                        first_tomorrow.title,
                        hhmm(first_tomorrow.start)
                    ),
                    tap: Tap::Event(first_tomorrow.id),
                });
            }
        }
    }

    // --- Weather turn: rain/snow/storm later today, from a fresh forecast ---
    if let Some(w) = f.weather.as_ref().filter(|w| w.age_min <= WEATHER_STALE_MIN) {
        if let Some((h, g)) = w.turn {
            if (h as i64) > hour {
                let what = match g { WeatherGlyph::Snow => "Snow", WeatherGlyph::Storm => "Storm", _ => "Rain" };
                let ft = feat(CandidateKind::WeatherTurn, 1.0, moment_factor, 1.0, None);
                let score = ft.score();
                out.push(Candidate {
                    kind: CandidateKind::WeatherTurn,
                    score,
                    feat: ft,
                    headline: String::new(),
                    line2: format!("{what} at {}", crate::clock::hour(h)),
                    tap: Tap::Weather,
                });
            }
        }
    }

    // --- Date fallback (lowest priority) ---
    let has_candidates = out.iter().any(|c| {
        !matches!(
            c.kind,
            CandidateKind::AllDay | CandidateKind::Alarm | CandidateKind::Battery | CandidateKind::WeatherTurn
        )
    });
    if !has_candidates {
        let ft = feat(CandidateKind::Date, 1.0, moment_factor, 1.0, None);
        let score = ft.score();
        out.push(Candidate {
            kind: CandidateKind::Date,
            score,
            feat: ft,
            headline: f.date.clone(),
            line2: String::new(),
            tap: Tap::Calendar,
        });
    }

    // Sort by score descending
    if !s.muted.is_empty() {
        out.retain(|c| mute_key(c).is_none_or(|k| !s.muted.contains(&k)));
    }
    // Event notes (opt-in) ride on the event's line 2.
    for c in out.iter_mut() {
        if let Tap::Event(id) = c.tap {
            if let Some((_, n)) = s.notes.iter().find(|(e, _)| *e == id) {
                c.line2 = if c.line2.is_empty() { n.clone() } else { format!("{} · {n}", c.line2) };
            }
        }
    }
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// Biggest gap in minutes between any two consecutive timed events (today).
fn biggest_gap(f: &Facts) -> Option<i64> {
    let timed: Vec<&Event> = f
        .day_events()
        .iter()
        .filter(|e| !e.self_status.is_rejected() && !e.all_day && f.now.minutes_until(e.start) >= 0)
        .collect();
    if timed.len() < 2 {
        return None;
    }
    let mut max_gap = 0i64;
    for i in 0..timed.len() - 1 {
        let gap = timed[i]
            .end
            .unwrap_or(timed[i].start)
            .minutes_until(timed[i + 1].start);
        if gap > max_gap {
            max_gap = gap
        }
    }
    Some(max_gap)
}

// ----------------------------------------------------------------
// Constants reused from Phase 6
// ----------------------------------------------------------------

/// Battery shows at or below this percentage when not charging.
pub const LOW_BATTERY: u8 = 20;
/// Event becomes the headline this many minutes ahead.
pub const EVENT_WINDOW_MIN: i64 = 60;
/// Alarm shows when it rings within this many minutes.
pub const ALARM_WINDOW_MIN: i64 = 12 * 60;
/// Weather older than this shows its age.
pub const WEATHER_STALE_MIN: u32 = 3 * 60;

/// What a tap on a span opens.
#[derive(Debug, Clone, PartialEq)]
pub enum Tap {
    Calendar,
    Event(i64),
    Battery,
    Alarm,
    Weather,
    /// Related reads for an event (its id), or the Between pick (0): opens the feed filtered to them.
    Reads(i64),
    /// Candidate that isn't an event/alarm/battery etc.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Calendar,
    Alarm,
    Battery,
    Weather(WeatherGlyph),
    AllDay,
    /// Feed / reads (headline of a Related winner).
    Feed,
    /// An event chip's calendar dot (None: the theme accent).
    Dot(Option<u32>),
    /// A clash chip: both calendars' dots, overlapping.
    Dots(Option<u32>, Option<u32>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub glyph: Option<Glyph>,
    pub text: String,
    pub tap: Tap,
}

/// Line 1 (headline + optional weather) and line 2 (quiet spans). Each line
/// is drawn on one line with ellipsis by the UI; order here is priority.
#[derive(Debug, Clone, PartialEq)]
pub struct Lowdown {
    pub headline: Span,
    /// Short date, used as the headline when the lowdown is 2 cells wide.
    pub date_short: String,
    /// Long date, used as the headline whenever it fits (user, 2026-11-30).
    pub date_long: String,
    pub weather: Option<Span>,
    pub details: Vec<Span>,
    /// The headline is the date (no candidate won): only then does `fit_measured` swap in the
    /// long or short date. A Day brief or Between headline also taps the calendar but keeps its text.
    pub is_date: bool,
}

/// Compose the lowdown from facts, using the ranking engine.
/// Takes the top candidate for the headline, the next for line 2,
/// then the existing `fit` width rules apply.
pub fn compose(f: &Facts) -> Lowdown {
    compose_rank(f, &Signals::default())
}

/// [`compose`] with ranking signals (smart cache, seen penalty, leave-by buffer).
pub fn compose_with(f: &Facts, signals: &Signals) -> Lowdown {
    compose_rank(f, signals)
}

fn compose_rank(f: &Facts, signals: &Signals) -> Lowdown {
    compose_ranked(f, &rank(f, signals), signals)
}

/// Compose from an already-ranked list (a ranking script's output); `signals` adds the
/// opt-in notification line after the headline's own line 2.
pub fn compose_ranked(f: &Facts, candidates: &[Candidate], signals: &Signals) -> Lowdown {
    let mut g = compose_list(f, candidates);
    if let Some(n) = &signals.notif_line {
        let at = g.details.len().min(1);
        g.details.insert(at, Span { glyph: None, text: n.clone(), tap: Tap::None });
    }
    g
}

fn compose_list(f: &Facts, candidates: &[Candidate]) -> Lowdown {

    let top = candidates.first();
    let line2 = candidates.get(1);

    let is_date = !matches!(top, Some(c) if !c.headline.is_empty() && c.kind != CandidateKind::Date);
    let headline = match top {
        Some(c) if !c.headline.is_empty() => Span {
            glyph: headline_glyph(&c.kind),
            text: c.headline.clone(),
            tap: c.tap.clone(),
        },
        _ => Span {
            glyph: Some(Glyph::Calendar),
            text: f.date.clone(),
            tap: Tap::Calendar,
        },
    };

    let weather = f.weather.as_ref().map(|w| {
        let text = if w.age_min > WEATHER_STALE_MIN {
            format!("{} · {}", w.temp, age(w.age_min))
        } else {
            w.temp.clone()
        };
        Span {
            glyph: Some(Glyph::Weather(w.glyph)),
            text,
            tap: Tap::Weather,
        }
    });

    let mut details = Vec::new();

    // Top candidate's line2 goes first as a detail (time_range, location, alarm text, etc.)
    if let Some(c) = top {
        if !c.line2.is_empty() {
            details.push(Span {
                glyph: chip_glyph(f, c),
                text: c.line2.clone(),
                tap: c.tap.clone(),
            });
        }
    }

    // Second candidate (e.g. AllDay, Battery, Alarm when not top) — only its line2
    if let Some(c) = line2 {
        if !c.line2.is_empty() && !details.iter().any(|d| d.text == c.line2) {
            details.push(Span {
                glyph: chip_glyph(f, c),
                text: c.line2.clone(),
                tap: c.tap.clone(),
            });
        }
    }

    // Also include alarm/battery if they're not already in details
    if !details.iter().any(|d| matches!(d.tap, Tap::Alarm)) {
        if let Some((at, s)) = &f.alarm {
            if (0..=ALARM_WINDOW_MIN).contains(&f.now.minutes_until(*at))
                && !candidates
                    .iter()
                    .any(|c| matches!(c.kind, CandidateKind::Alarm))
            {
                details.push(Span {
                    glyph: Some(Glyph::Alarm),
                    text: alarm_text(*at, s),
                    tap: Tap::Alarm,
                });
            }
        }
    }
    if !details.iter().any(|d| matches!(d.tap, Tap::Battery)) {
        if let Some(b) = f.battery {
            let show = b.charging || b.percent <= LOW_BATTERY;
            if show
                && !candidates
                    .iter()
                    .any(|c| matches!(c.kind, CandidateKind::Battery))
            {
                let text = if b.charging {
                    let mut t = format!("Chargin' · {} %", b.percent);
                    if let (Some(m), true) = (b.full_in_min, b.percent < 100) {
                        let full = Instant {
                            secs: f.now.secs + m as i64 * 60,
                        };
                        t.push_str(&format!(" · full by {}", hhmm(full)));
                    }
                    t
                } else {
                    format!("{} %", b.percent)
                };
                details.push(Span {
                    glyph: Some(Glyph::Battery),
                    text,
                    tap: Tap::Battery,
                });
            }
        }
    }

    Lowdown {
        headline,
        weather,
        details,
        date_short: f.date_short.clone(),
        date_long: f.date_long.clone(),
        is_date,
    }
}

/// Lowdown v2 headline glyph: none for event kinds (the chip carries the calendar dot);
/// Calendar for the day-shaped headlines, Feed for reads.
fn headline_glyph(kind: &CandidateKind) -> Option<Glyph> {
    match kind {
        CandidateKind::DayBrief | CandidateKind::Between | CandidateKind::Tomorrow | CandidateKind::Date => Some(Glyph::Calendar),
        CandidateKind::Related => Some(Glyph::Feed),
        _ => None,
    }
}

/// Lowdown v2 chip lead: an event chip gets its calendar dot (a clash gets both
/// calendars'), a fact chip its glyph, anything else is plain text.
fn chip_glyph(f: &Facts, c: &Candidate) -> Option<Glyph> {
    let ev = |id: i64| f.day_events().iter().find(|e| e.id == id);
    match (&c.kind, &c.tap) {
        (CandidateKind::AllDay, _) => None,
        (CandidateKind::Clash, Tap::Event(id)) => {
            let e = ev(*id)?;
            let end = e.end.map_or(e.start.secs + 1800, |x| x.secs);
            let other = f.day_events().iter().find(|o| {
                o.id != e.id && !o.all_day && !o.self_status.is_rejected()
                    && o.start.secs < end && o.end.map_or(o.start.secs + 1800, |x| x.secs) > e.start.secs
            });
            Some(match other { Some(o) => Glyph::Dots(e.colour, o.colour), None => Glyph::Dot(e.colour) })
        }
        (_, Tap::Event(id)) => Some(Glyph::Dot(ev(*id).and_then(|e| e.colour))),
        (CandidateKind::WeatherTurn, _) => f.weather.as_ref().and_then(|w| w.turn).map(|(_, g)| Glyph::Weather(g)),
        _ => glyph_for(&c.kind),
    }
}

fn glyph_for(kind: &CandidateKind) -> Option<Glyph> {
    match kind {
        CandidateKind::NextUp
        | CandidateKind::Now
        | CandidateKind::LeaveBy
        | CandidateKind::DayBrief
        | CandidateKind::Clash => Some(Glyph::Calendar),
        CandidateKind::AllDay => Some(Glyph::AllDay),
        CandidateKind::Alarm => Some(Glyph::Alarm),
        CandidateKind::Battery => Some(Glyph::Battery),
        _ => None,
    }
}

/// What a lowdown widget of `cols` × `rows` grid cells shows (Design: default
/// 4×1, min 2×1, max 4×2). One row: headline (+ weather from 4 cells wide);
/// 2 cells wide, a date headline shortens. Two or more rows add the quiet line.
pub fn fit(g: &Lowdown, cols: u32, rows: u32) -> Lowdown {
    let mut out = g.clone();
    // Lowdown v2: from 4 cells wide, line 2 (chips) shows at one row too; the UI packs
    // them into whatever chip rows the cells leave (`pack_chips`). 2×1 stays headline-only.
    if rows < 2 && cols < 4 {
        out.details.clear();
    }
    if cols < 4 {
        out.weather = None;
    }
    if cols <= 2 && out.headline.tap == Tap::Calendar && !g.date_short.is_empty() {
        out.headline.text = g.date_short.clone();
    }
    out
}

/// [`fit`], then by width: `avail` dp of row for line 1, `char_w` dp per
/// headline character (Righteous H2 averages ~0.6 em). A date headline never
/// ellipsizes to "S...": it takes its short form; the weather segment (`WEATHER_CHROME`
/// dp plus its text) always stays.
pub fn fit_width(g: &Lowdown, cols: u32, rows: u32, avail: f32, char_w: f32) -> Lowdown {
    fit_room(g, cols, rows, avail, 1, |s| s.chars().count() as f32 * char_w)
}

/// [`fit_width`] with `w` giving the drawn width (dp) of an H2 string —
/// the UI passes the real text-system measure, so the weather stays
/// whenever it truly fits. `avail` is the padded slot; the long-press
/// ring's border (`RING_BORDER` each side) always comes off it, and each
/// measured width is rounded up plus `FIT_SLACK` for shaping / snapping.
pub fn fit_measured(
    g: &Lowdown,
    cols: u32,
    rows: u32,
    avail: f32,
    w: impl FnMut(&str) -> f32,
) -> Lowdown {
    let lines = if rows >= 2 { 2 } else { 1 };
    fit_measured_lines(g, cols, rows, avail, lines, w)
}

/// [`fit_measured`] with the headline held to `max_lines` (v1 draws one line at any size;
/// Lowdown v2 lets it wrap to two from 2 rows).
pub fn fit_measured_lines(
    g: &Lowdown,
    cols: u32,
    rows: u32,
    avail: f32,
    max_lines: u32,
    mut w: impl FnMut(&str) -> f32,
) -> Lowdown {
    fit_room(g, cols, rows, avail - 2.0 * RING_BORDER, max_lines, |s| {
        w(s).ceil() + FIT_SLACK
    })
}

/// The lowdown ring's border (dp per side) while its menu is open.
pub const RING_BORDER: f32 = 2.0;
/// Safety margin (dp) added to each measured H2 width.
pub const FIT_SLACK: f32 = 2.0;

fn fit_room(
    g: &Lowdown,
    cols: u32,
    rows: u32,
    avail: f32,
    max_lines: u32,
    mut w: impl FnMut(&str) -> f32,
) -> Lowdown {
    let mut out = fit(g, cols, rows);
    // Only the date headline adapts; a Day brief or Between line also taps the calendar but keeps its text.
    // The date adapts to the room: the long form when it fits beside the
    // weather (or alone when there is none), else the usual one. Any other
    // headline keeps its text unless it must shorten to sit beside the weather.
    if out.is_date && !g.date_long.is_empty() && cols > 2 {
        let wx = out
            .weather
            .as_ref()
            .map_or(0.0, |x| WEATHER_CHROME + w(&x.text));
        if w(&g.date_long) + wx <= avail {
            out.headline.text = g.date_long.clone();
            return out;
        }
    }
    // The weather always shows (user, 2026-12-11: "the lowdown should show the weather");
    // the headline makes room instead: the date takes its short form, a day brief its
    // shorter wordings, and only then does the UI ellipsize what is left.
    let wx = out.weather.as_ref().map_or(0.0, |x| WEATHER_CHROME + w(&x.text));
    // Lowdown v2: the headline may wrap to two lines from 2 rows tall (one line at 1 row).
    let lines = if max_lines >= 2 && !out.is_date { 2.0 } else { 1.0 };
    let room = (avail - wx) * lines;
    if w(&out.headline.text) <= room {
        return out;
    }
    if out.is_date {
        if !g.date_short.is_empty() {
            out.headline.text = g.date_short.clone();
        }
        return out;
    }
    for s in shorter_headlines(&out.headline.text) {
        let fits = w(&s) <= room;
        out.headline.text = s;
        if fits {
            break;
        }
    }
    out
}

/// Shorter wordings of a day-brief headline, longest first, each keeping the first time
/// whole: "4 thangs today, first at 6:30 AM" → "4 thangs, first at 6:30 AM" → "First at 6:30 AM".
fn shorter_headlines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some((count, time)) = text.split_once(" today, first at ") {
        out.push(format!("{count}, first at {time}"));
        out.push(format!("First at {time}"));
    } else if let Some(count) = text.strip_suffix(" today") {
        out.push(count.to_string());
    }
    out
}

/// Lowdown v2 chip packing: which line-2 chips show, and on which row. `widths` are the
/// chips' full drawn widths (dp), `avail` the row width, `rows` the chip rows that fit in
/// the widget's cells (never more). The first chip always shows, ellipsized when it is
/// wider than a row; every later chip fits whole (on the current row, else the next one
/// while rows remain) or is dropped — never clipped. Returns `(chip index, row)` in order.
pub fn pack_chips(widths: &[f32], avail: f32, rows: usize, gap: f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if rows == 0 || widths.is_empty() {
        return out;
    }
    let (mut row, mut x) = (0usize, widths[0].min(avail));
    out.push((0, 0));
    for (i, &w) in widths.iter().enumerate().skip(1) {
        if x + gap + w <= avail {
            x += gap + w;
            out.push((i, row));
        } else if row + 1 < rows && w <= avail {
            row += 1;
            x = w;
            out.push((i, row));
        }
    }
    out
}

/// Line 1 room the weather segment takes besides its text: divider, gaps, glyph.
pub const WEATHER_CHROME: f32 = 1.0 + 8.0 + 8.0 + 16.0 + 8.0;

fn age(min: u32) -> String {
    if min < 60 {
        format!("{min} min ago")
    } else if min < 48 * 60 {
        format!("{} h ago", min / 60)
    } else {
        format!("{} d ago", min / 1440)
    }
}

/// 24 h wall clock of a local-time instant.
/// One-line sample for the widget picker: today's short date (headline when
/// there is none) and the weather, e.g. "Sat, Nov 28 · 64°". `None` → the
/// lowdown hasn't composed yet.
pub fn preview_line(g: Option<&Lowdown>) -> String {
    let Some(g) = g else {
        return "The lowdown, hangin' tight".into();
    };
    let date = if g.date_short.is_empty() {
        g.headline.text.clone()
    } else {
        g.date_short.clone()
    };
    match &g.weather {
        Some(w) if !w.text.is_empty() => format!("{date} · {}", w.text),
        _ => date,
    }
}

/// "5" for 17:00, "12" for noon and midnight: the weather turn's short clock.
pub fn hour12(h: u8) -> String {
    let h = h % 12;
    if h == 0 { "12".into() } else { h.to_string() }
}

/// A local time in the app's clock format ("9:30 AM" / "09:30", [`crate::clock`]).
pub fn hhmm(t: Instant) -> String {
    crate::clock::time(t.secs)
}

/// The alarm chip: "Alarm 6:30 AM" in the app's clock format (the platform's label is
/// only a fallback when it has no time).
pub fn alarm_text(at: Instant, label: &str) -> String {
    if at.secs == 0 && !label.is_empty() { return label.to_string() }
    format!("Alarm {}", hhmm(at))
}

impl Event {
    /// "9:30 – 9:45 AM" from start/end in the app's clock format; "All day" for all-day
    /// events. A missing end shows the start alone.
    pub fn range(&self) -> String {
        if self.all_day { return "All day".into() }
        match self.end {
            Some(e) => crate::clock::range(self.start.secs, e.secs),
            None => crate::clock::time(self.start.secs),
        }
    }
}

/// The Lowdown's day bar: today from `from` to `to` (minutes after midnight) and its
/// busy times in order, events that overlap sharing one.
#[derive(Debug, Clone, PartialEq)]
pub struct DayBar {
    pub from: i64,
    pub to: i64,
    pub busy: Vec<Busy>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Busy {
    pub from: i64,
    pub to: i64,
    pub events: Vec<Event>,
}

impl DayBar {
    /// 7 AM to 10 PM, stretched to whole hours around anything earlier or later.
    /// All-day and declined events are left out; an event with no end counts as half an hour.
    pub fn of(f: &Facts) -> DayBar {
        let day0 = f.now.secs.div_euclid(86_400) * 86_400;
        let min = |secs: i64| (secs - day0).div_euclid(60).clamp(0, 24 * 60);
        let mut evs: Vec<(i64, i64, &Event)> = f.day_events().iter()
            .filter(|e| !e.all_day && !e.self_status.is_rejected())
            .map(|e| (min(e.start.secs), min(e.end.map_or(e.start.secs + 1800, |x| x.secs)), e))
            .filter(|(a, b, _)| b > a)
            .collect();
        evs.sort_by_key(|&(a, b, _)| (a, b));
        let from = evs.iter().map(|e| e.0 / 60 * 60).min().unwrap_or(7 * 60).min(7 * 60);
        let to = evs.iter().map(|e| (e.1 + 59) / 60 * 60).max().unwrap_or(22 * 60).max(22 * 60);
        let mut busy: Vec<Busy> = Vec::new();
        for (a, b, e) in evs {
            match busy.last_mut() {
                Some(l) if a < l.to => { l.to = l.to.max(b); l.events.push(e.clone()) }
                _ => busy.push(Busy { from: a, to: b, events: vec![e.clone()] }),
            }
        }
        DayBar { from, to, busy }
    }

    /// Where a minute falls along the bar, 0..1.
    pub fn at(&self, min: i64) -> f32 { (min.clamp(self.from, self.to) - self.from) as f32 / (self.to - self.from) as f32 }

    /// The busy time at `x` along a bar `w` wide, or the nearest one within `slop`.
    pub fn hit(&self, x: f32, w: f32, slop: f32) -> Option<usize> {
        self.busy.iter().enumerate()
            .map(|(i, b)| (i, (self.at(b.from) * w - x).max(x - self.at(b.to) * w).max(0.0)))
            .filter(|&(_, d)| d <= slop)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

/// How an event sits against now: "Now · 12 min left", "In 1 h 5 min", "Ended".
pub fn event_when(e: &Event, now: Instant) -> String {
    let span = |m: i64| match (m / 60, m % 60) { (0, m) => format!("{m} min"), (h, 0) => format!("{h} h"), (h, m) => format!("{h} h {m} min") };
    let up = |secs: i64| (secs + 59).div_euclid(60);
    let end = e.end.map_or(e.start.secs + 1800, |x| x.secs);
    if now.secs < e.start.secs { format!("In {}", span(up(e.start.secs - now.secs))) }
    else if now.secs < end { format!("Now · {} left", span(up(end - now.secs))) }
    else { "Ended".into() }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn day_bar_groups_stretches_and_hits() {
        let d = 20_000 * 86_400;
        let on = |id, a: i64, b: Option<i64>| Event { id, title: format!("E{id}"), start: Instant { secs: d + a * 60 }, end: b.map(|b| Instant { secs: d + b * 60 }), ..ev(0, 0) };
        let mut all = on(9, 0, None);
        all.all_day = true;
        let now = Instant { secs: d + 9 * 3600 };
        let f = Facts { now, day: vec![all.clone()], ..base() };
        assert_eq!(DayBar::of(&f), DayBar { from: 420, to: 1320, busy: vec![] });
        // 9–10 and 9:30–11 overlap; 11–11:30 only touches; 22:30 to past midnight stretches the bar.
        let f = Facts { now, day: vec![all, on(3, 660, None), on(1, 540, Some(600)), on(2, 570, Some(660)), on(4, 1350, Some(1500))], ..base() };
        let b = DayBar::of(&f);
        assert_eq!((b.from, b.to), (420, 1440));
        assert_eq!(b.busy.iter().map(|x| (x.from, x.to, x.events.iter().map(|e| e.id).collect::<Vec<_>>())).collect::<Vec<_>>(),
            vec![(540, 660, vec![1, 2]), (660, 690, vec![3]), (1350, 1440, vec![4])]);
        // 1020 wide: a pixel a minute.
        assert_eq!(b.hit(150.0, 1020.0, 12.0), Some(0));
        assert_eq!(b.hit(275.0, 1020.0, 12.0), Some(1), "just past it");
        assert_eq!(b.hit(600.0, 1020.0, 12.0), None);
        assert_eq!(event_when(&on(1, 605, Some(620)), now), "In 1 h 5 min");
        assert_eq!(event_when(&on(1, 530, Some(552)), now), "Now · 12 min left");
        assert_eq!(event_when(&on(1, 500, Some(540)), now), "Ended");
    }

    #[test]
    fn chips_fit_whole_or_drop() {
        // One row: the first chip always shows; a later one that would be cut is dropped,
        // but a smaller one after it still fits.
        assert_eq!(pack_chips(&[100.0, 120.0, 40.0], 200.0, 1, 8.0), vec![(0, 0), (2, 0)]);
        // An over-wide first chip shows (ellipsized), alone on its row.
        assert_eq!(pack_chips(&[300.0, 50.0], 200.0, 1, 8.0), vec![(0, 0)]);
        // Two rows: the overflow wraps once, then drops.
        assert_eq!(pack_chips(&[150.0, 150.0, 150.0], 200.0, 2, 8.0), vec![(0, 0), (1, 1)]);
        assert_eq!(pack_chips(&[80.0, 80.0, 150.0, 30.0], 200.0, 2, 8.0), vec![(0, 0), (1, 0), (2, 1), (3, 1)]);
        assert!(pack_chips(&[80.0], 200.0, 0, 8.0).is_empty());
    }

    fn at(h: i64, m: i64) -> Instant {
        Instant {
            secs: 20_000 * 86_400 + h * 3600 + m * 60,
        }
    }
    pub(crate) fn base_facts() -> Facts {
        base()
    }
    fn base() -> Facts {
        Facts {
            now: at(12, 35),
            date: "Fri, Nov 23".into(),
            date_short: "Fri 23".into(),
            date_long: String::new(),
            event: None,
            day: vec![],
            alarm: None,
            battery: None,
            weather: None,
        }
    }
    fn ev(h: i64, m: i64) -> Event {
        Event {
            title: "Standup".into(),
            start: at(h, m),
            time_range: "13:00 – 13:30".into(),
            location: Some("Room 3".into()),
            id: 7,
            colour: None,
            end: Some(at(h, m + 30)),
            all_day: false,
            calendar_id: "dev-1".into(),
            self_status: SelfStatus::Accepted,
        }
    }

    #[test]
    fn fit_width_keeps_weather_and_shortens_the_date() {
        let w = Weather {
            temp: "12°".into(),
            glyph: WeatherGlyph::Cloud,
            age_min: 0,
            turn: None,
        };
        let g = compose(&Facts {
            weather: Some(w),
            ..base()
        });
        // Roomy: date and weather both stay.
        let f = fit_width(&g, 4, 1, 400.0, 14.4);
        assert_eq!(f.headline.text, "Fri, Nov 23");
        assert!(f.weather.is_some());
        // 4 of 6 columns (~240 dp): the weather stays, the date takes its short form.
        let f = fit_width(&g, 4, 1, 220.0, 14.4);
        assert_eq!(f.headline.text, "Fri 23");
        assert!(f.weather.is_some());
        // Narrower still: the short date, never an ellipsized long one.
        let f = fit_width(&g, 3, 1, 120.0, 14.4);
        assert_eq!(f.headline.text, "Fri 23");
    }

    #[test]
    fn fit_measured_keeps_the_long_date_whenever_it_truly_fits() {
        let w = Weather {
            temp: "12°".into(),
            glyph: WeatherGlyph::Cloud,
            age_min: 0,
            turn: None,
        };
        let g = compose(&Facts {
            weather: Some(w),
            ..base()
        });
        // Narrow real glyphs (~10 dp/char, fractional like real advances).
        let m = |s: &str| s.chars().count() as f32 * 10.0 - 0.4;
        // The 14.4 dp/char estimate would shorten the date at 220; the measure keeps it long.
        assert_eq!(fit_width(&g, 5, 1, 220.0, 14.4).headline.text, "Fri 23");
        let f = fit_measured(&g, 5, 1, 220.0, m);
        assert!(f.weather.is_some());
        assert_eq!(f.headline.text, "Fri, Nov 23");
        // Exact fit: ceil'd widths + slack each, plus chrome and the ring border.
        let need = (110.0 + FIT_SLACK) + WEATHER_CHROME + (30.0 + FIT_SLACK) + 2.0 * RING_BORDER;
        assert_eq!(fit_measured(&g, 5, 1, need, m).headline.text, "Fri, Nov 23");
        // 4 dp less (the ring's width): the weather stays, the date goes short.
        let f = fit_measured(&g, 5, 1, need - 4.0, m);
        assert!(f.weather.is_some());
        assert_eq!(f.headline.text, "Fri 23");
        let f = fit_measured(&g, 5, 1, need - 0.5, m);
        assert!(f.weather.is_some());
        assert_eq!(f.headline.text, "Fri 23");
        // Too narrow for the long date: the short one, never "S...".
        let f = fit_measured(&g, 5, 1, 100.0, m);
        assert_eq!(f.headline.text, "Fri 23");
        // The long date alone needs its slack and the ring too.
        let head = 110.0 + FIT_SLACK + 2.0 * RING_BORDER;
        let g2 = compose(&base());
        assert_eq!(
            fit_measured(&g2, 5, 1, head, m).headline.text,
            "Fri, Nov 23"
        );
        assert_eq!(
            fit_measured(&g2, 5, 1, head - 4.0, m).headline.text,
            "Fri 23"
        );
    }

    #[test]
    fn quiet_is_just_the_date() {
        let g = compose(&base());
        assert_eq!(g.headline.text, "Fri, Nov 23");
        assert_eq!(g.headline.tap, Tap::Calendar);
        assert!(g.details.is_empty() && g.weather.is_none());
    }

    #[test]
    fn event_within_an_hour_is_the_headline() {
        let e = ev(13, 0);
        let g = compose(&Facts {
            event: Some(e.clone()),
            day: vec![e],
            ..base()
        });
        assert_eq!(g.headline.text, "Standup in 25 min");
        assert_eq!(g.headline.tap, Tap::Event(7));
        assert_eq!(g.details[0].text, "1:00 – 1:30 PM · Room 3");
    }

    #[test]
    fn far_event_stays_quiet() {
        let e = ev(14, 0);
        let g = compose(&Facts {
            event: Some(e.clone()),
            day: vec![e],
            ..base()
        });
        // Phase 9: far events now show DayBrief instead of date
        assert_eq!(g.headline.text, "1 thang today, first at 2:00 PM");
        assert_eq!(g.headline.tap, Tap::Calendar);
    }

    #[test]
    fn alarm_only_within_12h() {
        let g = compose(&Facts {
            alarm: Some((at(23, 0), "23:00".into())),
            ..base()
        });
        assert_eq!(g.details[0].text, "Alarm 11:00 PM");
        let g = compose(&Facts {
            alarm: Some((
                Instant {
                    secs: at(12, 35).secs + 13 * 3600,
                },
                "x".into(),
            )),
            ..base()
        });
        assert!(g.details.is_empty());
    }

    #[test]
    fn battery_only_low_or_charging() {
        let b = |p, c| {
            Some(Battery {
                percent: p,
                charging: c,
                full_in_min: Some(155),
            })
        };
        assert!(compose(&Facts {
            battery: b(64, false),
            ..base()
        })
        .details
        .is_empty());
        assert_eq!(
            compose(&Facts {
                battery: b(15, false),
                ..base()
            })
            .details[0]
                .text,
            "15 %"
        );
        assert_eq!(
            compose(&Facts {
                battery: b(64, true),
                ..base()
            })
            .details[0]
                .text,
            "Chargin' · 64 % · full by 3:10 PM"
        );
    }

    #[test]
    fn fits_widget_sizes() {
        let w = Some(Weather {
            temp: "14°".into(),
            glyph: WeatherGlyph::Cloud,
            age_min: 0,
            turn: None,
        });
        let g = compose(&Facts {
            weather: w,
            battery: Some(Battery {
                percent: 9,
                charging: false,
                full_in_min: None,
            }),
            ..base()
        });
        let f = fit(&g, 4, 1);
        assert!(f.weather.is_some() && f.details.len() == 1 && f.headline.text == "Fri, Nov 23");
        let f = fit(&g, 3, 1);
        assert!(fit(&g, 2, 1).details.is_empty(), "2×1 stays headline-only");
        assert!(f.weather.is_none() && f.headline.text == "Fri, Nov 23");
        assert_eq!(fit(&g, 2, 1).headline.text, "Fri 23");
        assert_eq!(fit(&g, 4, 2).details.len(), 1);
        // An event headline never shortens to the date.
        let e = ev(13, 0);
        let g = compose(&Facts {
            event: Some(e.clone()),
            day: vec![e],
            ..base()
        });
        assert_eq!(fit(&g, 2, 1).headline.text, "Standup in 25 min");
    }

    #[test]
    fn stale_weather_shows_age() {
        let w = |a: u32| {
            Some(Weather {
                temp: "14°".into(),
                glyph: WeatherGlyph::Cloud,
                age_min: a,
                turn: None,
            })
        };
        assert_eq!(
            compose(&Facts {
                weather: w(30),
                ..base()
            })
            .weather
            .unwrap()
            .text,
            "14°"
        );
        assert_eq!(
            compose(&Facts {
                weather: w(300),
                ..base()
            })
            .weather
            .unwrap()
            .text,
            "14° · 5 h ago"
        );
    }

    // -- Phase 9 tests --

    #[test]
    fn score_table_constants_are_pinned() {
        assert_eq!(SCORE_TABLE.base.len(), 13);
        assert_eq!(base_score(CandidateKind::Now), 110.0);
        assert_eq!(base_score(CandidateKind::NextUp), 100.0);
        assert_eq!(base_score(CandidateKind::LeaveBy), 90.0);
        assert_eq!(base_score(CandidateKind::Clash), 70.0);
        assert_eq!(base_score(CandidateKind::DayBrief), 50.0);
        assert_eq!(base_score(CandidateKind::Alarm), 45.0);
        assert_eq!(base_score(CandidateKind::Between), 40.0);
        assert_eq!(base_score(CandidateKind::Related), 35.0);
        assert_eq!(base_score(CandidateKind::Tomorrow), 30.0);
        assert_eq!(base_score(CandidateKind::Battery), 25.0);
        assert_eq!(base_score(CandidateKind::AllDay), 20.0);
        assert_eq!(base_score(CandidateKind::WeatherTurn), 15.0);
        assert_eq!(base_score(CandidateKind::Date), 10.0);
        assert_eq!(SCORE_TABLE.urgency_window_min, 90);
        assert_eq!(SCORE_TABLE.urgency_decay_after_start, 10);
        assert_eq!(SCORE_TABLE.seen_threshold, 3);
        assert_eq!(SCORE_TABLE.seen_penalty_fraction, 0.5);
        assert_eq!(SCORE_TABLE.seen_penalty_min, 120);
        assert_eq!(SCORE_TABLE.sim_max_fraction, 0.2);
        let table = SCORE_TABLE.moment_table;
        assert_eq!(table[0], (5, 12, 1.0));
        assert_eq!(table[1], (12, 18, 0.8));
        assert_eq!(table[2], (18, 22, 0.5));
        assert_eq!(table[3], (22, 30, 0.3));
    }

    #[test]
    fn urgency_ramps_linearly() {
        // At start: 1.0
        assert!((urgency(0, 90, 10) - 1.0).abs() < 1e-6);
        // 90 min before: 0.0
        assert!((urgency(90, 90, 10) - 0.0).abs() < 1e-6);
        // 45 min before: 0.5
        assert!((urgency(45, 90, 10) - 0.5).abs() < 1e-6);
        // 10 min past: still 1.0
        assert!((urgency(-5, 90, 10) - 1.0).abs() < 1e-6);
        // 11 min past: 0.0
        assert!((urgency(-11, 90, 10) - 0.0).abs() < 1e-6);
        // Beyond window: 0.0
        assert!((urgency(91, 90, 10) - 0.0).abs() < 1e-6);
    }

    #[test]
    fn moment_table_covers_hours() {
        assert!((moment(5, &SCORE_TABLE.moment_table) - 1.0).abs() < 1e-6);
        assert!((moment(8, &SCORE_TABLE.moment_table) - 1.0).abs() < 1e-6);
        assert!((moment(12, &SCORE_TABLE.moment_table) - 0.8).abs() < 1e-6);
        assert!((moment(14, &SCORE_TABLE.moment_table) - 0.8).abs() < 1e-6);
        assert!((moment(19, &SCORE_TABLE.moment_table) - 0.5).abs() < 1e-6);
        assert!((moment(23, &SCORE_TABLE.moment_table) - 0.3).abs() < 1e-6);
        assert!((moment(2, &SCORE_TABLE.moment_table) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn next_returns_first_timed_not_ended() {
        let mut f = base();
        let e1 = ev(11, 0); // past
        let e2 = ev(12, 50); // in progress (started but not ended)
        let e3 = ev(14, 0); // future
        f.day = vec![e1, e2, e3];
        assert_eq!(f.next().map(|e| e.id), Some(7)); // e2
    }

    #[test]
    fn next_filters_declined() {
        let mut f = base();
        let e1 = Event {
            self_status: SelfStatus::Declined,
            ..ev(13, 0)
        };
        f.day = vec![e1];
        // compose still works (declined events don't crash)
        let g = compose(&f);
        assert_eq!(g.headline.text, "Fri, Nov 23");
    }

    #[test]
    fn rank_returns_date_fallback_when_empty() {
        let f = base();
        let c = rank(&f, &Signals::default());
        assert!(!c.is_empty());
        assert_eq!(c[0].kind, CandidateKind::Date);
        assert_eq!(c[0].headline, "Fri, Nov 23");
    }

    #[test]
    fn rank_picks_next_up_event() {
        let mut f = base();
        f.day = vec![ev(13, 0)]; // 25 min away
        let c = rank(&f, &Signals::default());
        assert_eq!(
            c.len(),
            1,
            "only NextUp: {:?}",
            c.iter().map(|c| (c.kind, c.score)).collect::<Vec<_>>()
        );
        assert_eq!(c[0].kind, CandidateKind::NextUp);
    }

    #[test]
    fn rank_now_event() {
        let mut f = base();
        f.day = vec![ev(12, 30)]; // started 5 min ago
        let c = rank(&f, &Signals::default());
        assert!(c.iter().any(|c| c.kind == CandidateKind::Now));
    }

    #[test]
    fn rank_picks_day_brief_for_far_events() {
        let mut f = base();
        f.day = vec![ev(15, 0)]; // >90 min away
        let c = rank(&f, &Signals::default());
        // DayBrief because it's the soonest event and >90 min out
        assert!(
            c.iter().any(|c| c.kind == CandidateKind::DayBrief),
            "got kinds: {:?}",
            c.iter().map(|c| c.kind).collect::<Vec<_>>()
        );
    }

    #[test]
    fn rank_now_shows_clash() {
        let mut f = base();
        f.now = at(12, 35);
        let e1 = ev(12, 30); // now
        let e2 = Event {
            title: "Design review".into(),
            start: at(12, 45),
            time_range: "12:45 – 13:15".into(),
            location: None,
            id: 8,
            colour: None,
            end: Some(at(13, 0)),
            all_day: false,
            calendar_id: "dev-1".into(),
            self_status: SelfStatus::Accepted,
        };
        f.day = vec![e1, e2];
        let c = rank(&f, &Signals::default());
        assert!(
            c.iter()
                .any(|c| c.kind == CandidateKind::Now || c.kind == CandidateKind::Clash),
            "kinds: {:?}",
            c.iter().map(|c| c.kind).collect::<Vec<_>>()
        );
    }

    #[test]
    fn rank_all_day_shown_on_day() {
        let mut f = base();
        f.day = vec![Event {
            title: "Mom's birthday".into(),
            start: at(0, 0),
            time_range: String::new(),
            location: None,
            id: 9,
            colour: None,
            end: Some(at(23, 59)),
            all_day: true,
            calendar_id: "dev-1".into(),
            self_status: SelfStatus::Accepted,
        }];
        let c = rank(&f, &Signals::default());
        assert!(
            c.iter().any(|c| c.kind == CandidateKind::AllDay),
            "kinds: {:?}",
            c.iter().map(|c| c.kind).collect::<Vec<_>>()
        );
    }

    #[test]
    fn rejected_events_filtered() {
        let mut f = base();
        f.day = vec![Event {
            self_status: SelfStatus::Declined,
            ..ev(13, 0)
        }];
        let c = rank(&f, &Signals::default());
        assert!(!c
            .iter()
            .any(|c| matches!(c.kind, CandidateKind::NextUp | CandidateKind::Now)));
        assert_eq!(c[0].kind, CandidateKind::Date);
    }

    #[test]
    fn rank_tomorrow_in_evening() {
        let mut f = base();
        // Evening: set `now` to 20:00
        f.now = at(20, 0);
        // Put the tomorrow event in. `tom` is at day 20000 + 12*3600 = 20000.5 days.
        // `now` is at day 20000 + 20*3600 = 20000.833.
        // Make tomorrow: add 86400 to the start
        let tomorrow_start = Instant {
            secs: at(12, 0).secs + 86400,
        };
        let tom = Event {
            title: "Kickoff".into(),
            start: tomorrow_start,
            time_range: "12:00 – 13:00".into(),
            location: None,
            id: 10,
            colour: None,
            end: Some(Instant {
                secs: tomorrow_start.secs + 3600,
            }),
            all_day: false,
            calendar_id: "dev-1".into(),
            self_status: SelfStatus::Accepted,
        };
        f.day = vec![tom];
        let c = rank(&f, &Signals::default());
        assert!(
            c.iter().any(|c| c.kind == CandidateKind::Tomorrow),
            "kinds: {:?}",
            c.iter().map(|c| c.kind).collect::<Vec<_>>()
        );
    }

    #[test]
    fn compose_uses_ranked_headline() {
        let mut f = base();
        f.day = vec![ev(13, 0)];
        let g = compose(&f);
        assert_eq!(g.headline.text, "Standup in 25 min");
        assert_eq!(g.headline.tap, Tap::Event(7));
    }

    #[test]
    fn self_status_is_rejected() {
        assert!(SelfStatus::Declined.is_rejected());
        assert!(SelfStatus::Cancelled.is_rejected());
        assert!(!SelfStatus::Accepted.is_rejected());
        assert!(!SelfStatus::Tentative.is_rejected());
        assert!(!SelfStatus::None.is_rejected());
    }

    #[test]
    fn sort_is_by_score_descending() {
        let mut f = base();
        f.day = vec![ev(13, 0)]; // NextUp
                                 // add alarm to create multiple candidates
        f.alarm = Some((at(7, 0), "07:00".into()));
        let c = rank(&f, &Signals::default());
        for i in 1..c.len() {
            assert!(
                c[i - 1].score >= c[i].score,
                "rank {} ({:.2}) < rank {} ({:.2})",
                i - 1,
                c[i - 1].score,
                i,
                c[i].score
            );
        }
    }

    #[test]
    fn not_this_thang_mutes_the_event_and_kind() {
        let mut f = base();
        f.day = vec![ev(13, 0)];
        let top = rank(&f, &Signals::default());
        let k = mute_key(&top[0]).expect("event candidate is mutable");
        let s = Signals { muted: vec![k.clone()], ..Signals::default() };
        let after = rank(&f, &s);
        assert!(after.iter().all(|c| mute_key(c).as_ref() != Some(&k)), "muted event gone");
        assert!(after.iter().any(|c| c.kind == CandidateKind::Date) || compose_with(&f, &s).headline.text == f.date, "date stays");
    }

    #[test]
    fn related_reads_line_for_the_next_event() {
        let mut f = base();
        f.day = vec![ev(13, 0)];
        let id = f.day[0].id;
        let s = Signals { related: vec![(id, 2)], ..Signals::default() };
        let c = rank(&f, &s);
        let r = c.iter().find(|c| c.kind == CandidateKind::Related).expect("related candidate");
        assert_eq!(r.headline, "2 reads for your 1 PM");
        assert_eq!(r.tap, Tap::Reads(id));
        assert!(rank(&f, &Signals::default()).iter().all(|c| c.kind != CandidateKind::Related), "smart off → none");
    }

    #[test]
    fn notes_and_notification_line() {
        assert_eq!(note_of("\n  Grab the deck\nand the cables").as_deref(), Some("Grab the deck"));
        assert_eq!(note_of("   \n"), None);
        let mut f = base();
        f.day = vec![ev(13, 0)];
        let id = f.day[0].id;
        let s = Signals { notes: vec![(id, "Grab the deck".into())], ..Signals::default() };
        let c = rank(&f, &s);
        assert!(c.iter().filter(|c| c.tap == Tap::Event(id)).all(|c| c.line2.ends_with("Grab the deck")));
        let apps = vec![(1, "Mom".to_owned()), (3, "Sam".to_owned())];
        let line = notif_line(&apps, f.day.first(), f.now).unwrap();
        assert!(line.starts_with("3 from Sam before "), "{line}");
        let s = Signals { notif_line: Some(line.clone()), ..Signals::default() };
        assert!(compose_with(&f, &s).details.iter().any(|d| d.text == line));
        assert_eq!(notif_line(&[], None, f.now), None);
    }

    #[test]
    fn day_brief_keeps_its_headline_when_the_date_fits() {
        let mut f = base();
        f.date_long = "Thursday, December 10th".into();
        f.day = vec![ev(17, 30), ev(19, 0)];
        let g = compose(&f);
        assert!(!g.is_date && g.headline.text.contains("thangs today"), "{:?}", g.headline);
        let shown = fit_measured(&g, 4, 2, 400.0, |s| s.len() as f32 * 10.0);
        assert_eq!(shown.headline.text, g.headline.text, "brief not replaced by the long date");
        let tight = Lowdown { weather: Some(Span { glyph: None, text: "58°".into(), tap: Tap::Weather }), ..g.clone() };
        let w = |s: &str| s.len() as f32 * 10.0;
        let room = w(&g.headline.text) + 20.0;
        let one = fit_measured(&tight, 4, 1, room, w);
        assert!(one.weather.is_some(), "the weather always shows");
        assert!(w(&one.headline.text) + WEATHER_CHROME + w("58°") <= room, "a long brief shortens: {}", one.headline.text);
        assert_eq!(fit_measured(&tight, 4, 2, room, w).headline.text, g.headline.text, "two lines at 4×2 keep it whole");
        assert!(g.details.iter().all(|d| !d.text.contains("min")), "{:?}", g.details);
    }

    #[test]
    fn day_brief_shortens_but_keeps_the_time_whole() {
        assert_eq!(
            shorter_headlines("4 thangs today, first at 6:30 AM"),
            vec!["4 thangs, first at 6:30 AM".to_string(), "First at 6:30 AM".to_string()]
        );
        assert_eq!(shorter_headlines("2 thangs today"), vec!["2 thangs".to_string()]);
        assert!(shorter_headlines("Standup now").is_empty());
    }

    #[test]
    fn day_brief_counts_only_todays_all_day() {
        let mut f = base();
        let mut a = ev(0, 0);
        a.all_day = true;
        a.end = Some(Instant { secs: a.start.secs + 86_400 });
        let mut tomorrow = a.clone();
        tomorrow.id = 77;
        tomorrow.start.secs += 86_400;
        tomorrow.end = Some(Instant { secs: tomorrow.start.secs + 86_400 });
        f.day = vec![a, tomorrow, ev(17, 30)];
        let g = compose(&f);
        assert!(g.headline.text.starts_with("2 thangs today"), "{}", g.headline.text);
    }

    #[test]
    fn seen_penalty_reduces_score_after_threshold() {
        let mut f = base();
        f.day = vec![ev(13, 0)]; // NextUp at 13:00, 25 min away
        let mut s = Signals::default();
        s.seen_ids = vec!["7".into()];
        s.seen_count = 3;
        let c = rank(&f, &s);
        let nextup = c
            .iter()
            .find(|c| c.kind == CandidateKind::NextUp)
            .expect("should have NextUp");
        // Score should be reduced by penalty fraction (0.5)
        let unpenalized = base_score(CandidateKind::NextUp)
            * urgency(25, 90, 10)
            * moment(12, &SCORE_TABLE.moment_table);
        assert!(
            (nextup.score - unpenalized * 0.5).abs() < 1e-6,
            "score={}, expected={}",
            nextup.score,
            unpenalized * 0.5
        );
    }

    #[test]
    fn seen_penalty_not_applied_below_threshold() {
        let mut f = base();
        f.day = vec![ev(13, 0)];
        let mut s = Signals::default();
        s.seen_ids = vec!["7".into()];
        s.seen_count = 2; // below threshold of 3
        let c = rank(&f, &s);
        let nextup = c
            .iter()
            .find(|c| c.kind == CandidateKind::NextUp)
            .expect("should have NextUp");
        let unpenalized = base_score(CandidateKind::NextUp)
            * urgency(25, 90, 10)
            * moment(12, &SCORE_TABLE.moment_table);
        assert!(
            (nextup.score - unpenalized).abs() < 1e-6,
            "score={}, expected={}",
            nextup.score,
            unpenalized
        );
    }

    #[test]
    fn sim_bonus_capped_at_max_fraction() {
        let mut f = base();
        f.day = vec![ev(13, 0)];
        let mut s = Signals::default();
        s.sim_bonus_pct = 0.1; // smart is on
                               // Set similarity above max (0.3 > 0.2 cap)
        s.similarity = vec![(7, 0.3)];
        let c = rank(&f, &s);
        let nextup = c
            .iter()
            .find(|c| c.kind == CandidateKind::NextUp)
            .expect("should have NextUp");
        let base = base_score(CandidateKind::NextUp)
            * urgency(25, 90, 10)
            * moment(12, &SCORE_TABLE.moment_table);
        let expected = base * (1.0 + SCORE_TABLE.sim_max_fraction);
        assert!(
            (nextup.score - expected).abs() < 1e-6,
            "score={}, expected={}",
            nextup.score,
            expected
        );
    }

    #[test]
    fn seen_penalty_expires_after_two_hours() {
        let mut f = base();
        f.day = vec![ev(13, 0)]; // NextUp at 13:00, 25 min away
        let mut s = Signals::default();
        s.seen_ids = vec!["7".into()];
        s.seen_count = 3;
        s.seen_age_min = Some(150); // last shown 2.5 h ago → penalty expired
        let c = rank(&f, &s);
        let nextup = c
            .iter()
            .find(|c| c.kind == CandidateKind::NextUp)
            .expect("should have NextUp");
        let unpenalized = base_score(CandidateKind::NextUp)
            * urgency(25, 90, 10)
            * moment(12, &SCORE_TABLE.moment_table);
        assert!(
            (nextup.score - unpenalized).abs() < 1e-6,
            "expired penalty must not apply: score={}, expected={}",
            nextup.score,
            unpenalized
        );
    }

    #[test]
    fn lone_event_without_day_ranks_next_up() {
        // Production shape: Java emits one `event` line and the parser fills only
        // Facts::event, leaving Facts::day empty. rank() must still see it (P0 fix).
        let mut f = base();
        f.day = vec![];
        f.event = Some(ev(13, 0));
        let c = rank(&f, &Signals::default());
        assert!(
            c.iter().any(|c| c.kind == CandidateKind::NextUp),
            "lone event must produce NextUp: {:?}",
            c.iter().map(|c| c.kind).collect::<Vec<_>>()
        );
        // Facts::next() bridges the same way (Phase 6 compat accessor).
        assert!(f.next().is_some());
    }

    #[test]
    fn brief_count_of_three_events_after_5am() {
        // ROADMAP: "3 events after 05:00 → right brief count" — at 06:00 three
        // future events outside the 60-min "soon" window produce DayBrief
        // with "3 thangs today, first at 8:00 AM" (clock default = 12-hour,
        // #66; re-pinned here when #64's tests were written against 24h).
        let mut f = base();
        f.now = at(6, 0);
        f.day = vec![
            Event { title: "Morning run".into(), start: at(8, 0), time_range: "08:00 – 09:00".into(), location: None, end: Some(at(9, 0)), id: 1, colour: None, all_day: false, calendar_id: "dev-1".into(), self_status: SelfStatus::Accepted },
            Event { title: "Standup".into(), start: at(9, 0), time_range: "09:00 – 09:30".into(), location: None, end: Some(at(9, 30)), id: 2, colour: None, all_day: false, calendar_id: "dev-1".into(), self_status: SelfStatus::Accepted },
            Event { title: "Design review".into(), start: at(10, 0), time_range: "10:00 – 11:00".into(), location: None, end: Some(at(11, 0)), id: 3, colour: None, all_day: false, calendar_id: "dev-1".into(), self_status: SelfStatus::Accepted },
        ];
        let c = rank(&f, &Signals::default());
        assert!(c.iter().any(|c| c.kind == CandidateKind::DayBrief), "expected DayBrief: {:?}", c.iter().map(|c| c.kind).collect::<Vec<_>>());
        let g = compose(&f);
        assert!(g.headline.text.contains("3 thangs today"), "headline: {:?}", g.headline.text);
        assert!(g.headline.text.contains("first at 8:00 AM"), "headline: {:?}", g.headline.text);
    }

    #[test]
    fn leave_by_text_includes_time_and_location() {
        // Event in 10 min with location, leave_buffer_min=10 → LeaveBy.
        let mut f = base();
        f.now = at(12, 50);
        f.day = vec![Event {
            title: "Lunch meeting".into(),
            start: at(13, 0),
            time_range: "13:00 – 14:00".into(),
            location: Some("Room 3B".into()),
            id: 1,
            colour: None,
            end: Some(at(14, 0)),
            all_day: false,
            calendar_id: "dev-1".into(),
            self_status: SelfStatus::Accepted,
        }];
        let s = Signals { leave_buffer_min: 10, ..Default::default() };
        let c = rank(&f, &s);
        let lb = c.iter().find(|c| c.kind == CandidateKind::LeaveBy).expect("should have LeaveBy candidate");
        assert_eq!(lb.headline, "Lunch meeting in 10 min");
        assert!(lb.line2.contains("Leave by"), "line2: {:?}", lb.line2);
        assert!(lb.line2.contains("12:50"), "line2: {:?}", lb.line2);
        assert!(lb.line2.contains("Room 3B"), "line2: {:?}", lb.line2);
    }

    #[test]
    fn tomorrow_headline_and_line2_asserted() {
        // At 20:30 with no today events → "Day's done — no more thangs"
        // and "Tomorrow: Morning standup at 9:00 AM" (12-hour clock default, #66).
        let mut f = base();
        f.now = at(20, 30);
        let tomorrow_start = Instant { secs: at(9, 0).secs + 86400 };
        f.day = vec![Event {
            title: "Morning standup".into(),
            start: tomorrow_start,
            time_range: "09:00 – 09:30".into(),
            location: None,
            id: 1,
            colour: None,
            end: Some(Instant { secs: tomorrow_start.secs + 1800 }),
            all_day: false,
            calendar_id: "dev-1".into(),
            self_status: SelfStatus::Accepted,
        }];
        let c = rank(&f, &Signals::default());
        let tom = c.iter().find(|c| c.kind == CandidateKind::Tomorrow).expect("should have Tomorrow candidate");
        assert_eq!(tom.headline, "Day's done — no more thangs");
        assert_eq!(tom.line2, "Tomorrow: Morning standup at 9:00 AM");
    }

    #[test]
    fn sim_bonus_zero_when_smart_off() {
        let mut f = base();
        f.day = vec![ev(13, 0)];
        let mut s = Signals::default();
        s.sim_bonus_pct = 0.0; // smart is off
        s.similarity = vec![(7, 0.3)]; // ignored
        let c = rank(&f, &s);
        let nextup = c
            .iter()
            .find(|c| c.kind == CandidateKind::NextUp)
            .expect("should have NextUp");
        let expected = base_score(CandidateKind::NextUp)
            * urgency(25, 90, 10)
            * moment(12, &SCORE_TABLE.moment_table);
        assert!(
            (nextup.score - expected).abs() < 1e-6,
            "score={}, expected={}",
            nextup.score,
            expected
        );
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    fn g(date: &str, w: Option<&str>) -> Lowdown {
        Lowdown {
            headline: Span {
                glyph: None,
                text: "Saturday, November 28".into(),
                tap: Tap::Calendar,
            },
            date_short: date.into(),
            date_long: String::new(),
            is_date: true,
            weather: w.map(|t| Span {
                glyph: None,
                text: t.into(),
                tap: Tap::Weather,
            }),
            details: vec![],
        }
    }
    #[test]
    fn preview_is_live_not_hardcoded() {
        assert_eq!(
            preview_line(Some(&g("Sat, Nov 28", Some("64°")))),
            "Sat, Nov 28 · 64°"
        );
        assert_eq!(preview_line(Some(&g("Sat, Nov 28", None))), "Sat, Nov 28");
        assert_eq!(preview_line(Some(&g("", None))), "Saturday, November 28");
        assert!(preview_line(None).contains("ang"));
    }

    #[test]
    fn long_date_when_it_fits() {
        let mut f = super::tests::base_facts();
        f.date_long = "Monday, November 30th".into();
        let g = compose(&f);
        let w = |s: &str| s.chars().count() as f32 * 10.0;
        assert_eq!(
            fit_room(&g, 4, 2, 400.0, 1, w).headline.text,
            "Monday, November 30th"
        );
        assert_eq!(fit_room(&g, 4, 2, 150.0, 1, w).headline.text, g.headline.text);
    }

}
