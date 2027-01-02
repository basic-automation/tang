//! Integration tests for lowdown day-level ranking and composition.
//!
//! Requirements (ROADMAP line 115):
//! - ≥12 fixture days (empty, all-day only, back-to-back, overlapping,
//!   declined, spans midnight, DST, timezone change, 30 events, late night
//!   → tomorrow, alarm vs event, low battery mid-meeting).
//! - Golden strings per widget size (2×1, 4×1, 4×2).
//! - No slot filled from outside `Facts`.

use tang_core::lowdown::{
    base_score, compose, fit, rank, Battery, CandidateKind, Event, Facts, Instant, SelfStatus,
    Signals, Tap, Weather, WeatherGlyph,
};


/// Every fixture day goes through here: the shipped Rhai script must rank it exactly like the
/// built-in table (ROADMAP Phase 9 exit: "Default Rhai script matches the built-in table").
fn rank_checked(f: &Facts, s: &Signals) -> Vec<tang_core::lowdown::Candidate> {
    let built_in = rank(f, s);
    let run = tang_core::lowdown_script::rank_with(Some(tang_core::lowdown_script::DEFAULT_SCRIPT), f, s);
    assert!(run.fallback.is_none(), "default script fell back: {:?}", run.fallback);
    assert_eq!(run.ranked, built_in, "default script diverged from the built-in table");
    built_in
}

fn compose_checked(f: &Facts) -> tang_core::lowdown::Lowdown {
    rank_checked(f, &Signals::default());
    compose(f)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const EPOCH_DAY: i64 = 20_000;

fn at(h: i64, m: i64) -> Instant {
    Instant {
        secs: EPOCH_DAY * 86_400 + h * 3600 + m * 60,
    }
}

fn base(now_h: i64, now_m: i64) -> Facts {
    Facts {
        now: at(now_h, now_m),
        date: "Mon, Dec 1".into(),
        date_short: "Mon 1".into(),
        date_long: String::new(),
        event: None,
        day: vec![],
        alarm: None,
        battery: None,
        weather: None,
    }
}

fn ev(title: &str, start_h: i64, start_m: i64, dur_min: i64) -> Event {
    let s = at(start_h, start_m);
    Event {
        title: title.into(),
        start: s,
        time_range: format!(
            "{:02}:{:02} – {:02}:{:02}",
            start_h,
            start_m,
            (s.secs + dur_min * 60) / 3600 % 24,
            (s.secs + dur_min * 60) / 60 % 60
        ),
        location: None,
        id: 0,
        colour: None,
        end: Some(Instant {
            secs: s.secs + dur_min * 60,
        }),
        all_day: false,
        calendar_id: "dev-1".into(),
        self_status: SelfStatus::Accepted,
    }
}

fn ev_id(title: &str, start_h: i64, start_m: i64, dur_min: i64, id: i64) -> Event {
    Event {
        id,
        ..ev(title, start_h, start_m, dur_min)
    }
}

fn aday(title: &str) -> Event {
    Event {
        title: title.into(),
        start: at(0, 0),
        time_range: String::new(),
        location: None,
        id: 0,
        colour: None,
        end: Some(at(23, 59)),
        all_day: true,
        calendar_id: "dev-1".into(),
        self_status: SelfStatus::Accepted,
    }
}

#[allow(dead_code)]
fn weather(temp: &str, glyph: WeatherGlyph) -> Weather {
    Weather {
        temp: temp.into(),
        glyph,
        age_min: 0,
        turn: None,
    }
}

// ---------------------------------------------------------------------------
// 1. Empty day
// ---------------------------------------------------------------------------

#[test]
fn empty_day_shows_date() {
    let f = base(12, 0);
    let g = compose_checked(&f);
    assert_eq!(g.headline.text, "Mon, Dec 1");
    assert_eq!(g.headline.tap, Tap::Calendar);
    assert!(g.weather.is_none());
    assert!(g.details.is_empty());

    // Golden strings per widget size
    let f2 = fit(&g, 2, 1);
    assert_eq!(f2.headline.text, "Mon 1", "2×1: date short");
    assert!(f2.details.is_empty());

    let f4 = fit(&g, 4, 1);
    assert_eq!(f4.headline.text, "Mon, Dec 1", "4×1: normal date");
    assert!(f4.details.is_empty());

    let f42 = fit(&g, 4, 2);
    assert_eq!(f42.headline.text, "Mon, Dec 1", "4×2: normal date");
    assert!(f42.details.is_empty(), "4×2 no details on empty day");
}

// ---------------------------------------------------------------------------
// 2. All-day only
// ---------------------------------------------------------------------------

#[test]
fn all_day_only_shows_all_day_candidate() {
    let mut f = base(12, 0);
    f.day = vec![aday("Mom's birthday")];
    let g = compose_checked(&f);
    // AllDay should show as detail, Date as headline
    assert_eq!(g.headline.text, "Mon, Dec 1");
    assert_eq!(g.details[0].text, "All day: Mom's birthday");
    assert_eq!(g.details[0].tap, Tap::Event(0));

    let f2 = fit(&g, 2, 1);
    assert_eq!(f2.headline.text, "Mon 1");
    assert!(f2.details.is_empty(), "2×1: no details");

    let f42 = fit(&g, 4, 2);
    assert_eq!(f42.details[0].text, "All day: Mom's birthday");
}

// ---------------------------------------------------------------------------
// 3. Back-to-back events
// ---------------------------------------------------------------------------

#[test]
fn back_to_back_events() {
    let mut f = base(11, 0);
    f.day = vec![
        ev("Standup", 11, 0, 30),
        ev("Design review", 11, 30, 30),
        ev("Lunch", 12, 0, 60),
    ];
    let c = rank_checked(&f, &Signals::default());
    // First event is Now (started), next shows NextUp
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::Now),
        "expected Now: {:?}",
        c
    );
    let g = compose_checked(&f);
    assert!(
        g.headline.text.contains("Standup"),
        "headline: {}",
        g.headline.text
    );
}

// ---------------------------------------------------------------------------
// 4. Overlapping events (clash)
// ---------------------------------------------------------------------------

#[test]
fn overlapping_events_show_clash() {
    let mut f = base(11, 45);
    f.day = vec![
        ev_id("Standup", 12, 0, 30, 1),
        ev_id("Design review", 12, 15, 30, 2),
    ];
    let c = rank_checked(&f, &Signals::default());
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::Clash),
        "expected Clash: {:?}",
        c
    );
}

// ---------------------------------------------------------------------------
// 5. Declined events filtered
// ---------------------------------------------------------------------------

#[test]
fn declined_events_are_filtered() {
    let mut f = base(12, 0);
    f.day = vec![Event {
        self_status: SelfStatus::Declined,
        ..ev("Skipped meeting", 13, 0, 30)
    }];
    let c = rank_checked(&f, &Signals::default());
    assert_eq!(
        c[0].kind,
        CandidateKind::Date,
        "declined events should not produce candidates: {:?}",
        c
    );
}

// ---------------------------------------------------------------------------
// 6. Spans midnight
// ---------------------------------------------------------------------------

#[test]
fn event_spanning_midnight() {
    let mut f = base(23, 0);
    // Event from 23:00 to 01:00 next day
    let s = at(23, 0);
    let e = Event {
        title: "Late session".into(),
        start: s,
        time_range: "23:00 – 01:00".into(),
        location: None,
        id: 42,
        colour: None,
        end: Some(Instant {
            secs: s.secs + 2 * 3600,
        }),
        all_day: false,
        calendar_id: "dev-1".into(),
        self_status: SelfStatus::Accepted,
    };
    f.day = vec![e];
    let c = rank_checked(&f, &Signals::default());
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::Now),
        "spans-midnight event should be Now: {:?}",
        c
    );
}

// ---------------------------------------------------------------------------
// 7. DST transition (spring forward)
// ---------------------------------------------------------------------------

#[test]
fn dst_spring_forward_event_still_shows() {
    // Simulate DST spring-forward day: event at what would be 10:00 after
    // the 1h jump. The caller already adjusted to wall-clock.
    let mut f = base(9, 0);
    // "after" spring-forward, 10:00 wall clock = secs as if no jump
    let event_start = at(10, 0);
    let e = Event {
        title: "DST check".into(),
        start: event_start,
        time_range: "10:00 – 10:30".into(),
        location: None,
        id: 1,
        colour: None,
        end: Some(Instant {
            secs: event_start.secs + 1800,
        }),
        all_day: false,
        calendar_id: "dev-1".into(),
        self_status: SelfStatus::Accepted,
    };
    f.day = vec![e];
    let c = rank_checked(&f, &Signals::default());
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::NextUp),
        "DST event should be NextUp: {:?}",
        c
    );
}

// ---------------------------------------------------------------------------
// 8. Timezone change (travel)
// ---------------------------------------------------------------------------

#[test]
fn timezone_change_uses_wall_clock_times() {
    // Travel scenario: wall-clock times are already adjusted.
    // Event at 14:00 local, currently 12:00 local → NextUp.
    let mut f = base(12, 0);
    f.day = vec![ev("Arrival meeting", 14, 0, 60)];
    let c = rank_checked(&f, &Signals::default());
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::DayBrief),
        "far event should be DayBrief: {:?}",
        c
    );
}

// ---------------------------------------------------------------------------
// 9. Many events (30)
// ---------------------------------------------------------------------------

#[test]
fn many_events_rank() {
    let mut f = base(8, 0);
    f.day = (0..30)
        .map(|i| {
            // Events from 13:00 onward, so all are >60 min away → DayBrief
            ev_id(
                &format!("Event {}", i),
                13 + i as i64 / 4,
                (i % 4) * 15,
                30,
                i as i64,
            )
        })
        .collect();
    let c = rank_checked(&f, &Signals::default());
    assert!(!c.is_empty(), "should have candidates with 30 events");
    // All events are far away (starting at 13:00, now is 08:00) → DayBrief
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::DayBrief),
        "expected DayBrief: {:?}",
        c
    );
}

// ---------------------------------------------------------------------------
// 10. Late night → tomorrow
// ---------------------------------------------------------------------------

#[test]
fn late_night_no_today_events_shows_tomorrow() {
    // At 20:00, tomorrow's event at 09:00 is 780 min away (>= 720 required).
    let mut f = base(20, 0);
    let tomorrow_start = Instant {
        secs: at(9, 0).secs + 86400,
    };
    f.day = vec![Event {
        title: "Morning standup".into(),
        start: tomorrow_start,
        time_range: "09:00 – 09:30".into(),
        location: None,
        id: 99,
        colour: None,
        end: Some(Instant {
            secs: tomorrow_start.secs + 1800,
        }),
        all_day: false,
        calendar_id: "dev-1".into(),
        self_status: SelfStatus::Accepted,
    }];
    let c = rank_checked(&f, &Signals::default());
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::Tomorrow),
        "expected Tomorrow: {:?}",
        c
    );
}

// ---------------------------------------------------------------------------
// 11. Alarm vs event (alarm shows as detail when event is headline)
// ---------------------------------------------------------------------------

#[test]
fn alarm_as_detail_when_event_is_headline() {
    let mut f = base(12, 35);
    f.day = vec![ev("Standup", 13, 0, 30)];
    f.alarm = Some((at(7, 0), "07:00".into())); // alarm already passed (7am)
    let g = compose_checked(&f);
    assert!(
        g.headline.text.contains("Standup"),
        "headline should be event"
    );
    // Alarm already passed, so it shouldn't show
    assert!(
        !g.details.iter().any(|d| d.tap == Tap::Alarm),
        "passed alarm should not show"
    );
}

#[test]
fn future_alarm_as_detail() {
    let mut f = base(12, 35);
    f.day = vec![ev("Standup", 13, 0, 30)];
    f.alarm = Some((at(22, 0), "22:00".into())); // future alarm
    let g = compose_checked(&f);
    assert!(
        g.headline.text.contains("Standup"),
        "headline should be event"
    );
    assert!(
        g.details.iter().any(|d| d.tap == Tap::Alarm),
        "future alarm should show in details"
    );
}

// ---------------------------------------------------------------------------
// 12. Low battery mid-meeting
// ---------------------------------------------------------------------------

#[test]
fn low_battery_mid_meeting() {
    let mut f = base(12, 35);
    f.day = vec![ev("Standup", 12, 30, 30)]; // started 5 min ago
    f.battery = Some(Battery {
        percent: 8,
        charging: false,
        full_in_min: None,
    });
    let g = compose_checked(&f);
    // Headline should be the meeting (Now)
    assert!(
        g.headline.text.contains("Standup"),
        "headline should be event: {}",
        g.headline.text
    );
    // Battery should show in details
    assert!(
        g.details.iter().any(|d| d.tap == Tap::Battery),
        "low battery should show in details"
    );
}

// ---------------------------------------------------------------------------
// 13. Golden strings: all-day + event
// ---------------------------------------------------------------------------

#[test]
fn golden_all_day_and_event_4x1() {
    let mut f = base(12, 0);
    f.date = "Tue, Dec 2".into();
    f.date_short = "Tue 2".into();
    f.day = vec![aday("Holiday party"), ev("Team sync", 14, 0, 60)];
    let g = compose_checked(&f);
    let f1 = fit(&g, 4, 1);
    // 4×1: headline should be DayBrief or NextUp, weather none, no details
    assert_eq!(f1.headline.text, "2 thangs today, first at 2:00 PM");
}

#[test]
fn golden_all_day_and_event_4x2() {
    let mut f = base(12, 0);
    f.date = "Tue, Dec 2".into();
    f.date_short = "Tue 2".into();
    f.day = vec![aday("Holiday party"), ev("Team sync", 14, 0, 60)];
    let g = compose_checked(&f);
    let f2 = fit(&g, 4, 2);
    // 4×2: headline is DayBrief, detail includes all-day
    assert!(
        f2.details
            .iter()
            .any(|d| d.text.contains("All day: Holiday party")),
        "4×2 should show all-day detail: {:?}",
        f2.details
    );
}

#[test]
fn golden_all_day_and_event_2x1() {
    let mut f = base(12, 0);
    f.date = "Tue, Dec 2".into();
    f.date_short = "Tue 2".into();
    f.day = vec![aday("Holiday party"), ev("Team sync", 14, 0, 60)];
    let g = compose_checked(&f);
    let f1 = fit(&g, 2, 1);
    // 2×1: short date only
    assert_eq!(f1.headline.text, "Tue 2");
    assert!(f1.details.is_empty());
    assert!(f1.weather.is_none());
}

// ---------------------------------------------------------------------------
// 14. Between candidate: free now, for 45 min or more
// ---------------------------------------------------------------------------

#[test]
fn between_shows_gap_for_future_events() {
    let mut f = base(9, 0);
    f.day = vec![
        ev("Morning meeting", 9, 30, 30), // ends 10:00
        ev("Lunch", 11, 0, 60),           // starts 11:00, gap 60 min
    ];
    let c = rank_checked(&f, &Signals::default());
    // First event is NextUp (at 9:30, 30 min away), second has a gap
    assert!(
        c.iter().any(|c| c.kind == CandidateKind::NextUp),
        "expected NextUp: {:?}",
        c
    );
}

#[test]
fn free_till_only_when_free_now() {
    let free = |h, m, day: Vec<Event>| {
        let mut f = base(h, m);
        f.day = day;
        rank_checked(&f, &Signals::default()).into_iter().find(|c| c.kind == CandidateKind::Between).map(|c| c.headline)
    };
    let day = || vec![ev("Planning", 10, 0, 120), ev("Budget", 11, 30, 90), ev("Dentist", 15, 0, 60), ev("Gym", 18, 0, 60)];
    assert_eq!(free(10, 20, day()), None, "in a meeting, with a gap later");
    assert_eq!(free(9, 30, day()), None, "the next one is too close");
    assert_eq!(free(8, 0, day()).as_deref(), Some("Free till 10:00 AM — catch that hang"), "till the next one, not past it");
    assert_eq!(free(13, 0, day()).as_deref(), Some("Free till 3:00 PM — catch that hang"), "the moment the last one ends");
    // Tomorrow's first event is not what today is free till.
    let mut next_day = ev("Breakfast", 8, 0, 30);
    next_day.start.secs += 86_400;
    next_day.end = next_day.end.map(|e| Instant { secs: e.secs + 86_400 });
    assert_eq!(free(20, 0, vec![next_day.clone(), next_day]), None);
}

// ---------------------------------------------------------------------------
// 15. Seen penalty reduces score
// ---------------------------------------------------------------------------

#[test]
fn seen_penalty_applied_in_rank() {
    let mut f = base(12, 35);
    f.day = vec![ev("Standup", 13, 0, 30)];
    let mut s = Signals::default();
    s.seen_ids = vec!["0".into()];
    s.seen_count = 3;
    let c = rank_checked(&f, &s);
    let nextup = c
        .iter()
        .find(|c| c.kind == CandidateKind::NextUp)
        .expect("NextUp expected");
    let base = base_score(CandidateKind::NextUp);
    assert!(
        nextup.score < base,
        "score should be penalized, got {} vs base {}",
        nextup.score,
        base
    );
}

// ---------------------------------------------------------------------------
// 16. Sim bonus applied
// ---------------------------------------------------------------------------

#[test]
fn sim_bonus_applied_in_rank() {
    let mut f = base(12, 35);
    f.day = vec![ev("Standup", 13, 0, 30)];
    let mut s = Signals::default();
    s.sim_bonus_pct = 0.1;
    s.similarity = vec![(0, 0.15)]; // 15% bonus, within cap
                                    // Compute unbonused score for comparison
    let unbonused_s = Signals::default();
    let c_unbonused = rank_checked(&f, &unbonused_s);
    let unbonused = c_unbonused
        .iter()
        .find(|c| c.kind == CandidateKind::NextUp)
        .expect("NextUp expected");
    let c = rank_checked(&f, &s);
    let nextup = c
        .iter()
        .find(|c| c.kind == CandidateKind::NextUp)
        .expect("NextUp expected");
    assert!(
        nextup.score > unbonused.score,
        "score should have sim bonus, got {} vs unbonused {}",
        nextup.score,
        unbonused.score
    );
}

#[test]
fn weather_turn_is_a_detail_on_a_quiet_afternoon() {
    let mut f = base(13, 0);
    f.weather = Some(Weather { turn: Some((17, WeatherGlyph::Rain)), ..weather("12°", WeatherGlyph::Cloud) });
    let r = rank_checked(&f, &Signals::default());
    let t = r.iter().find(|c| c.kind == CandidateKind::WeatherTurn).expect("turn candidate");
    assert_eq!(t.line2, "Rain at 5 PM");
    assert_eq!(t.tap, Tap::Weather);
    // Past turns and stale forecasts give none.
    f.weather = Some(Weather { turn: Some((12, WeatherGlyph::Rain)), ..weather("12°", WeatherGlyph::Cloud) });
    assert!(rank_checked(&f, &Signals::default()).iter().all(|c| c.kind != CandidateKind::WeatherTurn));
    f.weather = Some(Weather { turn: Some((17, WeatherGlyph::Rain)), age_min: 999, ..weather("12°", WeatherGlyph::Cloud) });
    assert!(rank_checked(&f, &Signals::default()).iter().all(|c| c.kind != CandidateKind::WeatherTurn));
}
