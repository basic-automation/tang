use tang_feed::{opml, parse::parse, store::Store, model::Subscriptions};

const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Blog &amp; Co</title>
<item><title>Hello &lt;b&gt;world&lt;/b&gt;</title><link>/posts/1</link><guid>g1</guid><pubDate>Tue, 10 Jun 2025 04:00:00 GMT</pubDate></item>
<item><title>No guid</title><link>https://ex.com/2</link><pubDate>garbage date</pubDate></item>
<item><title>Nothing at all</title></item>
</channel></rss>"#;

const ATOM: &str = r#"<?xml version="1.0" encoding="utf-8"?><feed xmlns="http://www.w3.org/2005/Atom"><title>A</title><id>urn:a</id><updated>2025-01-01T00:00:00Z</updated>
<entry><title type="html">&lt;i&gt;Fancy&lt;/i&gt;</title><id>urn:e1</id><link href="e1"/><updated>2025-01-01T00:00:00Z</updated></entry></feed>"#;

const JSON: &str = r#"{"version":"https://jsonfeed.org/version/1.1","title":"J","items":[{"id":"j1","title":"Json item","url":"https://j.com/1","date_published":"2025-02-02T00:00:00Z"}]}"#;

#[test]
fn parses_rss_with_dedupe_fallbacks() {
    let p = parse("https://ex.com/feed.xml", RSS.as_bytes()).unwrap();
    assert_eq!(p.title, "Blog & Co");
    assert_eq!(p.items[0].title, "Hello world");
    assert_eq!(p.items[0].key, "g1");
    assert_eq!(p.items[0].link.as_deref(), Some("https://ex.com/posts/1"));
    assert_eq!(p.items[1].key, "https://ex.com/2");
    assert!(p.items[2].key.starts_with("h:"));
}

#[test]
fn parses_atom_and_json() {
    let a = parse("https://a.com/atom", ATOM.as_bytes()).unwrap();
    assert_eq!(a.items[0].title, "Fancy");
    assert_eq!(a.items[0].link.as_deref(), Some("https://a.com/e1"));
    let j = parse("https://j.com/feed.json", JSON.as_bytes()).unwrap();
    assert_eq!(j.items[0].key, "j1");
    assert!(j.items[0].published.is_some());
}

#[test]
fn store_keeps_read_state_and_prunes_read_first() {
    let mut s = Store::in_memory().unwrap();
    let p = parse("https://ex.com/feed.xml", RSS.as_bytes()).unwrap();
    let now = 1_750_000_000;
    s.upsert(&p.items, now).unwrap();
    s.set_read("https://ex.com/feed.xml", "g1", true).unwrap();
    s.upsert(&p.items, now).unwrap();
    assert_eq!(s.count("https://ex.com/feed.xml").unwrap(), 3);
    assert!(s.all(10).unwrap().iter().any(|e| e.item.key == "g1" && e.read));
    s.prune(now, 2, i64::MAX / 2).unwrap();
    let left = s.all(10).unwrap();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|e| !e.read), "read item pruned first");
}

#[test]
fn opml_round_trip() {
    let src = r#"<opml version="2.0"><body><outline text="Solo" xmlUrl="https://s.com/f"/>
      <outline text="Tech"><outline text="A" xmlUrl="https://a.com/f"/><outline text="B" xmlUrl="https://b.com/f"/></outline>
      <outline text="News"><outline text="A" xmlUrl="https://a.com/f"/></outline></body></opml>"#;
    let subs = opml::import(src).unwrap();
    assert_eq!(subs.len(), 3);
    assert_eq!(subs.iter().find(|s| s.url == "https://a.com/f").unwrap().tags, vec!["Tech", "News"]);
    let out = opml::export(&subs);
    assert_eq!(opml::import(&out).unwrap(), subs);
    assert_eq!(opml::export(&opml::import(&out).unwrap()), out);
    let t = Subscriptions { feeds: subs.clone(), lists: vec![] }.to_toml();
    assert_eq!(Subscriptions::from_toml(&t).unwrap().feeds, subs);
}

#[test]
fn old_items_do_not_churn() {
    use tang_feed::Item;
    let mut s = Store::in_memory().unwrap();
    let now = 100 * 86_400;
    let old = Item { feed_url: "https://f/x".into(), key: "old".into(), title: "t".into(), link: None, published: Some(now - 40 * 86_400), summary: None, thumbnail: None, categories: vec![], content: None, words: 0, author: None };
    let fresh = Item { key: "new".into(), published: Some(now - 3600), ..old.clone() };
    assert_eq!(s.upsert(&[old.clone(), fresh.clone()], now).unwrap(), 1);
    s.prune(now, 500, tang_feed::store::DEFAULT_MAX_AGE_SECS).unwrap();
    assert_eq!(s.upsert(&[old, fresh], now).unwrap(), 0, "second fetch brings nothing new");
}

#[test]
fn item_without_media_takes_first_real_img_from_content() {
    let rss = br#"<?xml version="1.0"?><rss version="2.0"><channel><title>t</title>
      <item><title>a</title><link>https://e.com/a</link><guid>a</guid>
        <description><![CDATA[<img src="https://e.com/pixel.gif" width="1" height="1"><p>x</p><img src="/pics/real.jpg">]]></description></item>
      <item><title>b</title><link>https://news.ycombinator.com/item?id=1</link><guid>b</guid><description>Comments</description></item>
    </channel></rss>"#;
    let p = tang_feed::parse::parse("https://e.com/feed", rss).unwrap();
    assert_eq!(p.items[0].thumbnail.as_deref(), Some("https://e.com/pics/real.jpg"));
    assert_eq!(p.items[1].thumbnail, None);
}
