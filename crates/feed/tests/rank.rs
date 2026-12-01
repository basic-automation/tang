use tang_feed::{rank::*, rules::*, signals::*, store::Entry, tags::*, Item, Subscription};

fn e(feed: &str, key: &str, hours_ago: i64, cats: &[&str], read: bool) -> Entry {
    Entry {
        item: Item { feed_url: feed.into(), key: key.into(), title: format!("{key} title"), link: None, published: Some(100 * 3600 - hours_ago * 3600),
                     summary: None, thumbnail: None, categories: cats.iter().map(|s| s.to_string()).collect(), content: None, words: 1000, author: None },
        fetched: 0, read, opened: false, opened_at: 0, read_secs: 0.0, depth: 0.0, scrolled_past: false, shared: false, less_like: false, user_tags: vec![], rejected_tags: vec![],
    }
}
fn keys(o: Output) -> Vec<String> { match o { Output::List(v) => v.into_iter().map(|r| r.entry.item.key).collect(), _ => panic!() } }

fn fixture() -> (Vec<Entry>, Vec<Subscription>) {
    let mut v = vec![];
    for i in 0..5 { v.push(e("https://a/f", &format!("a{i}"), i, &["rust"], false)) }
    v.push(e("https://b/f", "b0", 6, &["news"], true));
    v.push(e("https://b/f", "b1", 7, &["news"], false));
    v.push(e("https://m/f", "m0", 0, &[], false));
    let mut m = Subscription::new("https://m/f", "Muted"); m.muted = true;
    let mut b = Subscription::new("https://b/f", "B"); b.priority = 2;
    (v, vec![Subscription::new("https://a/f", "A"), b, m])
}

fn ctx<'a>(subs: &'a [Subscription], tw: &'a TagWeights, w: &'a Weights) -> Ctx<'a> {
    Ctx { now: 100 * 3600, subs, tag_weights: tw, weights: w, wpm: 230.0, seed: 7, tag_filter: None }
}

#[test]
fn latest_unread_balanced() {
    let (v, s) = fixture(); let (tw, w) = (TagWeights::default(), Weights::default()); let c = ctx(&s, &tw, &w);
    assert_eq!(keys(rank(&v, &Algorithm::Latest, &c, None)), ["a0","a1","a2","a3","a4","b0","b1"], "muted feed hidden");
    assert_eq!(keys(rank(&v, &Algorithm::UnreadFirst, &c, None)).last().unwrap(), "b0");
    assert_eq!(keys(rank(&v, &Algorithm::Balanced, &c, None)), ["a0","a1","a2","b0","a3","a4","b1"]);
    let c2 = Ctx { tag_filter: Some("news"), ..ctx(&s, &tw, &w) };
    assert_eq!(keys(rank(&v, &Algorithm::Latest, &c2, None)), ["b0","b1"]);
}

#[test]
fn for_you_is_deterministic_and_explains() {
    let (v, s) = fixture(); let mut tw = TagWeights::default(); tw.set("news", 3); let w = Weights { exploration: 0.0, ..Default::default() };
    let c = ctx(&s, &tw, &w);
    let a = keys(rank(&v, &Algorithm::ForYou, &c, None));
    assert_eq!(a, keys(rank(&v, &Algorithm::ForYou, &c, None)));
    assert_eq!(a[0], "b0", "tag +3 and priority +2 beat 6 h of recency");
    if let Output::List(r) = rank(&v, &Algorithm::ForYou, &c, None) {
        let why = r[0].why.as_ref().unwrap();
        assert_eq!(why.rank, 1);
        assert!(why.terms.iter().any(|t| t.name == "Tag affinity" && t.reason.contains("news +3")));
        assert!((why.terms.iter().map(|t| t.value).sum::<f64>() - why.total).abs() < 1e-9);
    }
    // exploration changes order but deterministically by seed
    let w2 = Weights::default(); let c3 = ctx(&s, &tw, &w2);
    assert_eq!(keys(rank(&v, &Algorithm::ForYou, &c3, None)), keys(rank(&v, &Algorithm::ForYou, &c3, None)));
}

#[test]
fn digest_groups() {
    let (v, s) = fixture(); let (tw, w) = (TagWeights::default(), Weights::default()); let c = ctx(&s, &tw, &w);
    match rank(&v, &Algorithm::Digest, &c, None) {
        Output::Digest { groups, .. } => { assert_eq!(groups[0].tag, "rust"); assert!(groups[0].items.len() <= 5); }
        _ => panic!(),
    }
}

#[test]
fn rules_parse_apply_test() {
    let src = "base = \"for_you\"\n\n[[rule]]\nif = { tag = \"news\" }\nhide = true\n\n[[rule]]\nif = { source = \"a/\", age_lt = \"2h\" }\nmul = 0.5\n";
    let rs = RuleSet::parse(src).unwrap();
    assert_eq!(status_line(src), "✓ legit · 2 rules");
    let (v, s) = fixture(); let (tw, w) = (TagWeights::default(), Weights { exploration: 0.0, ..Default::default() }); let c = ctx(&s, &tw, &w);
    let k = keys(rank(&v, &Algorithm::Rules("mine".into()), &c, Some(&rs)));
    assert!(!k.iter().any(|x| x.starts_with('b')));
    let rep = rs.test(&v, &c);
    assert_eq!((rep.hidden, rep.lowered), (2, 2));
    assert!(rep.summary().starts_with("Changes 4 of 8"));
    let bad = "base = \"for_you\"\n[[rule]]\nif = { tag = \"x\" }\nadd = 1\nhide = true\n";
    assert_eq!(RuleSet::parse(bad).unwrap_err().line, 2);
    assert!(RuleSet::parse("[[rule]]\nif = { colour = 1 }\nadd = 1").is_err());
    assert_eq!(parse_age(&toml::Value::String("30m".into())), Some(1800));
}

#[test]
fn read_ratio_maths() {
    assert_eq!(read_ratio(10.0, 20, 230.0), None, "very short articles");
    let r = read_ratio(130.0, 1000, 230.0).unwrap(); // expected 260.9 s
    assert!((r - 0.498).abs() < 0.01);
    assert_eq!(read_ratio(10_000.0, 1000, 230.0), Some(1.0), "capped");
    // pauses and backgrounding: only visible intervals count, each capped
    let mut clk = ReadClock::new();
    clk.visible(0.0); clk.hidden(30.0); clk.hidden(40.0); // double hide ignored
    clk.visible(1000.0); clk.activity(1100.0); clk.hidden(1110.0);
    clk.visible(2000.0); clk.hidden(9000.0); // left on the table
    assert_eq!(clk.total, 30.0 + 100.0 + 10.0 + MAX_INTERVAL_SECS);
    // speed learning
    let mut sp = Speed::default();
    assert_eq!(sp.wpm(), DEFAULT_WPM);
    assert!(!sp.observe(100.0, 1000, 0.5), "not finished");
    assert!(!sp.observe(30.0, 1000, 1.0), "skimmed, ratio too low");
    assert!(sp.observe(240.0, 1000, 1.0)); // 250 wpm
    assert!(sp.observe(300.0, 1000, 1.0)); // 200 wpm
    assert_eq!(sp.wpm(), 225.0);
    sp.reset(); assert_eq!(sp.wpm(), DEFAULT_WPM);
}

#[test]
fn tag_weights_and_suggestions() {
    let mut tw = TagWeights::default(); tw.set("Rust", 5); assert_eq!(tw.get("rust"), 3);
    tw.less_like(&["rust".into()]); assert_eq!(tw.get("rust"), 2);
    let mut lib = vec![];
    for i in 0..6 { let mut x = e("https://a/f", &format!("k{i}"), 1, &[], false); x.item.title = if i < 3 { format!("Compiler internals part {i}") } else { format!("Gardening tips {i}") }; lib.push(x) }
    let s = suggest(&lib[0], &lib, 3);
    assert_eq!(s.first().map(String::as_str), Some("compiler"));
    let mut t = lib[0].clone(); t.rejected_tags = vec!["compiler".into()];
    assert!(!suggest(&t, &lib, 3).contains(&"compiler".to_string()));
}
