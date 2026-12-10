//! Read this thang (ROADMAP Phase 10) host tests, phase-10 branch: text prep on a real-shaped article,
//! phoneme-duration → word mapping, highlight fallback, language pick, resume clearing,
//! and the download state machine over a fake transport.
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use tang_feed::smart::{fetch_files_with, ModelFile, Transport};
use tang_feed::speak::*;

const POST: &str = include_str!("fixtures/articles/blog-post.html");

fn spoken(s: &Script) -> String { s.chunks.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" | ") }

#[test]
fn article_fixture_reads_body_and_skips_the_rest() {
    let a = tang_feed::reader::extract("https://example.com/post", POST);
    let s = build_script(Some("Shipping a launcher in Rust"), Some("Sam Example"), &a, Options::default());
    let all = spoken(&s);
    assert!(all.starts_with("Shipping a launcher in Rust"), "{all}");
    assert!(all.contains("render loop"), "{all}");
    assert!(all.contains("Measure first"), "{all}");
    assert!(!all.contains("println"), "code is not read: {all}");
    assert!(all.contains(CODE_CUE), "code is cued: {all}");
    assert!(!all.contains("Figure 1"), "captions skipped: {all}");
    assert!(!all.contains("About"), "nav skipped: {all}");
    // "Dr." and "e.g." don't end sentences; the decimal stays one number.
    let dr = s.chunks.iter().find(|c| c.text.contains("Smith")).expect("Dr. Smith chunk");
    assert!(dr.text.contains("flinging"), "Dr./e.g. kept in one sentence: {:?}", dr.text);
    assert!(!dr.text.contains("https://"), "URL not read letter by letter: {:?}", dr.text);
    for c in &s.chunks { assert!(c.start <= c.end && c.text.len() <= MAX_CHUNK + 40, "{c:?}") }
}

#[test]
fn article_lang_and_voice_pick() {
    assert_eq!(tang_feed::reader::html_lang(POST).as_deref(), Some("en-GB"));
    assert_eq!(tang_feed::reader::html_lang("<html><body>"), None);
    assert_eq!(tang_feed::reader::html_lang("<HTML xml:lang='de' >"), Some("de".into()));
    assert_eq!(tang_feed::reader::html_lang(r#"<html data-lang="x" lang=fr>"#), Some("fr".into()));
    let sys = vec!["en-US".to_string(), "de-DE".to_string()];
    assert_eq!(pick_voice(Some("en-GB"), true, &sys), VoicePick::Tang);
    assert_eq!(pick_voice(Some("en-GB"), false, &sys), VoicePick::System("en".into()));
    assert_eq!(pick_voice(Some("de"), true, &sys), VoicePick::System("de".into()), "Tang voices are English only");
    assert_eq!(pick_voice(None, true, &sys), VoicePick::Tang);
    match pick_voice(Some("ja-JP"), true, &sys) { VoicePick::Cant(m) => assert!(m.contains("ja") && m.contains("lang")), o => panic!("{o:?}") }
    assert_eq!(primary_lang("garbage!"), None);
}

#[test]
fn durations_map_to_words() {
    let text = "Hello, brave world.";
    let spans = word_spans(text);
    assert_eq!(spans.iter().map(|&(a, b)| &text[a..b]).collect::<Vec<_>>(), ["Hello", "brave", "world"]);
    // pad, h e l o, space, b r A v, space, w ɜ l d, pad
    let d = [2.0, 1.0, 1.0, 2.0, 2.0, 4.0, 1.0, 1.0, 3.0, 1.0, 2.0, 1.0, 2.0, 2.0, 3.0, 6.0];
    let t = word_times(&spans, &[4, 4, 4], &d, KOKORO_FRAME_MS).unwrap();
    assert_eq!(t[0], WordTime { start: 0, end: 5, t0: 50, t1: 200 });
    assert_eq!(t[1].t0, 300);
    assert_eq!(t[2].t1, (2 + 6 + 4 + 6 + 2 + 8) * 25);
    assert!(t.windows(2).all(|w| w[0].t1 <= w[1].t0), "monotonic");
    // Mismatched counts → no timings (sentence fallback), never a panic.
    assert_eq!(word_times(&spans, &[4, 4], &d, KOKORO_FRAME_MS), None);
    assert_eq!(word_times(&spans, &[4, 4, 5], &d, KOKORO_FRAME_MS), None);
    assert_eq!(word_times(&spans, &[4, 4, 4], &[f32::NAN; 16], KOKORO_FRAME_MS), None);
    assert_eq!(word_spans("don't stop-gap 3.5 x"), vec![(0, 5), (6, 14), (15, 18), (19, 20)]);
}

#[test]
fn highlight_falls_back_per_chunk() {
    let t = [WordTime { start: 0, end: 5, t0: 50, t1: 200 }, WordTime { start: 7, end: 12, t0: 300, t1: 500 }];
    assert_eq!(highlight_at(Some(&t), 0), Highlight::Word { start: 0, end: 5 });
    assert_eq!(highlight_at(Some(&t), 250), Highlight::Word { start: 0, end: 5 }, "gap holds last word");
    assert_eq!(highlight_at(Some(&t), 300), Highlight::Word { start: 7, end: 12 });
    assert_eq!(highlight_at(Some(&t), 9999), Highlight::Word { start: 7, end: 12 });
    assert_eq!(highlight_at(None, 10), Highlight::Sentence);
    assert_eq!(highlight_at(Some(&[]), 10), Highlight::Sentence);
    assert_eq!(system_range("héllo there", 0, 6), Highlight::Word { start: 0, end: 6 });
    assert_eq!(system_range("héllo there", 0, 2), Highlight::Sentence, "mid-char");
    assert_eq!(system_range("hi", 1, 9), Highlight::Sentence);
}

#[test]
fn download_gate_and_fallback() {
    assert!(may_download(true).is_err());
    assert!(may_download(false).is_ok());
    assert_eq!(effective_voice("tang:af_heart", false), None, "uninstalled Tang falls back to System");
    assert_eq!(effective_voice("tang:af_heart", true), Some("tang:af_heart"));
    assert_eq!(effective_voice("com.google.tts:en-us", false), Some("com.google.tts:en-us"));
}

#[test]
fn clear_the_gang_and_start_over_clear_places() {
    let tmp = tempfile::tempdir().unwrap();
    let mut st = tang_feed::store::Store::open(&tmp.path().join("f.db")).unwrap();
    save_resume(&st, "a", Some(Resume { hash: 1, index: 3 })).unwrap();
    st.set_kv("keep", "1").unwrap();
    st.clear_articles().unwrap();
    assert_eq!(load_resume(&st, "a"), None);
    assert_eq!(st.kv("keep").unwrap().as_deref(), Some("1"), "prefs kept");
    save_resume(&st, "a", Some(Resume { hash: 1, index: 3 })).unwrap();
    st.start_over().unwrap();
    assert_eq!(load_resume(&st, "a"), None);
}

// ---- download state machine, fake transport

struct Fake { files: Vec<(&'static str, Vec<u8>)>, fail_on: Option<&'static str>, cancel_after: Option<(&'static AtomicBool, usize)> }
struct Slow<'a> { data: &'a [u8], pos: usize, cancel: Option<(&'static AtomicBool, usize)> }
impl Read for Slow<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if let Some((c, at)) = self.cancel { if self.pos >= at { c.store(true, Ordering::Relaxed) } }
        let n = buf.len().min(7).min(self.data.len() - self.pos);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}
impl Transport for Fake {
    fn open(&self, url: &str, _limit: u64) -> Result<Box<dyn Read + '_>, String> {
        let name = url.rsplit('/').next().unwrap();
        if self.fail_on == Some(name) { return Err("connection reset".into()) }
        let d = &self.files.iter().find(|f| f.0 == name).ok_or("404")?.1;
        Ok(Box::new(Slow { data: d, pos: 0, cancel: self.cancel_after }))
    }
}
fn sha(b: &[u8]) -> String { use sha2::Digest; sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }
fn leak(s: String) -> &'static str { Box::leak(s.into_boxed_str()) }
fn spec(name: &'static str, b: &[u8]) -> ModelFile { ModelFile { name, sha256: leak(sha(b)), bytes: b.len() as u64 } }
fn ls(d: &std::path::Path) -> Vec<String> { let mut v: Vec<_> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect(); v.sort(); v }

#[test]
fn download_succeeds_resumes_and_skips() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = (b"voice model bytes".to_vec(), b"lexicon".repeat(50));
    let specs = [spec("model.onnx", &a), spec("lexicon.tsv", &b)];
    let t = Fake { files: vec![("model.onnx", a.clone()), ("lexicon.tsv", b.clone())], fail_on: Some("lexicon.tsv"), cancel_after: None };
    let no = AtomicBool::new(false);
    assert!(fetch_files_with(&t, "https://x/", tmp.path(), &specs, &|_, _| {}, &no).is_err());
    assert_eq!(ls(tmp.path()), ["model.onnx"], "verified file kept, failed .part removed");
    let t = Fake { fail_on: Some("model.onnx"), ..t };
    let seen = std::cell::RefCell::new(vec![]);
    fetch_files_with(&t, "https://x/", tmp.path(), &specs, &|d, n| seen.borrow_mut().push((d, n)), &no).unwrap();
    assert_eq!(ls(tmp.path()), ["lexicon.tsv", "model.onnx"], "present file skipped (its fetch would fail)");
    let s = seen.borrow();
    assert_eq!(*s.last().unwrap(), (specs[0].bytes + specs[1].bytes, specs[0].bytes + specs[1].bytes));
    assert!(s.windows(2).all(|w| w[0].0 <= w[1].0), "progress only grows on success");
}

#[test]
fn download_bad_checksum_never_lands() {
    let tmp = tempfile::tempdir().unwrap();
    let good = spec("model.onnx", b"the real bytes");
    let t = Fake { files: vec![("model.onnx", b"tampered bytes".to_vec())], fail_on: None, cancel_after: None };
    let e = fetch_files_with(&t, "https://x/", tmp.path(), &[good], &|_, _| {}, &AtomicBool::new(false)).unwrap_err();
    assert!(e.contains("checksum"), "{e}");
    assert!(ls(tmp.path()).is_empty(), "no file, no .part");
}

#[test]
fn download_cancel_removes_part() {
    static C: AtomicBool = AtomicBool::new(false);
    let tmp = tempfile::tempdir().unwrap();
    let data = vec![9u8; 500];
    let t = Fake { files: vec![("model.onnx", data.clone())], fail_on: None, cancel_after: Some((&C, 100)) };
    let e = fetch_files_with(&t, "https://x/", tmp.path(), &[spec("model.onnx", &data)], &|_, _| {}, &C).unwrap_err();
    assert_eq!(e, "cancelled");
    assert!(ls(tmp.path()).is_empty());
}

#[test]
fn delete_voice_frees_space() {
    let tmp = tempfile::tempdir().unwrap();
    let d = voice_dir(tmp.path());
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("kokoro.onnx"), b"x").unwrap();
    voice_remove(tmp.path()).unwrap();
    assert!(!d.exists());
    assert!(!voice_installed(tmp.path()));
}
