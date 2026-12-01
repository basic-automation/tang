use tang_feed::{rank::*, script::*, store::Entry, tags::*, Item, Subscription};

fn e(feed: &str, key: &str, hours_ago: i64, cats: &[&str], words: u32) -> Entry {
    Entry {
        item: Item { feed_url: feed.into(), key: key.into(), title: format!("{key} title"), link: None, published: Some(100 * 3600 - hours_ago * 3600),
                     summary: None, thumbnail: None, categories: cats.iter().map(|s| s.to_string()).collect(), content: None, words, author: None },
        fetched: 0, read: false, opened: false, opened_at: 0, read_secs: 0.0, depth: 0.0, scrolled_past: false, shared: false, less_like: false, user_tags: vec![], rejected_tags: vec![],
    }
}
fn feed(n: usize) -> Vec<Entry> { (0..n).map(|i| e(if i % 3 == 0 { "https://b/f" } else { "https://a/f" }, &format!("k{i}"), (i % 48) as i64, if i % 2 == 0 { &["rust"] } else { &["news"] }, 200 + (i as u32 * 37) % 5000)).collect() }
fn keys(r: &FeedRun) -> Vec<String> { r.ranked.iter().map(|r| r.entry.item.key.clone()).collect() }

macro_rules! ctx { ($s:ident, $tw:ident, $w:ident) => {
    let $s = vec![Subscription::new("https://a/f", "A"), Subscription::new("https://b/f", "B")];
    let mut $tw = TagWeights::default(); $tw.set("rust", 2);
    let $w = Weights::default();
} }

#[test]
fn template_compiles_and_ranks() {
    ctx!(s, tw, w); let c = Ctx { now: 100 * 3600, subs: &s, tag_weights: &tw, weights: &w, wpm: 230.0, seed: 1, tag_filter: None };
    let sc = Script::compile(TEMPLATE, 9).unwrap();
    let r = sc.rank(&feed(20), &c);
    assert!(r.fallback.is_none(), "{:?}", r.fallback);
    assert_eq!(r.ranked.len(), 20);
    assert!(r.ranked.windows(2).all(|p| p[0].why.as_ref().unwrap().total >= p[1].why.as_ref().unwrap().total));
    assert_eq!(keys(&r), keys(&sc.rank(&feed(20), &c)), "deterministic");
}

#[test]
fn api_fields_hide_and_hour() {
    ctx!(s, tw, w); let c = Ctx { now: 100 * 3600, subs: &s, tag_weights: &tw, weights: &w, wpm: 230.0, seed: 1, tag_filter: None };
    let src = r#"fn score(a, me) { if a.feed == "B" { return (); } if hour() == 7 { a.words.to_float() } else { me.weight("rust").to_float() + me.recency + a.age * 0.0 } }"#;
    let r = Script::compile(src, 7).unwrap().rank(&feed(9), &c);
    assert_eq!(r.ranked.len(), 6, "feed B hidden");
    assert_eq!(r.ranked[0].entry.item.words, r.ranked.iter().map(|x| x.entry.item.words).max().unwrap(), "hour() is what the caller passed");
    let t = Script::compile(src, 3).unwrap().trial(&feed(1)[0], &feed(1), &c);
    assert_eq!(t.unwrap().score, None, "k0 is on feed B");
}

#[test]
fn errors_fall_back_to_for_you_with_reason() {
    ctx!(s, tw, w); let c = Ctx { now: 100 * 3600, subs: &s, tag_weights: &tw, weights: &w, wpm: 230.0, seed: 1, tag_filter: None };
    assert!(Script::compile("fn nope(a) { 1 }", 0).err().unwrap().msg.contains("score(a, me)"));
    assert!(Script::compile("fn score(a, me) { 1 +", 0).is_err());
    let r = Script::compile(r#"fn score(a, me) { "high" }"#, 0).unwrap().rank(&feed(5), &c);
    assert!(r.fallback.as_ref().unwrap().msg.contains("not a number"));
    assert_eq!(r.ranked.len(), 5, "For-you list instead");
    let spin = Script::compile("fn score(a, me) { let x = 0; loop { x += 1; } }", 0).unwrap();
    let r = spin.rank(&feed(3), &c);
    assert!(r.fallback.unwrap().msg.contains("50000-op limit"));
    assert!(r.max_ops >= 49_000);
}

#[test]
fn sandbox_has_no_clock_or_io() {
    for src in ["fn score(a, me) { timestamp(); 1 }", r#"fn score(a, me) { import "x" as y; 1 }"#, r#"fn score(a, me) { eval("1") }"#] {
        ctx!(s, tw, w); let c = Ctx { now: 100 * 3600, subs: &s, tag_weights: &tw, weights: &w, wpm: 230.0, seed: 1, tag_filter: None };
        let ok = match Script::compile(src, 0) { Err(_) => true, Ok(sc) => sc.rank(&feed(1), &c).fallback.is_some() };
        assert!(ok, "{src} should fail");
    }
}

#[test]
fn ranks_500_quickly() {
    ctx!(s, tw, w); let c = Ctx { now: 100 * 3600, subs: &s, tag_weights: &tw, weights: &w, wpm: 230.0, seed: 1, tag_filter: None };
    let r = Script::compile(TEMPLATE, 12).unwrap().rank(&feed(500), &c);
    assert!(r.fallback.is_none());
    eprintln!("500 items: {:?}, max ops {}", r.time, r.max_ops);
    assert!(r.time.as_secs_f64() < if cfg!(debug_assertions) { 5.0 } else { 1.0 });
}
