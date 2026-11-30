use std::cell::RefCell;
use std::collections::HashMap;
use tang_feed::{discover, engine::*, fetch::*, thumbs::ThumbCache, Subscription};

struct Mock(RefCell<HashMap<String, Outcome>>, RefCell<Vec<Request>>);
impl Transport for Mock {
    fn get(&self, r: &Request) -> Outcome { self.1.borrow_mut().push(r.clone()); self.0.borrow().get(&r.url).cloned().unwrap_or(Outcome::Failed("dns".into())) }
}
const RSS: &str = r#"<rss version="2.0"><channel><title>Ex</title><ttl>60</ttl><item><title>A</title><guid>a</guid><category>Rust</category><description>one two three</description></item></channel></rss>"#;

#[test]
fn refresh_cycle_persists() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::open(dir.path()).unwrap();
    e.subscribe(Subscription::new("https://ex.com/f", "")).unwrap();
    assert!(matches!(e.subscribe(Subscription::new("https://ex.com/f", "")), Err(Error::Duplicate)));
    assert!(e.subscribe(Subscription::new("http://plain.com/f", "")).is_err());
    let m = Mock(RefCell::new(HashMap::from([("https://ex.com/f".into(),
        Outcome::Fresh { body: RSS.into(), etag: Some("E".into()), last_modified: None, retry_after: None })])), RefCell::default());
    let due = e.due(1000, true).unwrap();
    let r = e.refresh(&m, &due, 1000).unwrap();
    assert_eq!((r.new_items, r.offline, r.errors.len()), (1, false, 0));
    assert_eq!(e.find("https://ex.com/f").unwrap().title, "Ex");
    assert!(e.due(1000 + 1000, true).unwrap().is_empty(), "ttl 60 min holds it back");
    drop(e);
    let e = Engine::open(dir.path()).unwrap();
    let it = &e.store.all(10).unwrap()[0];
    assert_eq!((it.item.categories.clone(), it.item.words), (vec!["Rust".to_string()], 3));
    assert_eq!(e.store.fetch_state("https://ex.com/f").unwrap().etag.as_deref(), Some("E"));
}

#[test]
fn offline_and_errors() {
    let mut e = Engine::in_memory();
    e.subscribe_all(vec![Subscription::new("https://a.com/f", "A"), Subscription::new("https://b.com/f", "B"), Subscription::new("http://c.com/f", "C")]).unwrap();
    assert_eq!(e.subs.feeds.len(), 2);
    let m = Mock(RefCell::default(), RefCell::default());
    let urls = e.due(0, true).unwrap();
    let r = e.refresh(&m, &urls, 0).unwrap();
    assert!(r.offline);
    assert_eq!(e.status().unwrap()[0].error.as_deref(), Some("dns"));
    e.edit("https://a.com/f", |s| s.muted = true).unwrap();
    assert_eq!(e.due(100_000, true).unwrap(), vec!["https://b.com/f".to_string()]);
}

#[test]
fn discovery() {
    let html = r#"<html><head><LINK rel="alternate" type="application/rss+xml" title="Posts" href="/feed.xml">
      <link href='https://cdn.x/atom' rel='alternate' type='application/atom+xml'/><link rel="stylesheet" href="s.css"></head>"#;
    let f = discover::links_in_html("https://x.com/blog/post", html);
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].url, "https://x.com/feed.xml");
    assert_eq!(f[0].title.as_deref(), Some("Posts"));
    assert_eq!(f[1].url, "https://cdn.x/atom");
    assert_eq!(discover::resolve("https://x.com/a/b?q", "c"), "https://x.com/a/c");
    assert_eq!(discover::normalise_input(" x.com "), "https://x.com");
    assert!(discover::common_candidates("https://x.com/").contains(&"https://x.com/feed".to_string()));
}

#[test]
fn thumb_cache_caps() {
    let d = tempfile::tempdir().unwrap();
    let c = ThumbCache::new(d.path(), 250).unwrap();
    for i in 0..5 { c.put(&format!("u{i}"), &[0u8; 100]).unwrap(); std::thread::sleep(std::time::Duration::from_millis(15)); }
    let total: u64 = std::fs::read_dir(d.path()).unwrap().flatten().map(|e| e.metadata().unwrap().len()).sum();
    assert!(total <= 250);
    assert!(c.get("u4").is_some() && c.get("u0").is_none());
}

#[test]
fn ages() { assert_eq!(age_label(7200, 0), "2 h"); assert_eq!(age_label(30, 0), "now"); }

#[test]
fn prefs_persist() {
    use tang_feed::{prefs::Prefs, rank::Algorithm};
    let e = Engine::in_memory();
    let mut p = Prefs::load(&e.store);
    assert_eq!(p.algorithm, Algorithm::Latest);
    p.algorithm = Algorithm::Rules("mine".into()); p.tag_weights.set("rust", 2); p.rules.insert("mine".into(), "base = \"latest\"".into());
    p.save(&e.store).unwrap();
    assert_eq!(Prefs::load(&e.store), p);
}

/// Exit target: the −1 page opens in < 150 ms from a cached store with 500 items.
/// Desktop numbers are a sanity bound; the device check is in ROADMAP.
#[test]
fn open_500_items_fast() {
    use tang_feed::{rank::*, tags::TagWeights, Item};
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::open(dir.path()).unwrap();
    let items: Vec<Item> = (0..500).map(|i| Item { feed_url: format!("https://f{}/x", i % 25), key: format!("k{i}"), title: format!("Title number {i} about rust and phones"),
        link: Some(format!("https://f/{i}")), published: Some(1_700_000_000 - i * 600), summary: Some("summary text ".repeat(20)), thumbnail: None,
        categories: vec!["tech".into()], content: Some("<p>body</p>".repeat(50)), words: 800, author: None }).collect();
    e.store.upsert(&items, 1_700_000_000).unwrap();
    drop(e);
    let t0 = std::time::Instant::now();
    let e = Engine::open(dir.path()).unwrap();
    let entries = e.store.all(2000).unwrap();
    let (tw, w) = (TagWeights::default(), Weights::default());
    let c = Ctx { now: 1_700_000_000, subs: &e.subs.feeds, tag_weights: &tw, weights: &w, wpm: 230.0, seed: 1, tag_filter: None };
    for a in Algorithm::builtins() { let _ = rank(&entries, &a, &c, None); }
    let ms = t0.elapsed().as_millis();
    eprintln!("open + rank 500 items × 5 algorithms: {ms} ms");
    assert_eq!(entries.len(), 500);
    assert!(ms < 150, "{ms} ms");
}

#[test]
fn job_never_overwrites_subscriptions() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Engine::open(dir.path()).unwrap();
    ui.subscribe(Subscription::new("https://a.com/f", "A")).unwrap();
    let mut job = Engine::open(dir.path()).unwrap();
    job.read_only_subs = true;
    ui.subscribe(Subscription::new("https://b.com/f", "B")).unwrap(); // while the job runs
    let m = Mock(RefCell::default(), RefCell::default());
    job.refresh(&m, &["https://a.com/f".to_string()], 0).unwrap();
    assert_eq!(Engine::open(dir.path()).unwrap().subs.feeds.len(), 2);
}

#[test]
fn parallel_fetch_keeps_order_and_replays() {
    struct Slow;
    impl Transport for Slow {
        fn get(&self, r: &Request) -> Outcome {
            std::thread::sleep(std::time::Duration::from_millis(50));
            Outcome::Fresh { body: RSS.replace("<guid>a</guid>", &format!("<guid>{}</guid>", r.url)).into(), etag: None, last_modified: None, retry_after: None }
        }
    }
    let mut e = Engine::in_memory();
    let subs: Vec<Subscription> = (0..24).map(|i| Subscription::new(format!("https://f{i}.com/x"), "")).collect();
    e.subscribe_all(subs).unwrap();
    let urls = e.due(0, true).unwrap();
    let t0 = std::time::Instant::now();
    let got = fetch_parallel(&Slow, e.requests(&urls), FETCH_WORKERS);
    assert!(t0.elapsed() < std::time::Duration::from_millis(24 * 50 / 3), "parallel: {:?}", t0.elapsed());
    assert_eq!(got.iter().map(|g| g.0.clone()).collect::<Vec<_>>(), urls);
    let r = e.refresh(&Replay::new(got), &urls, 0).unwrap();
    assert_eq!((r.fetched, r.new_items), (24, 24));
}

#[test]
fn thumbnails_decode_and_shrink() {
    use image::{ImageFormat, Rgba, RgbaImage};
    let mut src = RgbaImage::new(1600, 900);
    for p in src.pixels_mut() { *p = Rgba([200, 10, 30, 255]) }
    for fmt in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let im = if fmt == ImageFormat::Jpeg { image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(src.clone()).to_rgb8()) } else { image::DynamicImage::ImageRgba8(src.clone()) };
        im.write_to(&mut bytes, fmt).unwrap();
        let (w, h, bgra) = tang_feed::thumbs::decode(bytes.get_ref()).unwrap_or_else(|| panic!("{fmt:?}"));
        assert_eq!((w, h), (640, 360), "{fmt:?}");
        assert!(bgra[0] < 60 && bgra[2] > 150, "{fmt:?}: BGRA order, got {:?}", &bgra[..4]);
    }
    assert!(tang_feed::thumbs::decode(b"<html>not an image</html>").is_none());
}

#[test]
fn finds_feeds_linked_only_from_body_anchors() {
    use tang_feed::discover;
    let html = r#"<nav><a href = '/about'>About</a> <a class = 'icon icon-rss' href = '/feed.atom' title = 'feed'>x</a>
        <a href="https://other.com/feed.atom">them</a> <a href="/tags/feed">tag</a> <abbr>no</abbr></nav>"#;
    let c = discover::anchor_candidates("https://martinfowler.com/", html);
    assert_eq!(c.first().map(String::as_str), Some("https://martinfowler.com/feed.atom"));
    assert!(!c.iter().any(|u| u.contains("other.com")));
    assert!(!c.iter().any(|u| u.ends_with("/about")));
    assert!(discover::common_candidates("https://x.com/").contains(&"https://x.com/feed.atom".to_string()));
    assert_eq!(discover::root_of("https://x.com/blog/post?a=1"), "https://x.com/");
}

#[test]
fn sibling_hosts_cover_blog_and_www() {
    use tang_feed::discover::sibling_hosts;
    assert_eq!(sibling_hosts("https://codinghorror.com"), vec!["https://blog.codinghorror.com/", "https://www.codinghorror.com/"]);
    assert_eq!(sibling_hosts("https://www.x.com/a"), vec!["https://blog.x.com/", "https://x.com/"]);
    assert!(sibling_hosts("https://blog.x.com/").is_empty());
    assert!(sibling_hosts("https://127.0.0.1/").is_empty());
}
