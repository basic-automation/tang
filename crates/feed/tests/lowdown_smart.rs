//! The Lowdown's smart step (ROADMAP Phase 9): event vectors, related reads, Between pick, dedupe,
//! topic weighting, and "smart off / feed off / model missing → exactly template-only output".
use std::collections::HashMap;
use std::time::Duration;
use tang_core::lowdown::{compose, rank, Event, Facts, Instant, SelfStatus};
use tang_feed::lowdown_smart::{self as ls, Cache, FeedSide, SnapEvent};
use tang_feed::smart::{Embedder, Key, Topic};
use tang_feed::store::LowdownStore;

/// Bag of words hashed into 64 buckets, unit length: same words → same vector.
struct Bow { calls: usize }
impl Embedder for Bow {
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        self.calls += texts.len();
        Ok(texts.iter().map(|t| bow(t)).collect())
    }
}
fn bow(t: &str) -> Vec<f32> {
    let mut v = vec![0f32; 64];
    for w in t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let h = ls::text_hash(w);
        v[usize::from_str_radix(&h[14..], 16).unwrap() % 64] += 1.0;
    }
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.iter().map(|x| x / n).collect()
}

const NOW: i64 = 20_000 * 86_400 + 9 * 3600;

fn snap(cal: &str, id: i64, begin_min: i64, title: &str) -> SnapEvent {
    SnapEvent { calendar_id: cal.into(), event_id: id, begin: NOW + begin_min * 60, end: NOW + begin_min * 60 + 1800, title: title.into(), location: None }
}
fn k(s: &str) -> Key { ("f".into(), s.into()) }

#[test]
fn re_embeds_only_on_text_change_and_prunes() {
    let st = LowdownStore::in_memory().unwrap();
    let mut e = Bow { calls: 0 };
    let ev = vec![snap("a", 1, 30, "Q3 budget review"), snap("a", 2, 90, "Standup")];
    let (p, v) = ls::embed_events(&st, &mut e, &ev, NOW, Duration::from_secs(5)).unwrap();
    assert_eq!((p.embedded, v.len()), (2, 2));
    let (p, _) = ls::embed_events(&st, &mut e, &ev, NOW, Duration::from_secs(5)).unwrap();
    assert_eq!(p.embedded, 0, "unchanged text is not re-embedded");
    let mut ev2 = ev.clone();
    ev2[1].title = "Standup (moved)".into();
    let (p, _) = ls::embed_events(&st, &mut e, &ev2, NOW, Duration::from_secs(5)).unwrap();
    assert_eq!(p.embedded, 1);
    // A day and a bit later both events have ended > 24 h ago.
    ls::embed_events(&st, &mut e, &[], NOW + 2 * 86_400, Duration::from_secs(5)).unwrap();
    assert_eq!(st.count().unwrap(), 0);
}

#[test]
fn caps_at_fifty_events() {
    let st = LowdownStore::in_memory().unwrap();
    let ev: Vec<SnapEvent> = (0..80).map(|i| snap("a", i, 10, &format!("Thing {i}"))).collect();
    let (p, _) = ls::embed_events(&st, &mut Bow { calls: 0 }, &ev, NOW, Duration::from_secs(5)).unwrap();
    assert_eq!(p.embedded, ls::MAX_EVENTS);
}

fn feed() -> HashMap<Key, Vec<f32>> {
    [("budget", "Q3 budget review finance forecast"), ("budget2", "budget review numbers Q3"),
     ("sports", "Football scores tonight"), ("garden", "Grow tomatoes")]
        .into_iter().map(|(key, t)| (k(key), bow(t))).collect()
}

#[test]
fn related_reads_need_similarity_and_the_four_hour_window() {
    let fv = feed();
    let ev = vec![snap("a", 1, 60, "Q3 budget review"), snap("a", 2, 6 * 60, "Q3 budget review")];
    let vecs: HashMap<i64, Vec<f32>> = ev.iter().map(|e| (e.event_id, bow(&e.text()))).collect();
    let c = ls::build_cache(&ev, &vecs, &FeedSide { vecs: &fv, topics: &[], digest: &[] }, NOW);
    assert_eq!(c.related.len(), 1, "only the event within 4 h gets reads");
    let (id, keys) = &c.related[0];
    assert_eq!(*id, 1);
    assert!(keys.len() <= 2 && keys.contains(&k("budget")), "{keys:?}");
    assert!(!keys.contains(&k("sports")));
}

#[test]
fn dedupe_needs_two_calendars_close_starts_and_same_text() {
    let ev = vec![
        snap("dev-1", 1, 60, "Design review"), snap("ics-1", 2, 62, "Design review"),
        snap("ics-1", 3, 90, "Design review"), // 30 min later: not the same event
        snap("dev-1", 4, 61, "Design review"), // same calendar as 1
    ];
    let vecs: HashMap<i64, Vec<f32>> = ev.iter().map(|e| (e.event_id, bow(&e.text()))).collect();
    assert_eq!(ls::dupes(&ev, &vecs), vec![vec![1, 2]]);
    let mut day: Vec<Event> = ev.iter().map(|s| event(s)).collect();
    ls::drop_dupes(&mut day, Some(&Cache { dupes: vec![vec![1, 2]], ..Default::default() }));
    assert_eq!(day.iter().map(|e| e.id).collect::<Vec<_>>(), vec![1, 3, 4]);
}

#[test]
fn topic_weighting_is_capped_and_zero_far_away() {
    let fv = feed();
    let topics = vec![Topic { label: "budget".into(), keys: vec![k("budget"), k("budget2")] }];
    let cents = ls::centroids(&topics, &fv);
    let near = ls::topic_bonus(&bow("Q3 budget review"), &cents);
    assert!(near > 0.0 && near <= ls::TOPIC_MAX_BONUS, "{near}");
    assert_eq!(ls::topic_bonus(&bow("Dentist"), &cents), 0.0);
}

#[test]
fn between_pick_prefers_digest_items_near_today() {
    let fv = feed();
    let digest = vec![(k("sports"), 0.3), (k("budget"), 0.3), (k("garden"), 0.35)];
    let today = [bow("Q3 budget review")];
    let refs: Vec<&Vec<f32>> = today.iter().collect();
    assert_eq!(ls::between_pick(&digest, &fv, &refs), Some(k("budget")));
    assert_eq!(ls::between_pick(&digest, &fv, &[]), Some(k("garden")), "no events → For you order");
}

fn event(s: &SnapEvent) -> Event {
    Event { title: s.title.clone(), start: Instant { secs: s.begin }, time_range: "x".into(), location: s.location.clone(),
            id: s.event_id, colour: None, end: Some(Instant { secs: s.end }), all_day: false,
            calendar_id: s.calendar_id.clone(), self_status: SelfStatus::Accepted }
}

fn facts(day: Vec<Event>) -> Facts {
    Facts { now: Instant { secs: NOW }, date: "Mon, Dec 1".into(), date_short: "Mon 1".into(), date_long: String::new(),
            event: None, day, alarm: None, battery: None, weather: None }
}

/// Smart off, feed off and model missing all mean no pass ran: no cache file. The Lowdown is then
/// exactly the template-only output, on every kind of day.
#[test]
fn no_cache_is_exactly_template_only() {
    let dir = tempfile::tempdir().unwrap();
    // Model missing / smart off: smart_run never calls the step, so there is no cache.
    assert!(ls::read_cache(dir.path()).is_none());
    // Feed off / nothing snapshotted: the step runs but leaves no cache either.
    let mut e = Bow { calls: 0 };
    let fv = HashMap::new();
    ls::run(dir.path(), &mut e, &FeedSide { vecs: &fv, topics: &[], digest: &[] }, NOW, Duration::from_secs(5)).unwrap();
    assert!(ls::read_cache(dir.path()).is_none());
    assert_eq!(e.calls, 0);
    for day in [vec![], vec![snap("a", 1, 20, "Standup")], vec![snap("a", 1, 200, "A"), snap("b", 2, 400, "B")]] {
        let mut d: Vec<Event> = day.iter().map(event).collect();
        ls::drop_dupes(&mut d, None);
        let f = facts(d);
        let s = ls::signals(None, 0);
        assert_eq!(rank(&f, &s), rank(&f, &Default::default()));
        assert_eq!(compose(&f), compose(&facts(day.iter().map(event).collect())));
    }
}

#[test]
fn run_writes_a_cache_resume_can_read_and_forget_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    ls::write_snapshot(dir.path(), &[snap("a", 1, 60, "Q3 budget review")]).unwrap();
    let fv = feed();
    let topics = vec![Topic { label: "budget".into(), keys: vec![k("budget"), k("budget2")] }];
    let p = ls::run(dir.path(), &mut Bow { calls: 0 }, &FeedSide { vecs: &fv, topics: &topics, digest: &[] }, NOW, Duration::from_secs(5)).unwrap();
    assert_eq!(p.embedded, 1);
    let c = ls::read_cache(dir.path()).unwrap();
    assert_eq!(c.related[0].0, 1);
    let s = ls::signals(Some(&c), 0);
    assert!(s.sim_bonus_pct > 0.0 && s.similarity[0].0 == 1);
    assert!(dir.path().join(ls::DB_FILE).exists());
    ls::forget(dir.path());
    assert!(!dir.path().join(ls::DB_FILE).exists() && ls::read_cache(dir.path()).is_none());
}

/// Real model (TANG_MODEL_DIR with the smart-topics-v1 files): a finance read beats a sports one
/// for "Q3 budget review".
#[cfg(feature = "ort")]
#[test]
fn real_model_ranks_finance_above_sports() {
    let Ok(dir) = std::env::var("TANG_MODEL_DIR") else { eprintln!("skipped: TANG_MODEL_DIR unset"); return };
    let mut e = tang_feed::smart_ort::OrtEmbedder::load(std::path::Path::new(&dir)).unwrap();
    let v = e.embed(&["Q3 budget review".into(), "Quarterly earnings beat forecasts as costs fall".into(), "Late goal wins the derby".into()]).unwrap();
    let fv: HashMap<Key, Vec<f32>> = [(k("finance"), v[1].clone()), (k("sports"), v[2].clone())].into_iter().collect();
    let r = ls::related(&v[0], &fv, 2, -1.0);
    assert_eq!(r[0].0, k("finance"), "{r:?}");
}
