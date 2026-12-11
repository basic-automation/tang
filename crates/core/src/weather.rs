//! Weather for the lowdown (Phase 6): opt-in prefs, Open-Meteo forecast and
//! geocoding JSON, and what the lowdown / details sheet show. Pure: the Java
//! side does the network (charging + unmetered job) and writes the raw JSON.

use serde::{Deserialize, Serialize};

use crate::lowdown::{Weather, WeatherGlyph};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    #[default]
    Celsius,
    Fahrenheit,
}

impl Units {
    pub fn label(self) -> &'static str {
        match self { Units::Celsius => "°C", Units::Fahrenheit => "°F" }
    }
}

/// `[weather]` in layout.toml. Off by default; nothing is fetched before
/// the user taps Turn on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherPrefs {
    pub enabled: bool,
    /// Display name of the typed city, e.g. "Berlin, Germany".
    pub place: String,
    pub lat: f64,
    pub lon: f64,
    pub units: Units,
    /// Refresh interval in hours (background job: charging + unmetered; home also fetches on view when stale).
    pub refresh_h: u8,
}

pub const REFRESH_CHOICES: [u8; 3] = [2, 4, 6];

impl Default for WeatherPrefs {
    fn default() -> Self {
        WeatherPrefs { enabled: false, place: String::new(), lat: 0.0, lon: 0.0, units: Units::Celsius, refresh_h: 2 }
    }
}

impl WeatherPrefs {
    pub fn has_place(&self) -> bool {
        !self.place.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// Open-Meteo geocoding (`/v1/search`) → best matches.
pub fn parse_places(json: &str) -> Vec<Place> {
    #[derive(Deserialize)]
    struct R { #[serde(default)] results: Vec<P> }
    #[derive(Deserialize)]
    struct P { name: String, latitude: f64, longitude: f64, #[serde(default)] admin1: Option<String>, #[serde(default)] country: Option<String> }
    let Ok(r) = serde_json::from_str::<R>(json) else { return vec![] };
    r.results
        .into_iter()
        .map(|p| {
            let mut name = p.name;
            for extra in [p.admin1, p.country].into_iter().flatten() {
                if !extra.is_empty() && !name.contains(&extra) {
                    name.push_str(", ");
                    name.push_str(&extra);
                }
            }
            Place { name, lat: p.latitude, lon: p.longitude }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hour {
    /// "Right now", or the hour in the app's clock format ("3 PM" / "15:00").
    pub label: String,
    pub temp: f64,
    pub glyph: WeatherGlyph,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Forecast {
    pub temp: f64,
    pub feels: f64,
    pub high: f64,
    pub low: f64,
    pub code: u16,
    /// Up to 6 hours from the current hour.
    pub hours: Vec<Hour>,
    /// Unix seconds (UTC) when fetched.
    pub fetched_at: i64,
    /// First wet hour later today (local hour, sky) when it's dry now: "Rain at 5".
    pub turn: Option<(u8, WeatherGlyph)>,
}

fn wet(g: WeatherGlyph) -> bool { matches!(g, WeatherGlyph::Rain | WeatherGlyph::Snow | WeatherGlyph::Storm) }

/// WMO weather interpretation codes (Open-Meteo `weather_code`).
pub fn glyph_for(code: u16) -> WeatherGlyph {
    match code {
        0 | 1 => WeatherGlyph::Clear,
        2 | 3 => WeatherGlyph::Cloud,
        45 | 48 => WeatherGlyph::Fog,
        51..=67 | 80..=82 => WeatherGlyph::Rain,
        71..=77 | 85 | 86 => WeatherGlyph::Snow,
        95..=99 => WeatherGlyph::Storm,
        _ => WeatherGlyph::Cloud,
    }
}

pub fn condition(code: u16) -> &'static str {
    match code {
        0 => "Got Clear Skies",
        1 => "'Bout Pretty",
        2 => "A few thangs up there",
        3 => "Obscured",
        45 | 48 => "Cain't See Shit",
        51..=57 => "Drizzlin'",
        61..=67 => "Pourin'",
        71..=77 => "Duh Hell?!?",
        80..=82 => "Showerin'",
        85 | 86 => "Who dis is?",
        95..=99 => "Got damn",
        _ => "—",
    }
}

/// The job's file: `{"fetched_at": <unix s>, "forecast": <Open-Meteo body>}`.
/// `forecast` must be requested with `timezone=auto`, so hourly times are
/// local "YYYY-MM-DDTHH:MM" and `current.time` picks the current hour.
pub fn parse_forecast(json: &str) -> Option<Forecast> {
    #[derive(Deserialize)]
    struct File { fetched_at: i64, forecast: F }
    #[derive(Deserialize)]
    struct F { current: Cur, hourly: Hourly, daily: Daily }
    #[derive(Deserialize)]
    struct Cur { time: String, temperature_2m: f64, apparent_temperature: f64, weather_code: u16 }
    #[derive(Deserialize)]
    struct Hourly { time: Vec<String>, temperature_2m: Vec<f64>, weather_code: Vec<u16> }
    #[derive(Deserialize)]
    struct Daily { temperature_2m_max: Vec<f64>, temperature_2m_min: Vec<f64> }
    let f: File = serde_json::from_str(json).ok()?;
    let c = &f.forecast.current;
    let hour = c.time.get(..13)?; // "YYYY-MM-DDTHH"
    let h = &f.forecast.hourly;
    let start = h.time.iter().position(|t| t.starts_with(hour)).unwrap_or(0);
    let hours = (start..h.time.len().min(start + 6))
        .filter_map(|i| {
            // "Right now" is the current observation, not the top-of-hour
            // forecast, so it always agrees with the sheet's header.
            if i == start {
                return Some(Hour { label: "Right now".to_string(), temp: c.temperature_2m, glyph: glyph_for(c.weather_code) });
            }
            let label = crate::clock::hour(h.time[i].get(11..13)?.parse().ok()?);
            Some(Hour { label, temp: *h.temperature_2m.get(i)?, glyph: glyph_for(*h.weather_code.get(i)?) })
        })
        .collect();
    // Hourly summary (Phase 9): the rest of today only (same date prefix), from the same fetch.
    let today = c.time.get(..10)?;
    let turn = if wet(glyph_for(c.weather_code)) { None } else {
        (start + 1..h.time.len())
            .take_while(|&i| h.time[i].starts_with(today))
            .find_map(|i| {
                let g = glyph_for(*h.weather_code.get(i)?);
                let hr: u8 = h.time[i].get(11..13)?.parse().ok()?;
                wet(g).then_some((hr, g))
            })
    };
    Some(Forecast {
        turn,
        temp: c.temperature_2m,
        feels: c.apparent_temperature,
        high: *f.forecast.daily.temperature_2m_max.first()?,
        low: *f.forecast.daily.temperature_2m_min.first()?,
        code: c.weather_code,
        hours,
        fetched_at: f.fetched_at,
    })
}

pub fn deg(t: f64) -> String {
    format!("{}°", t.round() as i64)
}

/// The lowdown's inline weather from a cached forecast; `now_utc` in unix s.
pub fn lowdown_weather(f: &Forecast, now_utc: i64) -> Weather {
    Weather { temp: deg(f.temp), glyph: glyph_for(f.code), age_min: ((now_utc - f.fetched_at).max(0) / 60) as u32, turn: f.turn }
}

/// "Updated 12 min ago".
pub fn updated(f: &Forecast, now_utc: i64) -> String {
    let m = (now_utc - f.fetched_at).max(0) / 60;
    if m < 1 { "Fresh as hell".into() } else if m < 60 { format!("Rang in {m} min ago") } else if m < 48 * 60 { format!("Rang in {} h ago", m / 60) } else { format!("Rang in {} d ago", m / 1440) }
}

/// Minimum spacing between fetch-on-view attempts (successful or not).
pub const VIEW_FETCH_SPACING_S: i64 = 15 * 60;

/// Fetch-on-view: home just became visible. Fetch when the cache is missing
/// or older than `refresh_h`, but not more than once per
/// [`VIEW_FETCH_SPACING_S`] (a failing network must not retry every resume).
pub fn needs_view_fetch(fetched_at: Option<i64>, last_attempt: Option<i64>, now_utc: i64, refresh_h: u8) -> bool {
    if last_attempt.is_some_and(|a| now_utc - a < VIEW_FETCH_SPACING_S && now_utc >= a) {
        return false;
    }
    match fetched_at {
        None => true,
        Some(t) => now_utc - t >= refresh_h.max(1) as i64 * 3600,
    }
}

/// Open-Meteo forecast URL: only coordinates and units leave the device.
pub fn forecast_url(p: &WeatherPrefs) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,apparent_temperature,weather_code\
&hourly=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&forecast_days=2&timezone=auto{}",
        p.lat,
        p.lon,
        if p.units == Units::Fahrenheit { "&temperature_unit=fahrenheit" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{"fetched_at": 1000, "forecast": {
      "current": {"time": "2026-11-24T14:15", "temperature_2m": 13.6, "apparent_temperature": 11.2, "weather_code": 3},
      "hourly": {"time": ["2026-11-24T13:00","2026-11-24T14:00","2026-11-24T15:00","2026-11-24T16:00","2026-11-24T17:00","2026-11-24T18:00","2026-11-24T19:00","2026-11-24T20:00"],
                 "temperature_2m": [13,12,13,12,11,10,9,8], "weather_code": [3,0,61,61,2,0,0,0]},
      "daily": {"temperature_2m_max": [15.4, 12], "temperature_2m_min": [7.6, 5]}}}"#;

    #[test]
    fn forecast_from_job_file() {
        let f = parse_forecast(FILE).unwrap();
        assert_eq!(deg(f.temp), "14°");
        assert_eq!((deg(f.high), deg(f.low)), ("15°".into(), "8°".into()));
        assert_eq!(f.hours.len(), 6);
        assert_eq!(f.hours[0].label, "Right now");
        // Right now = the current observation (13.6, code 3), not hourly 14:00 (12, code 0).
        assert_eq!(deg(f.hours[0].temp), deg(f.temp));
        assert_eq!(f.hours[0].glyph, glyph_for(f.code));
        assert_ne!(f.hours[0].glyph, glyph_for(0));
        assert_eq!(f.hours[1].label, "3 PM");
        assert_eq!(f.hours[1].glyph, WeatherGlyph::Rain);
        assert_eq!(condition(f.code), "Obscured");
        let w = lowdown_weather(&f, 1000 + 4 * 3600);
        assert_eq!((w.temp.as_str(), w.age_min), ("14°", 240));
        assert_eq!(updated(&f, 1000 + 12 * 60), "Rang in 12 min ago");
    }

    #[test]
    fn hourly_turn_is_the_first_wet_hour_later_today() {
        let f = parse_forecast(FILE).unwrap();
        assert_eq!(f.turn, Some((15, WeatherGlyph::Rain)));
        assert_eq!(lowdown_weather(&f, 1000).turn, Some((15, WeatherGlyph::Rain)));
        // Already raining now → no turn.
        assert_eq!(parse_forecast(&FILE.replace("\"weather_code\": 3}", "\"weather_code\": 61}")).unwrap().turn, None);
        // Wet only tomorrow → no turn today.
        let tomorrow = FILE.replace("[3,0,61,61,2,0,0,0]", "[3,0,0,0,0,0,0,61]").replace("2026-11-24T20:00", "2026-11-25T08:00");
        assert_eq!(parse_forecast(&tomorrow).unwrap().turn, None);
    }

    #[test]
    fn bad_file_is_none() {
        assert!(parse_forecast("{}").is_none());
        assert!(parse_forecast("not json").is_none());
    }

    #[test]
    fn places_with_region() {
        let p = parse_places(r#"{"results":[{"name":"Berlin","latitude":52.52,"longitude":13.41,"admin1":"State of Berlin","country":"Germany"}]}"#);
        assert_eq!(p[0].name, "Berlin, State of Berlin, Germany");
        assert!(parse_places(r#"{"generationtime_ms":0.1}"#).is_empty());
    }

    #[test]
    fn url_sends_only_coordinates_and_units() {
        let p = WeatherPrefs { enabled: true, place: "Berlin".into(), lat: 52.5200, lon: 13.4050, units: Units::Fahrenheit, refresh_h: 2 };
        let u = forecast_url(&p);
        assert!(u.contains("latitude=52.52&longitude=13.40") || u.contains("longitude=13.41"));
        assert!(u.contains("temperature_unit=fahrenheit") && !u.contains("Berlin"));
    }

    #[test]
    fn prefs_default_off() {
        let p: WeatherPrefs = toml::from_str("").unwrap();
        assert!(!p.enabled && p.refresh_h == 2);
    }

    #[test]
    fn view_fetch_staleness() {
        let h = 3600;
        // Missing cache: fetch.
        assert!(needs_view_fetch(None, None, 10 * h, 2));
        // Fresh: no fetch.
        assert!(!needs_view_fetch(Some(9 * h), None, 10 * h, 2));
        // Exactly refresh_h old: fetch.
        assert!(needs_view_fetch(Some(8 * h), None, 10 * h, 2));
        // The bug: 17 h old.
        assert!(needs_view_fetch(Some(0), None, 17 * h, 2));
        // Respects longer interval.
        assert!(!needs_view_fetch(Some(5 * h), None, 10 * h, 6));
        // Spacing: tried 5 min ago, still stale -> wait.
        assert!(!needs_view_fetch(Some(0), Some(17 * h - 300), 17 * h, 2));
        assert!(!needs_view_fetch(None, Some(17 * h - 300), 17 * h, 2));
        // Spacing elapsed: try again.
        assert!(needs_view_fetch(Some(0), Some(17 * h - VIEW_FETCH_SPACING_S), 17 * h, 2));
        // Clock went backwards past the last attempt: do not get stuck.
        assert!(needs_view_fetch(Some(0), Some(20 * h), 17 * h, 2));
        // refresh_h 0 treated as 1 h.
        assert!(!needs_view_fetch(Some(10 * h - 60), None, 10 * h, 0));
    }
}
