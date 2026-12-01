//! The Lowdown (Phase 6): what the two lowdown lines say, from facts the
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherGlyph { Clear, Cloud, Rain, Snow, Fog, Storm }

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
    /// Next event, if any (the platform passes the soonest not-yet-ended one).
    pub event: Option<Event>,
    /// Next alarm and its formatted time ("07:00").
    pub alarm: Option<(Instant, String)>,
    pub battery: Option<Battery>,
    pub weather: Option<Weather>,
}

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph { Calendar, Alarm, Battery, Weather(WeatherGlyph) }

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
}

pub fn compose(f: &Facts) -> Lowdown {
    let soon = f.event.as_ref().filter(|e| {
        let m = f.now.minutes_until(e.start);
        (0..=EVENT_WINDOW_MIN).contains(&m)
    });
    let headline = match soon {
        Some(e) => {
            let m = f.now.minutes_until(e.start);
            let text = if m == 0 { format!("{} now", e.title) } else { format!("{} in {m} min", e.title) };
            Span { glyph: None, text, tap: Tap::Event(e.id) }
        }
        None => Span { glyph: None, text: f.date.clone(), tap: Tap::Calendar },
    };

    let weather = f.weather.as_ref().map(|w| {
        let text = if w.age_min > WEATHER_STALE_MIN { format!("{} · {}", w.temp, age(w.age_min)) } else { w.temp.clone() };
        Span { glyph: Some(Glyph::Weather(w.glyph)), text, tap: Tap::Weather }
    });

    let mut details = Vec::new();
    if let Some(e) = soon {
        let text = match &e.location { Some(l) if !l.is_empty() => format!("{} · {l}", e.time_range), _ => e.time_range.clone() };
        details.push(Span { glyph: Some(Glyph::Calendar), text, tap: Tap::Event(e.id) });
    }
    if let Some((at, s)) = &f.alarm {
        if (0..=ALARM_WINDOW_MIN).contains(&f.now.minutes_until(*at)) {
            details.push(Span { glyph: Some(Glyph::Alarm), text: s.clone(), tap: Tap::Alarm });
        }
    }
    if let Some(b) = f.battery {
        if b.charging {
            let mut text = format!("Chargin' · {} %", b.percent);
            if let (Some(m), true) = (b.full_in_min, b.percent < 100) {
                let full = Instant { secs: f.now.secs + m as i64 * 60 };
                text.push_str(&format!(" · full by {}", hhmm(full)));
            }
            details.push(Span { glyph: Some(Glyph::Battery), text, tap: Tap::Battery });
        } else if b.percent <= LOW_BATTERY {
            details.push(Span { glyph: Some(Glyph::Battery), text: format!("{} %", b.percent), tap: Tap::Battery });
        }
    }
    Lowdown { headline, weather, details, date_short: f.date_short.clone(), date_long: f.date_long.clone() }
}

/// What a lowdown widget of `cols` × `rows` grid cells shows (Design: default
/// 4×1, min 2×1, max 4×2). One row: headline (+ weather from 4 cells wide);
/// 2 cells wide, a date headline shortens. Two or more rows add the quiet line.
pub fn fit(g: &Lowdown, cols: u32, rows: u32) -> Lowdown {
    let mut out = g.clone();
    if rows < 2 {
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
/// ellipsizes to "S...": the weather segment (`WEATHER_CHROME` dp plus its
/// text) gives way first, then the date takes its short form.
pub fn fit_width(g: &Lowdown, cols: u32, rows: u32, avail: f32, char_w: f32) -> Lowdown {
    fit_room(g, cols, rows, avail, |s| s.chars().count() as f32 * char_w)
}

/// [`fit_width`] with `w` giving the drawn width (dp) of an H2 string —
/// the UI passes the real text-system measure, so the weather stays
/// whenever it truly fits. `avail` is the padded slot; the long-press
/// ring's border (`RING_BORDER` each side) always comes off it, and each
/// measured width is rounded up plus `FIT_SLACK` for shaping / snapping.
pub fn fit_measured(g: &Lowdown, cols: u32, rows: u32, avail: f32, mut w: impl FnMut(&str) -> f32) -> Lowdown {
    fit_room(g, cols, rows, avail - 2.0 * RING_BORDER, |s| w(s).ceil() + FIT_SLACK)
}

/// The lowdown ring's border (dp per side) while its menu is open.
pub const RING_BORDER: f32 = 2.0;
/// Safety margin (dp) added to each measured H2 width.
pub const FIT_SLACK: f32 = 2.0;

fn fit_room(g: &Lowdown, cols: u32, rows: u32, avail: f32, mut w: impl FnMut(&str) -> f32) -> Lowdown {
    let mut out = fit(g, cols, rows);
    if out.headline.tap != Tap::Calendar {
        return out;
    }
    // The date adapts to the room: the long form when it fits beside the
    // weather (or alone when there is none), else the usual one.
    if !g.date_long.is_empty() && cols > 2 {
        let wx = out.weather.as_ref().map_or(0.0, |x| WEATHER_CHROME + w(&x.text));
        if w(&g.date_long) + wx <= avail {
            out.headline.text = g.date_long.clone();
            return out;
        }
    }
    let head = w(&out.headline.text);
    if let Some(wx) = &out.weather {
        if head + WEATHER_CHROME + w(&wx.text) > avail {
            out.weather = None;
        }
    }
    if out.weather.is_none() && head > avail && !g.date_short.is_empty() {
        out.headline.text = g.date_short.clone();
    }
    out
}

/// Line 1 room the weather segment takes besides its text: divider, gaps, glyph.
pub const WEATHER_CHROME: f32 = 1.0 + 8.0 + 8.0 + 16.0 + 8.0;

fn age(min: u32) -> String {
    if min < 60 { format!("{min} min ago") } else if min < 48 * 60 { format!("{} h ago", min / 60) } else { format!("{} d ago", min / 1440) }
}

/// 24 h wall clock of a local-time instant.
/// One-line sample for the widget picker: today's short date (headline when
/// there is none) and the weather, e.g. "Sat, Nov 28 · 64°". `None` → the
/// lowdown hasn't composed yet.
pub fn preview_line(g: Option<&Lowdown>) -> String {
    let Some(g) = g else { return "The lowdown, hangin' tight".into() };
    let date = if g.date_short.is_empty() { g.headline.text.clone() } else { g.date_short.clone() };
    match &g.weather { Some(w) if !w.text.is_empty() => format!("{date} · {}", w.text), _ => date }
}

pub fn hhmm(t: Instant) -> String {
    let m = t.secs.div_euclid(60).rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: i64, m: i64) -> Instant { Instant { secs: 20_000 * 86_400 + h * 3600 + m * 60 } }
    pub(super) fn base_facts() -> Facts { base() }
    fn base() -> Facts {
        Facts { now: at(12, 35), date: "Fri, Nov 23".into(), date_short: "Fri 23".into(), date_long: String::new(), event: None, alarm: None, battery: None, weather: None }
    }
    fn ev(h: i64, m: i64) -> Event {
        Event { title: "Standup".into(), start: at(h, m), time_range: "13:00 – 13:30".into(), location: Some("Room 3".into()), id: 7, colour: None }
    }

    #[test]
    fn fit_width_drops_weather_before_cutting_the_date() {
        let w = Weather { temp: "12°".into(), glyph: WeatherGlyph::Cloud, age_min: 0 };
        let g = compose(&Facts { weather: Some(w), ..base() });
        // Roomy: date and weather both stay.
        let f = fit_width(&g, 4, 1, 400.0, 14.4);
        assert_eq!(f.headline.text, "Fri, Nov 23");
        assert!(f.weather.is_some());
        // 4 of 6 columns (~240 dp): the weather gives way, the date is whole.
        let f = fit_width(&g, 4, 1, 220.0, 14.4);
        assert_eq!(f.headline.text, "Fri, Nov 23");
        assert!(f.weather.is_none());
        // Narrower still: the short date, never an ellipsized long one.
        let f = fit_width(&g, 3, 1, 120.0, 14.4);
        assert_eq!(f.headline.text, "Fri 23");
    }

    #[test]
    fn fit_measured_keeps_weather_whenever_it_truly_fits() {
        let w = Weather { temp: "12°".into(), glyph: WeatherGlyph::Cloud, age_min: 0 };
        let g = compose(&Facts { weather: Some(w), ..base() });
        // Narrow real glyphs (~10 dp/char, fractional like real advances).
        let m = |s: &str| s.chars().count() as f32 * 10.0 - 0.4;
        // The 14.4 dp/char estimate would drop it at 220; the measure keeps it.
        assert!(fit_width(&g, 5, 1, 220.0, 14.4).weather.is_none());
        let f = fit_measured(&g, 5, 1, 220.0, m);
        assert!(f.weather.is_some());
        assert_eq!(f.headline.text, "Fri, Nov 23");
        // Exact fit: ceil'd widths + slack each, plus chrome and the ring border.
        let need = (110.0 + FIT_SLACK) + WEATHER_CHROME + (30.0 + FIT_SLACK) + 2.0 * RING_BORDER;
        assert!(fit_measured(&g, 5, 1, need, m).weather.is_some());
        // 4 dp less (the ring's width): the weather goes, the date stays whole.
        let f = fit_measured(&g, 5, 1, need - 4.0, m);
        assert!(f.weather.is_none());
        assert_eq!(f.headline.text, "Fri, Nov 23");
        let f = fit_measured(&g, 5, 1, need - 0.5, m);
        assert!(f.weather.is_none());
        // Too narrow for the long date: the short one, never "S...".
        let f = fit_measured(&g, 5, 1, 100.0, m);
        assert_eq!(f.headline.text, "Fri 23");
        // The long date alone needs its slack and the ring too.
        let head = 110.0 + FIT_SLACK + 2.0 * RING_BORDER;
        let g2 = compose(&base());
        assert_eq!(fit_measured(&g2, 5, 1, head, m).headline.text, "Fri, Nov 23");
        assert_eq!(fit_measured(&g2, 5, 1, head - 4.0, m).headline.text, "Fri 23");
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
        let g = compose(&Facts { event: Some(ev(13, 0)), ..base() });
        assert_eq!(g.headline.text, "Standup in 25 min");
        assert_eq!(g.headline.tap, Tap::Event(7));
        assert_eq!(g.details[0].text, "13:00 – 13:30 · Room 3");
    }

    #[test]
    fn far_event_stays_quiet() {
        let g = compose(&Facts { event: Some(ev(14, 0)), ..base() });
        assert_eq!(g.headline.text, "Fri, Nov 23");
        assert!(g.details.is_empty());
    }

    #[test]
    fn alarm_only_within_12h() {
        let g = compose(&Facts { alarm: Some((at(23, 0), "23:00".into())), ..base() });
        assert_eq!(g.details[0].text, "23:00");
        let g = compose(&Facts { alarm: Some((Instant { secs: at(12, 35).secs + 13 * 3600 }, "x".into())), ..base() });
        assert!(g.details.is_empty());
    }

    #[test]
    fn battery_only_low_or_charging() {
        let b = |p, c| Some(Battery { percent: p, charging: c, full_in_min: Some(155) });
        assert!(compose(&Facts { battery: b(64, false), ..base() }).details.is_empty());
        assert_eq!(compose(&Facts { battery: b(15, false), ..base() }).details[0].text, "15 %");
        assert_eq!(compose(&Facts { battery: b(64, true), ..base() }).details[0].text, "Chargin' · 64 % · full by 15:10");
    }

    #[test]
    fn fits_widget_sizes() {
        let w = Some(Weather { temp: "14°".into(), glyph: WeatherGlyph::Cloud, age_min: 0 });
        let g = compose(&Facts { weather: w, battery: Some(Battery { percent: 9, charging: false, full_in_min: None }), ..base() });
        let f = fit(&g, 4, 1);
        assert!(f.weather.is_some() && f.details.is_empty() && f.headline.text == "Fri, Nov 23");
        let f = fit(&g, 3, 1);
        assert!(f.weather.is_none() && f.headline.text == "Fri, Nov 23");
        assert_eq!(fit(&g, 2, 1).headline.text, "Fri 23");
        assert_eq!(fit(&g, 4, 2).details.len(), 1);
        // An event headline never shortens to the date.
        let e = compose(&Facts { event: Some(ev(13, 0)), ..base() });
        assert_eq!(fit(&e, 2, 1).headline.text, "Standup in 25 min");
    }

    #[test]
    fn stale_weather_shows_age() {
        let w = |a| Some(Weather { temp: "14°".into(), glyph: WeatherGlyph::Cloud, age_min: a });
        assert_eq!(compose(&Facts { weather: w(30), ..base() }).weather.unwrap().text, "14°");
        assert_eq!(compose(&Facts { weather: w(300), ..base() }).weather.unwrap().text, "14° · 5 h ago");
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    fn g(date: &str, w: Option<&str>) -> Lowdown {
        Lowdown { headline: Span { glyph: None, text: "Saturday, November 28".into(), tap: Tap::Calendar }, date_short: date.into(), date_long: String::new(),
                  weather: w.map(|t| Span { glyph: None, text: t.into(), tap: Tap::Weather }), details: vec![] }
    }
    #[test]
    fn preview_is_live_not_hardcoded() {
        assert_eq!(preview_line(Some(&g("Sat, Nov 28", Some("64°")))), "Sat, Nov 28 · 64°");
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
        assert_eq!(fit_room(&g, 4, 2, 400.0, w).headline.text, "Monday, November 30th");
        assert_eq!(fit_room(&g, 4, 2, 150.0, w).headline.text, g.headline.text);
    }

}
