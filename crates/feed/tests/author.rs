//! Author attribution: feed authors, the aggregator rule, page bylines.
use tang_feed::parse::{is_aggregated, name_from_email, parse};
use tang_feed::reader::{byline, extract, sanitize_author};

fn fx(name: &str) -> Vec<u8> { std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap() }
fn authors(url: &str, name: &str) -> Vec<Option<String>> { parse(url, &fx(name)).unwrap().items.into_iter().map(|i| i.author).collect() }

#[test]
fn real_feeds_carry_authors() {
    // Atom <author><name>
    assert!(authors("https://simonwillison.net/atom/everything/", "simonw.atom").iter().all(|a| a.as_deref() == Some("Simon Willison")));
    // RSS dc:creator
    let ny = authors("https://rss.nytimes.com/services/xml/rss/nyt/Technology.xml", "nytimes.xml");
    assert!(ny.contains(&Some("Patricia Cohen".into())), "{ny:?}");
    assert!(authors("https://lwn.net/headlines/rss", "lwn.xml").iter().any(|a| a.as_deref() == Some("jzb")));
    // Atom feed-level author falls back onto entries
    assert!(authors("https://jvns.ca/atom.xml", "jvns.xml").iter().all(|a| a.as_deref() == Some("Julia Evans")));
}

#[test]
fn rss_author_email_and_dc_creator() {
    let x = br#"<?xml version="1.0"?><rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><channel><title>T</title><link>https://ex.com/</link>
      <item><title>a</title><link>https://ex.com/a</link><author>jane@ex.com (Jane Doe)</author></item>
      <item><title>b</title><link>https://ex.com/b</link><dc:creator><![CDATA[ By  John   Roe ]]></dc:creator></item>
      <item><title>c</title><link>https://ex.com/c</link><author>noreply@ex.com</author></item>
      <item><title>d</title><link>https://ex.com/d</link><author>mary.major@ex.com</author></item>
      <item><title>e</title><link>https://ex.com/e</link><dc:creator>Jane Doe (Reuters)</dc:creator></item>
    </channel></rss>"#;
    let a: Vec<_> = parse("https://ex.com/feed", x).unwrap().items.into_iter().map(|i| i.author).collect();
    assert_eq!(a, vec![Some("Jane Doe".into()), Some("John Roe".into()), None, Some("Mary Major".into()), Some("Jane Doe (Reuters)".into())]);
}

#[test]
fn json_feed_authors() {
    let j = br#"{"version":"https://jsonfeed.org/version/1.1","title":"J","home_page_url":"https://j.org/","authors":[{"name":"Feed Owner"}],
      "items":[{"id":"1","url":"https://j.org/1","title":"one","authors":[{"name":"Ann Lee"},{"name":"Bo Chen"}]},
               {"id":"2","url":"https://j.org/2","title":"two"}]}"#;
    let a: Vec<_> = parse("https://j.org/feed.json", j).unwrap().items.into_iter().map(|i| i.author).collect();
    assert_eq!(a, vec![Some("Ann Lee & Bo Chen".into()), Some("Feed Owner".into())]);
}

#[test]
fn aggregators_never_show_the_submitter() {
    // Lobsters / HN link off-site: the <author> is whoever submitted it.
    for (url, f) in [("https://lobste.rs/rss", "lobsters.xml"), ("https://hnrss.org/frontpage", "hn.xml")] {
        let p = parse(url, &fx(f)).unwrap();
        for i in p.items.iter().filter(|i| i.link.as_deref().is_some_and(|l| !l.contains("lobste.rs") && !l.contains("ycombinator.com"))) {
            assert_eq!(i.author, None, "{f}: {:?} {:?}", i.link, i.author);
        }
    }
    assert!(is_aggregated("https://blog.other.org/post", "https://lobste.rs/rss", Some("https://lobste.rs/")));
    assert!(!is_aggregated("https://lobste.rs/s/abc", "https://lobste.rs/rss", Some("https://lobste.rs/")));
    // Feed hosted elsewhere (feedburner) but items on the homepage: not an aggregator.
    assert!(!is_aggregated("https://www.example.com/p", "https://feeds.feedburner.com/ex", Some("https://example.com/")));
    assert!(!is_aggregated("https://www.bbc.co.uk/news/x", "https://feeds.bbci.co.uk/news/rss.xml", Some("https://www.bbc.co.uk/news")));
    assert!(!is_aggregated("https://blog.ex.com/p", "https://ex.com/feed", None));
    assert!(!is_aggregated("https://news.bbc.de/x", "https://bbc.de/feed", None));
    assert!(!is_aggregated("https://blog.ex.io/p", "https://ex.io/feed", None));
    assert!(!is_aggregated("https://feedproxy.google.com/~r/ex/~3/abc/", "https://feeds.feedburner.com/ex", Some("https://example.com")));
}

#[test]
fn email_names() {
    assert_eq!(name_from_email("jane.doe@x.com").as_deref(), Some("Jane Doe"));
    assert_eq!(name_from_email("jdoe@x.com"), None);
    assert_eq!(name_from_email("no.reply@x.com"), None);
    assert_eq!(name_from_email("user42@x.com"), None);
}

#[test]
fn sanitising() {
    assert_eq!(sanitize_author("  By   Jane\n Doe ").as_deref(), Some("Jane Doe"));
    assert_eq!(sanitize_author("by: Jane Doe,").as_deref(), Some("Jane Doe"));
    assert_eq!(sanitize_author("Zoë Ångström").as_deref(), Some("Zoë Ångström"));
    for junk in ["https://ex.com/author/jane", "www.ex.com", "@jane", "jane@ex.com", "/u/jane", "admin", "123", "", "   ", &"x".repeat(120)] {
        assert_eq!(sanitize_author(junk), None, "{junk:?}");
    }
}

#[test]
fn byline_json_ld_first() {
    let h = r#"<html><head><meta name="author" content="Meta Name">
      <script type="application/ld+json">{"@context":"https://schema.org","@graph":[{"@type":"WebSite"},{"@type":"NewsArticle","author":[{"@type":"Person","name":"Ld One"},{"@type":"Person","name":"Ld Two"}]}]}</script>
      </head><body><article><p>Hello there world.</p></article></body></html>"#;
    assert_eq!(byline(h).as_deref(), Some("Ld One & Ld Two"));
    assert_eq!(extract("https://ex.com/a", h).byline.as_deref(), Some("Ld One & Ld Two"));
    let s = r#"<script type="application/ld+json">{"author":"Plain String"}</script>"#;
    assert_eq!(byline(s).as_deref(), Some("Plain String"));
}

#[test]
fn byline_meta_and_markup() {
    assert_eq!(byline(r#"<head><meta name="author" content="By Meta Person"></head>"#).as_deref(), Some("Meta Person"));
    // article:author is usually a profile URL: skip it, fall through to rel=author.
    let h = r#"<head><meta property="article:author" content="https://facebook.com/someone"></head>
      <body><span>Story by <a rel="author" href="/u/x">Rel Author</a></span></body>"#;
    assert_eq!(byline(h).as_deref(), Some("Rel Author"));
    assert_eq!(byline(r#"<meta property="article:author" content="Named Person">"#).as_deref(), Some("Named Person"));
    let c = r#"<body><div class="post-meta"><p class="byline">By <b>Class Person</b> | <time>Nov 3</time></p></div></body>"#;
    assert_eq!(byline(c).as_deref(), Some("Class Person"));
}

#[test]
fn byline_junk_rejected() {
    let h = r#"<head><meta name="author" content="admin"><meta property="article:author" content="https://ex.com/me"></head>
      <body><a rel="author" href="/x">@handle</a><div class="author"><img src="a.png"></div></body>"#;
    assert_eq!(byline(h), None);
    assert_eq!(byline("<script type=\"application/ld+json\">{not json</script><p>x</p>"), None);
}
