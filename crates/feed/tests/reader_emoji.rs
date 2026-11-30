use tang_feed::reader::{extract, Block, Inline};
use tang_feed::speak::plain_text;

#[test]
fn emoji_are_dropped_from_reader_text_and_links() {
    let a = extract("https://x.test/", "<article><p>Join the <a href=\"/c\">Cantina 🔒</a> now 🎉 gang.</p><p><a href=\"/e\">🔥</a></p></article>");
    let Block::Para(v) = &a.blocks[0] else { panic!("{:?}", a.blocks) };
    assert!(v.iter().any(|i| matches!(i, Inline::Link { text, .. } if text == "Cantina")), "{v:?}");
    let t = plain_text(&a.blocks[0]).unwrap();
    assert!(!t.chars().any(tang_feed::reader::is_emoji), "{t}");
    assert_eq!(t, "Join the Cantina now gang.");
    // An emoji-only link leaves no empty link behind.
    assert_eq!(a.blocks.len(), 1, "{:?}", a.blocks);
    // Text-font symbols survive; emoji-presentation ones go.
    let b = extract("https://x.test/", "<article><p>Done \u{2713} \u{2605}\u{2605} ok \u{2764}\u{FE0F} gang.</p></article>");
    assert_eq!(plain_text(&b.blocks[0]).unwrap(), "Done \u{2713} \u{2605}\u{2605} ok gang.");
}
