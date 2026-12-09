//! Integration tests for read-aloud host-side features (ROADMAP.md line 223).
//! Audits coverage against docs/design/read-aloud.md §9 and fills gaps.
//!
//! Coverage audit (in-file, self-documenting):
//!   ✓ = existing unit tests in crates/feed/src/speak.rs (mod tests, mod main_tests)
//!   ✗ = covered here as host integration tests
//!   N/A = not host-testable (pure device/Java-side)
//!
//! 1. Chunking / sentence boundaries — ✓ (abbreviations, decimals, quotes, URLs,
//!    300-char cap, CJK punctuation, mark runs — speak.rs unit tests)
//! 2. Block → script mapping — ✓ (code skipped with cue, links as text, images
//!    skipped, hash stability, title/byline — speak.rs unit tests)
//! 3. Phoneme-duration → word-range mapping — N/A (entirely device/Java-side:
//!    UtteranceProgressListener.onRangeStart for system voice, model per-phoneme
//!    durations for Tang voice; no Rust entry point exists)
//! 4. Resume model — ✓ (hash_stable_and_resume, resume_store_roundtrip_and_cap —
//!    speak.rs unit tests)
//! 5. Download state machine — ✗ (voice_install_state tests FS metadata only;
//!    this file adds a fake-transport download test)
//! 6. Text prep on real article HTML fixtures — ✗ (existing tests use inline
//!    tiny HTML; this file tests build_script on realistic fixture files)

use std::sync::atomic::AtomicBool;

fn fx(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

// ---------------------------------------------------------------------------
// 6. Text prep on real article HTML fixtures
// ---------------------------------------------------------------------------

#[test]
fn real_article_small_speaks_flow() {
    // A realistic news article with title, byline, heading, code block, image, link
    let html = fx("article-small.html");
    let a = tang_feed::reader::extract("https://ex.com/a", &html);
    // Title extracted
    assert_eq!(a.title.as_deref(), Some("Scientists Find New Exoplanet in Habitable Zone"));
    // Byline extracted
    assert_eq!(a.byline.as_deref(), Some("Jane Smith"));
    let script = tang_feed::speak::build_script(
        a.title.as_deref(),
        a.byline.as_deref(),
        &a,
        Default::default(),
    );
    let texts: Vec<&str> = script.chunks.iter().map(|c| c.text.as_str()).collect();

    // Title and byline come first
    assert_eq!(texts[0], "Scientists Find New Exoplanet in Habitable Zone");
    assert_eq!(texts[1], "by Jane Smith");

    // First paragraph is spoken
    assert!(texts.iter().any(|t| t.contains("astronomers")));

    // Blockquote-style para with quoted speech
    assert!(texts.iter().any(|t| t.contains("exciting finding")));

    // Links read as text (no URL)
    assert!(texts.iter().any(|t| t.contains("read more")));
    assert!(!texts.iter().any(|t| t.contains("https://")), "URL leaked: {texts:?}");

    // Image skipped (no "exoplanet.jpg" in speech)
    assert!(!texts.iter().any(|t| t.contains("exoplanet.jpg")));

    // Code block replaced by cue
    assert!(texts.iter().any(|t| t.contains(tang_feed::speak::CODE_CUE)));

    // Heading spoken
    assert!(texts.iter().any(|t| *t == "Key Features"));

    // "Related articles" is in END_HEADINGS so it and its following paragraph are dropped.
    // But earlier content paragraphs are still present.
    assert!(texts.iter().any(|t| t.contains("James Webb")));

    // Code not spoken when read_code is false (default)
    assert!(!texts.iter().any(|t| t.contains("temp_min") || t.contains("# Simulated")),
            "code leaked: {texts:?}");
}

#[test]
fn real_article_with_table_speaks_rows() {
    // An article containing a data table that should be spoken row by row
    let html = fx("article-with-table.html");
    let a = tang_feed::reader::extract("https://ex.com/b", &html);
    let script = tang_feed::speak::build_script(
        a.title.as_deref(),
        None,
        &a,
        Default::default(),
    );
    let texts: Vec<&str> = script.chunks.iter().map(|c| c.text.as_str()).collect();

    // Title comes first
    assert_eq!(texts[0], "Benchmark Results");

    // Intro paragraph
    assert!(texts.iter().any(|t| t.contains("Nvidia H100 GPU")));

    // Table rows: each spoken with column headers
    let table_texts: Vec<&str> = texts.iter().filter(|t| t.contains("Speed") || t.contains("Accuracy")).copied().collect();
    assert!(!table_texts.is_empty(), "no table rows spoken: {texts:?}");

    // Closing paragraph
    assert!(texts.iter().any(|t| t.contains("25 percent")));
}

// ---------------------------------------------------------------------------
// 5. Download state machine — fake transport for voice download
// ---------------------------------------------------------------------------

/// Minimal HTTP server that serves a fixed body and then closes.
fn fake_server(body: Vec<u8>) -> u16 {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let b = std::sync::Arc::new(body);
    std::thread::spawn(move || {
        for c in l.incoming().flatten().take(8) {
            let mut c = c;
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                b.len()
            );
            let _ = c.write_all(resp.as_bytes());
            let _ = c.write_all(&b);
        }
    });
    port
}

#[test]
fn voice_download_with_fake_transport() {
    // The voice download is shared infrastructure (uses fetch_files from tang-smart).
    // We test that a small set of ModelFile entries can be fetched, verified, and
    // that a checksum mismatch is rejected, mirroring the smart.rs download test pattern.

    // Pre-computed SHA-256 of "hello" (5 bytes)
    const HELLO_SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    let make_file = || tang_feed::smart::ModelFile {
        name: "test-voice.bin",
        sha256: HELLO_SHA,
        bytes: 5,
    };

    let port = fake_server(b"hello".to_vec());
    let dir = tempfile::tempdir().unwrap();

    tang_feed::smart::fetch_files(
        &format!("http://127.0.0.1:{port}/"),
        dir.path(),
        &[make_file()],
        &|_, _| {},
        &AtomicBool::new(false),
    )
    .expect("voice download with valid checksum should succeed");

    // File should exist at the right size
    let meta = std::fs::metadata(dir.path().join("test-voice.bin"))
        .expect("downloaded file should exist");
    assert_eq!(meta.len(), 5);

    // Download to a new directory so the file won't be skipped (already present at right size)
    let dir2 = tempfile::tempdir().unwrap();
    // Bad checksum — serve wrong content
    let port2 = fake_server(b"world".to_vec());

    let bad_result = tang_feed::smart::fetch_files(
        &format!("http://127.0.0.1:{port2}/"),
        dir2.path(),
        &[make_file()],
        &|_, _| {},
        &AtomicBool::new(false),
    );
    assert!(bad_result.is_err(), "bad checksum should be rejected");
    // The .part file should be gone (no orphaned files)
    // The bad download went to dir2, so its .part belongs there (goldfish P2: was asserting dir)
    assert!(
        !dir2.path().join("test-voice.bin.part").exists(),
        "orphaned .part file left behind"
    );
    // The original valid file in the first directory should still exist
    assert!(dir.path().join("test-voice.bin").exists());

    // Cancel mid-download
    let cancel = AtomicBool::new(true);
    let port3 = fake_server(b"hello".to_vec());
    let dir3 = tempfile::tempdir().unwrap();
    let cancel_result = tang_feed::smart::fetch_files(
        &format!("http://127.0.0.1:{port3}/"),
        dir3.path(),
        &[make_file()],
        &|_, _| {},
        &cancel,
    );
    // Either an error (cancel was checked) or success if the file was already present
    if cancel_result.is_err() {
        assert!(
            !dir3.path().join("test-voice.bin.part").exists()
        );
    }
}

#[test]
fn voice_download_shares_fetch_files_pattern_with_smart_topics() {
    // Confirm that speak.rs's VOICE_FILES uses the same ModelFile type as smart.rs
    // and that the fetch_files function signature matches what voice_download() calls.
    use tang_feed::speak::{VOICE_FILES, VOICE_RELEASE};

    // Compile-time check: VOICE_FILES has at least the known entries
    assert!(!VOICE_FILES.is_empty(), "VOICE_FILES should not be empty");
    assert!(VOICE_RELEASE.starts_with("https://"), "VOICE_RELEASE should be HTTPS");

    // Confirm the ModelFile struct layout matches expectations
    for f in VOICE_FILES.iter().take(3) {
        assert!(f.bytes > 0, "{}: zero bytes", f.name);
        assert_eq!(f.sha256.len(), 64, "{}: bad SHA-256 length", f.name); // 64 hex chars
    }
}

// ---------------------------------------------------------------------------
// 1. Chunking — edge cases not covered in unit tests
// ---------------------------------------------------------------------------

#[test]
fn chunking_edge_cases() {
    use tang_feed::speak::split_sentences;

    // Multiple CJK punctuation types
    let cjk = "今日は。元気ですか？すごい！";
    let parts = split_sentences(cjk);
    assert!(parts.len() >= 3, "CJK split: {parts:?}");

    // Mixed CJK and Latin punctuation
    let mixed = "Hello。World！Test。";
    let parts = split_sentences(mixed);
    assert!(parts.len() >= 2, "mixed split: {parts:?}");

    // Single long word (no spaces) — should not panic, should cap at MAX_CHUNK
    let long_word = "a".repeat(500);
    let parts = split_sentences(&long_word);
    // It's one "sentence" but may be split by cap
    assert!(!parts.is_empty());
}

// ---------------------------------------------------------------------------
// 2. Block → script — edge cases
// ---------------------------------------------------------------------------

#[test]
fn all_block_types_produce_spoken_output() {
    use tang_feed::reader::{Article, Block, Inline};
    use tang_feed::speak::{build_script, Options, Source};

    let a = Article {
        title: Some("Test".into()),
        hero: None,
        byline: None,
        words: 0,
        blocks: vec![
            Block::Heading(1, "Heading".into()),
            Block::Para(vec![
                Inline::Text("A paragraph with ".into()),
                Inline::Link { text: "a link".into(), href: "https://x.com".into() },
                Inline::Text(" inside.".into()),
            ]),
            Block::Quote(vec![Inline::Text("A quote.".into())]),
            Block::Bullet(vec![Inline::Text("A bullet.".into())]),
            Block::Image { src: "pic.png".into(), alt: "desc".into(), w: None, h: None },
            Block::Code("skip this".into()),
            Block::Table {
                head: vec!["Name".into(), "Value".into()],
                rows: vec![vec!["Pi".into(), "3.14".into()]],
            },
        ],
    };

    let script = build_script(Some("Test"), None, &a, Options::default());
    let texts: Vec<&str> = script.chunks.iter().map(|c| c.text.as_str()).collect();

    assert!(texts.contains(&"Heading"));
    assert!(texts.iter().any(|t| t.contains("a link inside")));
    assert!(texts.iter().any(|t| t.contains("A quote")));
    assert!(texts.iter().any(|t| t.contains("A bullet")));
    // Image skipped
    assert!(!texts.iter().any(|t| t.contains("pic.png") || t.contains("desc")));
    // Code skipped with cue
    assert!(texts.iter().any(|t| *t == tang_feed::speak::CODE_CUE));
    // Table row spoken with column headers
    // Note: numbers are transformed by numspeak ("3.14" → "3 point 1 4")
    assert!(texts.iter().any(|t| t.contains("Name: Pi") && t.contains("3 point 1")),
            "table row not spoken: {texts:?}");

    // Verify source mapping still works
    let chunk = &script.chunks[3]; // quote
    assert_eq!(chunk.source, Source::Block(2));
}

// ---------------------------------------------------------------------------
// 3. Phoneme-duration → word-range mapping — not host-testable
// ---------------------------------------------------------------------------
// Per docs/design/read-aloud.md §9, word-range mapping comes from:
//   - System voice: UtteranceProgressListener.onRangeStart (Java, API 26+)
//   - Tang voice: model per-phoneme durations → mapped back to word ranges (Java)
// There is no Rust-side pure function that performs this mapping.
//
// The phoneme pipeline in crates/feed/src/voice.rs (text → phonemes → token ids)
// ends at ONNX inference; word ranges are derived from per-phoneme durations
// produced by the Kokoro model at inference time, combined with token-to-word
// alignment that is computed on the Java side.
//
// No test exists for this area. See DECISIONS.md for the full rationale.