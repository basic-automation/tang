use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tang_feed::smart::{self, Embedder, Key};
use tang_feed::store::{Entry, Store};
use tang_feed::Item;

fn item(feed: &str, key: &str, title: &str, t: i64) -> Item {
    Item { feed_url: feed.into(), key: key.into(), title: title.into(), link: None, published: Some(t), summary: Some(format!("<p>{title} &amp; co</p>")),
           thumbnail: None, categories: vec![], content: None, words: 500, author: None }
}

/// Bag-of-words "embedder": deterministic, similar titles → similar vectors.
struct Fake(usize);
impl Embedder for Fake {
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        self.0 += 1;
        Ok(texts.iter().map(|t| {
            let mut v = vec![0f32; smart::DIM];
            for w in t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 3) {
                let h = w.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                v[(h as usize) % smart::DIM] += 1.0;
            }
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            v.iter().map(|x| x / n).collect()
        }).collect())
    }
}

fn library() -> Vec<Item> {
    let groups = [("rust", "Rust compiler borrow checker async tokio release crate"), ("garden", "Garden tomato planting compost soil pruning seeds"), ("space", "Space telescope galaxy rocket orbit launch mirror")];
    let mut v = vec![];
    let mut t = 1000;
    for (g, words) in groups {
        let w: Vec<&str> = words.split(' ').collect();
        for i in 0..8 { v.push(item("https://f/x", &format!("{g}{i}"), &format!("{} {} {}", w[0], w[1 + i % 6], w[1 + (i + 2) % 6]), t)); t += 10; }
    }
    v
}

#[test]
fn vectors_pass_similar_topics_remove() {
    let mut s = Store::in_memory().unwrap();
    s.upsert(&library(), 2000).unwrap();
    assert_eq!(s.missing_vectors(100).unwrap().len(), 24);
    let mut f = Fake(0);
    let p = smart::embed_pending(&mut s, &mut f, 5, Duration::from_secs(10)).unwrap();
    assert_eq!((p.embedded, p.left), (5, 19), "limit respected, newest first");
    let p = smart::embed_pending(&mut s, &mut f, 100, Duration::from_secs(10)).unwrap();
    assert_eq!((p.embedded, p.left), (19, 0));
    assert_eq!(smart::embed_pending(&mut s, &mut f, 100, Duration::from_secs(10)).unwrap().embedded, 0, "nothing re-embedded");
    let vecs = s.vectors().unwrap();
    assert_eq!(vecs.len(), 24);
    assert!(vecs.values().all(|v| v.len() == smart::DIM && (v.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-4));

    let entries = s.all(100).unwrap();
    let target: Key = ("https://f/x".into(), "rust0".into());
    let sim = smart::similar(&target, &entries, &vecs, 3, 0.1);
    assert!(sim.iter().all(|(e, _)| e.item.key.starts_with("rust")), "{:?}", sim.iter().map(|x| &x.0.item.key).collect::<Vec<_>>());
    assert!(!sim.iter().any(|(e, _)| e.item.key == "rust0"));

    let topics = smart::topics(&entries, &vecs);
    assert!(topics.len() >= 2, "{topics:?}");
    for t in &topics {
        let first = &t.keys[0].1[..4];
        assert!(t.keys.iter().all(|k| &k.1[..4] == first), "a topic mixes groups: {t:?}");
    }
    assert_eq!(topics, smart::topics(&entries, &vecs), "deterministic");

    // prune drops vectors with their items; remove() clears everything
    s.remove_feed("https://f/x").unwrap();
    assert_eq!(s.vector_count().unwrap(), 0);
    s.upsert(&library(), 2000).unwrap();
    smart::embed_pending(&mut s, &mut f, 100, Duration::from_secs(10)).unwrap();
    s.prune(1_000_000, 500, 10).unwrap();
    assert_eq!(s.vector_count().unwrap(), 0, "orphans pruned");
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(smart::dir(dir.path())).unwrap();
    std::fs::write(smart::dir(dir.path()).join("x"), b"1").unwrap();
    smart::remove(dir.path(), &s).unwrap();
    assert!(!smart::dir(dir.path()).exists());
    assert!(!smart::installed(dir.path()));
}

#[test]
fn text_and_batch() {
    let e = Entry { item: item("f", "k", "Hello", 0), fetched: 0, read: false, opened: false, opened_at: 0, read_secs: 0.0, depth: 0.0, scrolled_past: false, shared: false, less_like: false, user_tags: vec![], rejected_tags: vec![] };
    assert_eq!(smart::text_of(&e), "Hello. Hello & co");
    let json = r###"{"model":{"vocab":{"[PAD]":0,"[UNK]":100,"[CLS]":101,"[SEP]":102,"hello":7592,"world":2088,"!":999,"un":4895,"##aff":10354,"##able":3085,"cafe":7668}}}"###;
    let t = smart::WordPiece::from_tokenizer_json(json).unwrap();
    assert_eq!(t.encode("Hello, WORLD!"), vec![101, 7592, 100, 2088, 999, 102], "comma is unknown here");
    assert_eq!(t.encode("unaffable café"), vec![101, 4895, 10354, 3085, 7668, 102], "wordpiece + accents stripped");
    assert_eq!(t.encode(&"hello ".repeat(500)).len(), smart::MAX_TOKENS);
    let (ids, mask, _, b, seq) = smart::batch(&t, &["hello".into(), "hello world !".into()]);
    assert_eq!((b, seq), (2, 5));
    assert_eq!(&ids[..5], &[101, 7592, 102, 0, 0]);
    assert_eq!(&mask[..5], &[1, 1, 1, 0, 0]);
}

/// Every downloaded file must match its pinned hash; a bad one leaves no file behind.
#[test]
fn download_rejects_bad_checksum() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || for c in l.incoming().flatten().take(4) {
        let mut c = c; let mut b = [0u8; 2048]; let _ = c.read(&mut b);
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
    });
    let dir = tempfile::tempdir().unwrap();
    let r = smart::download_from(&format!("http://127.0.0.1:{port}/"), dir.path(), &|_, _| {}, &AtomicBool::new(false));
    assert!(r.unwrap_err().contains("checksum"));
    assert_eq!(std::fs::read_dir(smart::dir(dir.path())).unwrap().count(), 0, "no .part or file left");
    let r = smart::download_from(&format!("http://127.0.0.1:{port}/"), dir.path(), &|_, _| {}, &AtomicBool::new(true));
    assert!(r.is_err());
}

/// Real model (set TANG_MODEL_DIR to a dir with tokenizer.json [+ the model]): token ids match
/// the reference `tokenizers` crate on the 500-article bench corpus, and ort gives sane vectors.
#[test]
fn real_tokenizer_parity_and_ort() {
    let Ok(dir) = std::env::var("TANG_MODEL_DIR") else { eprintln!("skipped: TANG_MODEL_DIR unset"); return };
    let corpus = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/embed-bench/corpus.txt")).unwrap();
    let src = std::fs::read_to_string(format!("{dir}/tokenizer.json")).unwrap();
    let mine = smart::WordPiece::from_tokenizer_json(&src).unwrap();
    let mut reference = tokenizers::Tokenizer::from_file(format!("{dir}/tokenizer.json")).unwrap();
    reference.with_truncation(Some(tokenizers::TruncationParams { max_length: smart::MAX_TOKENS, ..Default::default() })).unwrap();
    reference.with_padding(None);
    let mut bad = 0;
    for line in corpus.lines() {
        let want: Vec<i64> = reference.encode(line, true).unwrap().get_ids().iter().map(|&x| x as i64).collect();
        if mine.encode(line) != want { bad += 1; if bad < 4 { eprintln!("mismatch: {line}\n mine {:?}\n want {:?}", mine.encode(line), want) } }
    }
    assert_eq!(bad, 0, "{bad} of {} lines tokenised differently", corpus.lines().count());

    #[cfg(feature = "ort")]
    if std::path::Path::new(&format!("{dir}/{}", smart::model_file())).exists() {
        let mut e = tang_feed::smart_ort::OrtEmbedder::load(std::path::Path::new(&dir)).unwrap();
        let v = e.embed(&["Rust compiler release".into(), "New Rust compiler version out".into(), "How to grow tomatoes".into()]).unwrap();
        let d = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        assert!(d(&v[0], &v[1]) > d(&v[0], &v[2]) + 0.2, "{} vs {}", d(&v[0], &v[1]), d(&v[0], &v[2]));
        let texts: Vec<String> = corpus.lines().map(str::to_owned).collect();
        let t0 = std::time::Instant::now();
        let all: Vec<Vec<f32>> = texts.chunks(smart::BATCH).flat_map(|c| e.embed(c).unwrap()).collect();
        eprintln!("ort: {} articles in {:?}", all.len(), t0.elapsed());
        let mut m: HashMap<usize, ()> = HashMap::new(); m.insert(all.len(), ());
        assert_eq!(all.len(), 500);
    }
}
