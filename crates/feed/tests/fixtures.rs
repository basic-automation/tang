//! Real-world feeds captured 2026-11-24 plus hand-made quirks. Each must parse into sane items.
use tang_feed::parse::parse;

fn fx(name: &str) -> Vec<u8> { std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap() }

const REAL: &[&str] = &["hn.xml","lobsters.xml","rust-blog.atom","github-blog.xml","xkcd.atom","daringfireball.json","jsonfeed.json",
  "arstechnica.xml","bbc.xml","nasa.xml","lwn.xml","kernel.xml","theverge.atom","youtube.atom","mozilla-hacks.xml","grapheneos.atom",
  "simonw.atom","jvns.xml","fasterthanlime.xml","wikipedia-featured.xml","nytimes.xml"];

#[test]
fn real_world_feeds_parse() {
    assert!(REAL.len() >= 20);
    for name in REAL {
        let p = parse(&format!("https://{name}/feed"), &fx(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!p.items.is_empty(), "{name}: no items");
        assert!(!p.title.is_empty(), "{name}: no title");
        let mut keys: Vec<&str> = p.items.iter().map(|i| i.key.as_str()).collect();
        for i in &p.items {
            assert!(!i.key.is_empty(), "{name}: empty key");
            assert!(!i.title.contains('<') || !i.title.contains('>'), "{name}: HTML in title {:?}", i.title);
            if let Some(l) = &i.link { assert!(l.starts_with("http"), "{name}: relative link {l}") }
        }
        let n = keys.len(); keys.sort(); keys.dedup();
        assert_eq!(keys.len(), n, "{name}: duplicate keys");
        assert!(p.items.iter().filter(|i| i.published.is_some()).count() * 2 >= p.items.len(), "{name}: dates mostly missing");
    }
}

#[test]
fn quirks() {
    let p = parse("https://q.example/feeds/rss.xml", &fx("quirks.xml")).unwrap();
    assert_eq!(p.title, "Quirks & bold");
    assert_eq!(p.items[0].title, "CDATA title & more");
    assert_eq!(p.items[0].link.as_deref(), Some("https://q.example/posts/relative"));
    assert_eq!(p.items[0].published, None, "malformed date tolerated");
    assert_eq!(p.items[1].key, p.items[2].key, "dedupe by link when no guid");
    assert_eq!(p.items[4].key, "tag:q,1");
    assert!(p.items[4].summary.as_deref().unwrap().contains("markup") && !p.items[4].summary.as_deref().unwrap().contains('<'));
}

#[test]
fn not_feeds() {
    assert!(parse("https://x/", &fx("not-a-feed.html")).is_err());
    assert!(parse("https://x/", &fx("reddit-rust.atom")).map(|p| p.items.is_empty()).unwrap_or(true));
}
