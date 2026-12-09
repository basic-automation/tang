//! Desktop check of the reader + read-aloud script: `cargo run -p tang-feed --example read_dump -- URL|file:PATH [title]`.
//! Prints the extracted blocks, then every spoken chunk.
use tang_feed::{fetch::*, reader, speak};

fn main() {
    let url = std::env::args().nth(1).expect("URL");
    let title = std::env::args().nth(2);
    // A local file (`file:PATH`) stands in for the page, e.g. a feed entry's content.
    let html = match url.strip_prefix("file:") {
        Some(p) => std::fs::read(p).expect("read"),
        None => HttpTransport::default().get_prefix(&url, tang_feed::flog::Kind::Article, 8 << 20).expect("fetch"),
    };
    let a = reader::extract(&url, &String::from_utf8_lossy(&html));
    println!("== {} blocks, {} words, byline {:?}", a.blocks.len(), a.words, a.byline);
    for (i, b) in a.blocks.iter().enumerate() {
        let s = format!("{b:?}");
        println!("[{i}] {}", s.chars().take(160).collect::<String>());
    }
    let s = speak::build_script(title.as_deref().or(a.title.as_deref()), a.byline.as_deref(), &a, speak::Options::default());
    println!("== {} chunks", s.chunks.len());
    for (i, c) in s.chunks.iter().enumerate() { println!("{i:4} {:?} | {}", c.source, c.text) }
}
