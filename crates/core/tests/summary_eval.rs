//! Lowdown summary model eval (Phase 9): realistic days → the model → the app's own
//! `lowdown_summary::check`. Ignored by default; run against a Mummu server:
//!   MUMMU_URL=127.0.0.1:8095 MUMMU_MODEL=<id> cargo test -p tang-core --test summary_eval -- --ignored --nocapture
//! Prints one line per day (PASS/FAIL + the text) and the pass rate.

use std::io::{Read, Write};
use tang_core::lowdown::{rank, Battery, Event, Facts, Instant, SelfStatus, Signals, Weather, WeatherGlyph};
use tang_core::lowdown_summary::{check, messages, slots, Turn};

const DAY: i64 = 20_000;
fn at(h: i64, m: i64) -> Instant {
    Instant { secs: DAY * 86_400 + h * 3600 + m * 60 }
}
fn base(h: i64, m: i64) -> Facts {
    Facts {
        now: at(h, m),
        date: "Wed, Dec 24".into(),
        date_short: "Wed 24".into(),
        date_long: "Wednesday, December 24th".into(),
        event: None,
        day: vec![],
        alarm: None,
        battery: None,
        weather: None,
    }
}
fn ev(title: &str, h: i64, m: i64, dur: i64, place: Option<&str>) -> Event {
    let s = at(h, m);
    Event {
        title: title.into(),
        start: s,
        time_range: String::new(),
        location: place.map(Into::into),
        id: h * 100 + m,
        colour: None,
        end: Some(Instant { secs: s.secs + dur * 60 }),
        all_day: false,
        calendar_id: "c".into(),
        self_status: SelfStatus::Accepted,
    }
}
fn aday(title: &str) -> Event {
    Event { all_day: true, start: at(0, 0), end: Some(at(23, 59)), ..ev(title, 0, 0, 0, None) }
}
fn wx(t: &str) -> Weather {
    Weather { temp: t.into(), glyph: WeatherGlyph::Cloud, age_min: 0, turn: None }
}

fn days() -> Vec<(&'static str, Facts)> {
    let mut v = Vec::new();
    let mut f = base(7, 10);
    f.day = vec![ev("Standup", 9, 30, 15, None), ev("Design review", 11, 0, 60, Some("Room 4")), ev("Dentist", 15, 0, 45, Some("Main St"))];
    f.weather = Some(wx("41°"));
    v.push(("morning, three thangs", f));
    let mut f = base(9, 5);
    f.day = vec![ev("Standup with Sam", 9, 30, 15, Some("Room 4")), ev("Lunch with Priya", 12, 30, 60, Some("Cafe Rio"))];
    v.push(("next up soon", f));
    let mut f = base(10, 0);
    f.day = vec![ev("Budget sync", 10, 30, 30, None), ev("Hiring panel", 10, 45, 60, None)];
    v.push(("clash", f));
    let mut f = base(13, 0);
    f.day = vec![aday("Mom's birthday"), ev("1:1 with Jo", 16, 0, 30, None)];
    f.weather = Some(wx("55°"));
    v.push(("all day + afternoon", f));
    let mut f = base(14, 20);
    f.day = vec![ev("Flight to Denver", 14, 0, 180, None)];
    f.battery = Some(Battery { percent: 14, charging: false, full_in_min: None });
    v.push(("low battery mid-event", f));
    let mut f = base(20, 30);
    f.day = vec![ev("Gym", 6, 30, 60, None), ev("Gym", 24 + 6, 30, 60, None)];
    v.push(("evening, tomorrow first", f));
    let mut f = base(11, 0);
    f.weather = Some(wx("62°"));
    v.push(("empty day", f));
    let mut f = base(8, 0);
    f.day = (0..9).map(|i| ev(&format!("Interview {}", i + 1), 9 + i, 0, 45, None)).collect();
    v.push(("packed day", f));
    v
}

fn ask(url: &str, model: &str, chat: &[Turn]) -> Result<String, String> {
    let body = serde_json::json!({
        "model": model,
        "messages": chat.iter().map(|(r, t)| serde_json::json!({"role": r, "content": t})).collect::<Vec<_>>(),
        "max_tokens": 64,
        "temperature": 0.0,
    })
    .to_string();
    let mut s = std::net::TcpStream::connect(url).map_err(|e| e.to_string())?;
    // Mummu 0.7.1/0.8.0 CPU teams can lock up (fix in 0.8.1): a stuck request is an error, not a hang.
    let limit = std::time::Duration::from_secs(std::env::var("MUMMU_TIMEOUT_S").ok().and_then(|v| v.parse().ok()).unwrap_or(120));
    s.set_read_timeout(Some(limit)).map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(limit)).map_err(|e| e.to_string())?;
    write!(s, "POST /v1/chat/completions HTTP/1.1\r\nHost: {url}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).map_err(|e| e.to_string())?;
    let mut r = String::new();
    s.read_to_string(&mut r).map_err(|e| e.to_string())?;
    let json = r.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
    // Chunked replies: take the first {...} span.
    let json = &json[json.find('{').unwrap_or(0)..=json.rfind('}').unwrap_or(json.len().saturating_sub(1))];
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("{e}: {r}"))?;
    v["choices"][0]["message"]["content"].as_str().map(str::to_string).ok_or_else(|| r.clone())
}

#[test]
#[ignore]
fn summary_eval() {
    let url = std::env::var("MUMMU_URL").unwrap_or_else(|_| "127.0.0.1:8095".into());
    let model = std::env::var("MUMMU_MODEL").unwrap_or_default();
    let (mut pass, mut n) = (0, 0);
    for (name, f) in days() {
        let ranked = rank(&f, &Signals::default());
        let s = slots(&ranked);
        let hour = ((f.now.secs / 3600) % 24) as u8;
        let t0 = std::time::Instant::now();
        let out = ask(&url, &model, &messages(&s, hour));
        let ms = t0.elapsed().as_millis();
        n += 1;
        match out {
            Ok(o) => {
                let o = o.trim().trim_matches('"').trim().to_string();
                let ok = check(&o, &s);
                pass += ok as u32;
                println!("{} [{name}] {ms} ms: {o}", if ok { "PASS" } else { "FAIL" });
            }
            Err(e) => println!("ERR  [{name}] {e}"),
        }
    }
    println!("SUMMARY {model}: {pass}/{n} passed the check");
}
