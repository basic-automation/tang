use tang_feed::{lists::*, reader::*, Subscription};

#[test]
fn reader_extracts_article() {
    let html = r#"<html><head><title> My  post </title><meta property="og:image" content="/hero.jpg"><script>evil()</script></head>
    <body><nav><a href="/">Home</a></nav><article><h1>Heading</h1><p>Hello <a href="/x">link</a> &amp; world.</p>
    <script>alert(1)</script><img src="a.png" alt="pic"><blockquote>Quoted</blockquote><ul><li>One</li><li>Two</li></ul>
    <pre>fn main() {}</pre><p onclick="x()">Last</p></article><footer>foot</footer></body></html>"#;
    let a = extract("https://b.com/posts/p", html);
    assert_eq!(a.title.as_deref(), Some("My post"));
    assert_eq!(a.hero.as_deref(), Some("https://b.com/hero.jpg"));
    assert_eq!(a.blocks[0], Block::Heading(1, "Heading".into()));
    assert_eq!(a.blocks[1], Block::Para(vec![Inline::Text("Hello ".into()), Inline::Link { text: "link".into(), href: "https://b.com/x".into() }, Inline::Text(" & world.".into())]));
    assert_eq!(a.blocks[2], Block::Image { src: "https://b.com/posts/a.png".into(), alt: "pic".into(), w: None, h: None });
    assert!(matches!(&a.blocks[3], Block::Quote(_)));
    assert!(matches!(&a.blocks[4], Block::Bullet(_)) && matches!(&a.blocks[5], Block::Bullet(_)));
    assert_eq!(a.blocks[6], Block::Code("fn main() {}".into()));
    let all = format!("{:?}", a.blocks);
    assert!(!all.contains("alert") && !all.contains("evil") && !all.contains("Home") && !all.contains("foot"));
    assert_eq!(a.minutes(230.0), 1);
}

#[test]
fn list_hosts() {
    assert_eq!(classify("https://github.com/o/r.git"), Some(Host::GitHub { owner: "o".into(), repo: "r".into() }));
    assert_eq!(classify("https://codeberg.org/o/r"), Some(Host::Gitea { host: "codeberg.org".into(), owner: "o".into(), repo: "r".into() }));
    assert!(matches!(classify("https://x.com/list.opml"), Some(Host::DirectOpml(_))));
    assert_eq!(classify("http://github.com/o/r"), None);
    let gh = classify("https://github.com/o/r").unwrap();
    assert_eq!(raw_url(&gh, "a/b.opml"), "https://raw.githubusercontent.com/o/r/HEAD/a/b.opml");
    let j = r#"{"tree":[{"path":"README.md","type":"blob"},{"path":"x/Tech.opml","type":"blob"},{"path":"x","type":"tree"}]}"#;
    assert_eq!(opml_paths(j), vec!["x/Tech.opml"]);
    assert!(builtins().iter().all(|l| l.opml_urls.iter().all(|u| u.starts_with("https://raw.githubusercontent.com/"))));
    let mut a = Subscription::new("https://a/f", "A"); a.tags = vec!["Tech".into()];
    let mut b = Subscription::new("https://b/f", "B"); b.tags = vec!["Tech".into(), "News".into()];
    let subs = vec![a.clone(), b];
    assert_eq!(summarize(&subs), "2 groups · 2 feeds");
    assert_eq!(categories(&subs)[0], ("Tech".into(), 2));
    let mut l = builtins().remove(1); l.seen = vec![];
    assert_eq!(new_in_list(&l, &subs, &[a]).len(), 1);
}
