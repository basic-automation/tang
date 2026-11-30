use tang_feed::reader::{extract, Block, Inline};

fn texts(html: &str) -> Vec<String> {
    extract("https://example.com/a", html).blocks.iter().filter_map(|b| match b {
        Block::Heading(_, t) => Some(t.clone()),
        Block::Para(v) | Block::Bullet(v) | Block::Quote(v) => Some(v.iter().map(|i| match i { Inline::Text(t) => t.as_str(), Inline::Link { text, .. } => text.as_str() }).collect()),
        _ => None,
    }).collect()
}

#[test]
fn share_bar_and_repeated_title_are_dropped() {
    // Shape of the Quanta page read aloud on the phone: nav link, the title again, share bar.
    let html = r##"<html><head><title>Does Behavior Emerge From Beyond the Physical World? | Quanta Magazine</title></head><body><article>
        <p><a href="/">Home</a></p>
        <h1>Does Behavior Emerge From Beyond the Physical World?</h1>
        <p>Read Later</p><h4>Share</h4><p><a href="#">Copied!</a></p><p><a href="#c">Comments</a></p><p>Read Later</p>
        <p>Of all the many unpopular positions I've taken over the decades, this one has by far generated the most pushback, the biologist wrote.</p>
        <h2>Comments on the proposal</h2>
        <blockquote>Share</blockquote>
        <p>·<a href="#">Follow</a></p>
        <p>Home is where the heart is, and the lab is where the frogs are, he said.</p>
    </article></body></html>"##;
    let t = texts(html);
    assert_eq!(t, vec![
        "Of all the many unpopular positions I've taken over the decades, this one has by far generated the most pushback, the biologist wrote.".to_string(),
        "Comments on the proposal".into(),
        "Share".into(), // a quote is the author's words, never chrome
        "Home is where the heart is, and the lab is where the frogs are, he said.".into(),
    ]);
}

#[test]
fn a_title_repeated_after_the_body_starts_stays() {
    let html = r##"<html><head><title>Frogs and Platonic Space</title></head><body><article>
        <p>This is the first real paragraph of the article and it has plenty of words in it.</p>
        <h2>Frogs and Platonic Space</h2>
    </article></body></html>"##;
    assert_eq!(texts(html).len(), 2);
}
