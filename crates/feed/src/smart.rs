//! Smart topics (Phase 7.5): all-MiniLM-L6-v2 sentence vectors for "More like this" and
//! topic grouping. Opt-in: the model (and, on Android, ONNX Runtime) is downloaded once from
//! the project's release page and checked against pinned SHA-256s; vectors stay in the local
//! store; the embedding pass runs only from the charging job. Off = model dir + vectors deleted.
//!
//! The runtime sits behind [`Embedder`] (ort today, `smart_ort`; mummu later, see ROADMAP).
use crate::store::{Entry, Store};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const DIM: usize = 384;
pub const MAX_TOKENS: usize = 128;
pub const BATCH: usize = 16;
/// Articles per job pass at most: the 2000 the feed page loads take ~18 s on the 10a (500 in 4.6 s);
/// older items catch up over later charges.
pub const PASS_LIMIT: usize = 2000;

pub const RELEASE: &str = "https://github.com/physics515/tang-models/releases/download/smart-topics-v1/";

pub struct ModelFile { pub name: &'static str, pub sha256: &'static str, pub bytes: u64 }

const TOKENIZER: ModelFile = ModelFile { name: "tokenizer.json", sha256: "be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037", bytes: 466_247 };

/// What one install downloads on this platform.
#[cfg(target_os = "android")]
pub const FILES: &[ModelFile] = &[
    ModelFile { name: "model_qint8_arm64.onnx", sha256: "4278337fd0ff3c68bfb6291042cad8ab363e1d9fbc43dcb499fe91c871902474", bytes: 23_026_053 },
    TOKENIZER,
    // ONNX Runtime itself ships in the APK (scripts/run.sh): no executable
    // code is downloaded at runtime (F-Droid rule; user decision 2026-11-30).
];
#[cfg(not(target_os = "android"))]
pub const FILES: &[ModelFile] = &[
    ModelFile { name: "model_quint8_avx2.onnx", sha256: "b941bf19f1f1283680f449fa6a7336bb5600bdcd5f84d10ddc5cd72218a0fd21", bytes: 23_046_789 },
    TOKENIZER,
];
pub fn model_file() -> &'static str { FILES[0].name }

pub fn dir(feed_dir: &Path) -> PathBuf { feed_dir.join("model") }

pub fn download_bytes() -> u64 { FILES.iter().map(|f| f.bytes).sum() }

/// Every file present (a `.part` never counts; hashes were checked when it was renamed into place).
pub fn installed(feed_dir: &Path) -> bool {
    let d = dir(feed_dir);
    FILES.iter().all(|f| std::fs::metadata(d.join(f.name)).map(|m| m.len() == f.bytes).unwrap_or(false))
}

/// Deletes the model and every stored vector (turning smart topics off).
pub fn remove(feed_dir: &Path, store: &Store) -> Result<(), String> {
    let d = dir(feed_dir);
    if d.exists() { std::fs::remove_dir_all(&d).map_err(|e| e.to_string())? }
    store.clear_vectors().map_err(|e| e.to_string())
}

/// Downloads the missing files over HTTPS from [`RELEASE`] only, verifying SHA-256.
/// `progress(done, total)`; `cancel` stops between chunks (the `.part` is removed).
pub fn download(feed_dir: &Path, progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    download_from(RELEASE, feed_dir, progress, cancel)
}

pub fn download_from(base: &str, feed_dir: &Path, progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    fetch_files(base, &dir(feed_dir), FILES, progress, cancel)
}

/// Pinned-file fetch shared by Smart topics and the Tang voice (read-aloud): HTTPS from `base`
/// only, each file SHA-256 checked before it is renamed into `d`; files already present at
/// the right size are skipped; `cancel` stops between chunks and the `.part` is removed.
pub fn fetch_files(base: &str, d: &Path, files: &[ModelFile], progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    fetch_files_with(&Https::new(base), base, d, files, progress, cancel)
}

/// Where downloaded bytes come from: HTTPS in the app, a fake in tests.
pub trait Transport {
    /// A reader over the body at `url`, allowed to read at most `limit` bytes.
    fn open(&self, url: &str, limit: u64) -> Result<Box<dyn Read + '_>, String>;
}

/// The real transport: rustls with Tang's root certs, HTTPS only when `base` is HTTPS.
pub struct Https { agent: ureq::Agent }
impl Https {
    pub fn new(base: &str) -> Self {
        use ureq::tls::TlsConfig;
        let agent = ureq::Agent::config_builder()
            .https_only(base.starts_with("https://"))
            .user_agent(crate::fetch::USER_AGENT)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_body(None)
            .tls_config(TlsConfig::builder().root_certs(crate::fetch::root_certs()).build())
            .build().new_agent();
        Https { agent }
    }
}
impl Transport for Https {
    fn open(&self, url: &str, limit: u64) -> Result<Box<dyn Read + '_>, String> {
        let resp = self.agent.get(url).call().map_err(|e| e.to_string())?;
        Ok(Box::new(resp.into_body().into_with_config().limit(limit).reader()))
    }
}

/// `fetch_files` over any transport: the download state machine. Per file: skip when present
/// at the right size; else stream into `name.part` while hashing, check cancel between reads,
/// compare SHA-256, then rename into place. Any failure (cancel, short read, bad checksum)
/// removes the `.part` and leaves earlier, verified files in place so a retry resumes there.
pub fn fetch_files_with(t: &dyn Transport, base: &str, d: &Path, files: &[ModelFile], progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    let total: u64 = files.iter().map(|f| f.bytes).sum();
    let mut done = 0u64;
    for f in files {
        let dst = d.join(f.name);
        if let Ok(m) = std::fs::metadata(&dst) { if m.len() == f.bytes { done += m.len(); progress(done, total); continue } }
        let part = d.join(format!("{}.part", f.name));
        let start = done;
        let res = (|| -> Result<(), String> {
            if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()) }
            let mut r = t.open(&format!("{base}{}", f.name), f.bytes.max(1) + 1024 * 1024).map_err(|e| format!("{}: {e}", f.name))?;
            let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
            let mut h = Sha256::new();
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()) }
                let n = r.read(&mut buf).map_err(|e| format!("{}: {e}", f.name))?;
                if n == 0 { break }
                h.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                done += n as u64;
                progress(done, total);
            }
            out.sync_all().map_err(|e| e.to_string())?;
            let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
            if got != f.sha256 { return Err(format!("{} failed its checksum", f.name)) }
            std::fs::rename(&part, &dst).map_err(|e| e.to_string())
        })();
        if res.is_err() { let _ = std::fs::remove_file(&part); progress(start, total); }
        res?;
    }
    Ok(())
}

// ---------------------------------------------------------------- tokenizer

/// BERT uncased WordPiece, as all-MiniLM-L6-v2's tokenizer.json describes it
/// (BertNormalizer: clean text, CJK spacing, lowercase + strip accents; BertPreTokenizer; `##`).
pub struct WordPiece { vocab: HashMap<String, i64>, unk: i64, cls: i64, sep: i64 }

impl WordPiece {
    pub fn from_tokenizer_json(src: &str) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(src).map_err(|e| e.to_string())?;
        let m = v["model"]["vocab"].as_object().ok_or("tokenizer.json has no model.vocab")?;
        let vocab: HashMap<String, i64> = m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_i64()?))).collect();
        let id = |t: &str| vocab.get(t).copied().ok_or(format!("vocab lacks {t}"));
        Ok(Self { unk: id("[UNK]")?, cls: id("[CLS]")?, sep: id("[SEP]")?, vocab })
    }

    /// `[CLS] … [SEP]`, at most [`MAX_TOKENS`].
    pub fn encode(&self, text: &str) -> Vec<i64> {
        let mut ids = vec![self.cls];
        'w: for w in pre_tokenize(&normalize(text)) {
            for id in self.word(&w) {
                if ids.len() == MAX_TOKENS - 1 { break 'w }
                ids.push(id);
            }
        }
        ids.push(self.sep);
        ids
    }

    fn word(&self, w: &str) -> Vec<i64> {
        let chars: Vec<char> = w.chars().collect();
        if chars.len() > 100 { return vec![self.unk] }
        let mut out = vec![];
        let mut start = 0;
        while start < chars.len() {
            let mut end = chars.len();
            let mut hit = None;
            while start < end {
                let s: String = chars[start..end].iter().collect();
                let s = if start > 0 { format!("##{s}") } else { s };
                if let Some(&id) = self.vocab.get(&s) { hit = Some(id); break }
                end -= 1;
            }
            match hit { Some(id) => { out.push(id); start = end } None => return vec![self.unk] }
        }
        out
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x20000..=0x2A6DF | 0x2A700..=0x2B73F | 0x2B740..=0x2B81F | 0x2B820..=0x2CEAF | 0xF900..=0xFAFF | 0x2F800..=0x2FA1F)
}

/// BERT's `_is_punctuation`: ASCII non-alphanumeric printables, plus Unicode P* (the common blocks).
fn is_punct(c: char) -> bool {
    let u = c as u32;
    matches!(u, 33..=47 | 58..=64 | 91..=96 | 123..=126)
        || matches!(u, 0xA1 | 0xA7 | 0xAB | 0xB6 | 0xB7 | 0xBB | 0xBF | 0x37E | 0x387 | 0x55A..=0x55F | 0x589 | 0x58A | 0x5BE | 0x5C0 | 0x5C3 | 0x5C6 | 0x5F3 | 0x5F4
            | 0x609 | 0x60A | 0x60C | 0x60D | 0x61B | 0x61E | 0x61F | 0x66A..=0x66D | 0x6D4 | 0x964 | 0x965 | 0x970 | 0xE4F | 0xE5A | 0xE5B
            | 0x2010..=0x2027 | 0x2030..=0x2043 | 0x2045..=0x2051 | 0x2053..=0x205E | 0x207D | 0x207E | 0x208D | 0x208E
            | 0x2308..=0x230B | 0x2329 | 0x232A | 0x2768..=0x2775 | 0x27C5 | 0x27C6 | 0x27E6..=0x27EF | 0x2983..=0x2998 | 0x29D8..=0x29DB | 0x29FC | 0x29FD
            | 0x2CF9..=0x2CFC | 0x2CFE | 0x2CFF | 0x2E00..=0x2E2E | 0x2E30..=0x2E4F | 0x3001..=0x3003 | 0x3008..=0x3011 | 0x3014..=0x301F | 0x3030 | 0x303D | 0x30A0 | 0x30FB
            | 0xFE10..=0xFE19 | 0xFE30..=0xFE52 | 0xFE54..=0xFE61 | 0xFE63 | 0xFE68 | 0xFE6A | 0xFE6B
            | 0xFF01..=0xFF03 | 0xFF05..=0xFF0A | 0xFF0C..=0xFF0F | 0xFF1A | 0xFF1B | 0xFF1F | 0xFF20 | 0xFF3B..=0xFF3D | 0xFF3F | 0xFF5B | 0xFF5D | 0xFF5F..=0xFF65)
}

fn normalize(s: &str) -> String {
    use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
    let mut t = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '\0' || c == '\u{fffd}' { continue }
        if c.is_whitespace() { t.push(' '); continue }
        if c.is_control() { continue }
        // format chars (Cf) are dropped by BERT's clean_text too
        // format (Cf) and private-use (Co) chars are "control" to BERT's clean_text too
        if matches!(c as u32, 0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB
            | 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD | 0xE0001 | 0xE0020..=0xE007F) { continue }
        if is_cjk(c) { t.push(' '); t.push(c); t.push(' '); } else { t.push(c) }
    }
    t.to_lowercase().nfd().filter(|c| !is_combining_mark(*c)).collect()
}

fn pre_tokenize(s: &str) -> Vec<String> {
    let mut out = vec![];
    for w in s.split_whitespace() {
        let mut cur = String::new();
        for c in w.chars() {
            if is_punct(c) { if !cur.is_empty() { out.push(std::mem::take(&mut cur)) } out.push(c.to_string()) } else { cur.push(c) }
        }
        if !cur.is_empty() { out.push(cur) }
    }
    out
}

/// What gets embedded: title + plain-text summary.
pub fn text_of(e: &Entry) -> String {
    let mut s = e.item.title.clone();
    if let Some(sum) = &e.item.summary {
        let mut plain = String::new();
        let mut tag = false;
        for c in sum.chars() { match c { '<' => tag = true, '>' => { tag = false; plain.push(' ') } _ if !tag => plain.push(c), _ => {} } }
        let plain = plain.replace("&amp;", "&").replace("&nbsp;", " ").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">");
        s.push_str(". ");
        s.push_str(plain.split_whitespace().collect::<Vec<_>>().join(" ").as_str());
    }
    s
}

/// Batched (ids, mask, type_ids) padded to the longest, plus (batch, seq).
pub fn batch(tok: &WordPiece, texts: &[String]) -> (Vec<i64>, Vec<i64>, Vec<i64>, usize, usize) {
    let enc: Vec<Vec<i64>> = texts.iter().map(|t| tok.encode(t)).collect();
    let seq = enc.iter().map(Vec::len).max().unwrap_or(2);
    let (mut ids, mut mask) = (Vec::with_capacity(enc.len() * seq), Vec::with_capacity(enc.len() * seq));
    for e in &enc {
        ids.extend(e); ids.extend(std::iter::repeat(0).take(seq - e.len()));
        mask.extend(std::iter::repeat(1).take(e.len())); mask.extend(std::iter::repeat(0).take(seq - e.len()));
    }
    let types = vec![0; ids.len()];
    (ids, mask, types, enc.len(), seq)
}

/// Mean-pool over real tokens, then L2-normalise. `hidden` is [b, seq, DIM].
pub fn pool(hidden: &[f32], mask: &[i64], b: usize, seq: usize) -> Vec<Vec<f32>> {
    (0..b).map(|i| {
        let mut v = vec![0f32; DIM];
        for s in 0..seq { if mask[i * seq + s] == 1 { let h = &hidden[(i * seq + s) * DIM..][..DIM]; for d in 0..DIM { v[d] += h[d] } } }
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
        v.iter_mut().for_each(|x| *x /= n);
        v
    }).collect()
}

// ---------------------------------------------------------------- pass

pub trait Embedder {
    /// One unit vector of [`DIM`] per text.
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pass { pub embedded: usize, pub left: usize, pub time: Duration }

/// Embeds articles that have no vector yet, newest first, up to `limit`, stopping after `budget`.
pub fn embed_pending(store: &mut Store, emb: &mut dyn Embedder, limit: usize, budget: Duration) -> Result<Pass, String> {
    let t0 = Instant::now();
    let todo = store.missing_vectors(limit).map_err(|e| e.to_string())?;
    let mut embedded = 0;
    for chunk in todo.chunks(BATCH) {
        if t0.elapsed() > budget { break }
        let texts: Vec<String> = chunk.iter().map(text_of).collect();
        let v = emb.embed(&texts)?;
        let rows: Vec<_> = chunk.iter().zip(v).map(|(e, v)| (e.item.feed_url.clone(), e.item.key.clone(), v)).collect();
        store.put_vectors(&rows).map_err(|e| e.to_string())?;
        embedded += chunk.len();
    }
    let left = store.missing_vectors(usize::MAX >> 1).map(|v| v.len()).unwrap_or(0);
    Ok(Pass { embedded, left, time: t0.elapsed() })
}

// ---------------------------------------------------------------- using vectors

pub type Key = (String, String);
pub fn key(e: &Entry) -> Key { (e.item.feed_url.clone(), e.item.key.clone()) }

fn dot(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| x * y).sum() }

/// "More like this": the `n` nearest articles to `target` by cosine, ≥ `min` similarity.
pub fn similar<'a>(target: &Key, entries: &'a [Entry], vecs: &HashMap<Key, Vec<f32>>, n: usize, min: f32) -> Vec<(&'a Entry, f32)> {
    let Some(t) = vecs.get(target) else { return vec![] };
    let mut v: Vec<(&Entry, f32)> = entries.iter()
        .filter(|e| &key(e) != target)
        .filter_map(|e| vecs.get(&key(e)).map(|x| (e, dot(t, x))))
        .filter(|(e, s)| *s >= min && e.item.title != entries.iter().find(|x| &key(x) == target).map_or("", |x| x.item.title.as_str()))
        .collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.item.key.cmp(&b.0.item.key)));
    v.truncate(n);
    v
}

#[derive(Debug, Clone, PartialEq)]
pub struct Topic { pub label: String, pub keys: Vec<Key> }

/// "Topics found in your library": spherical k-means over the vectors (deterministic
/// farthest-point seeding), clusters under 3 articles dropped, each labelled by its most
/// distinctive title word (TF-IDF against the whole library). Largest first.
pub fn topics(entries: &[Entry], vecs: &HashMap<Key, Vec<f32>>) -> Vec<Topic> {
    let items: Vec<(&Entry, &Vec<f32>)> = entries.iter().filter_map(|e| vecs.get(&key(e)).map(|v| (e, v))).collect();
    let n = items.len();
    if n < 6 { return vec![] }
    let k = ((n as f64 / 2.0).sqrt().round() as usize).clamp(2, 12);
    // seeding: first item, then repeatedly the item least similar to every chosen centre
    let mut cent: Vec<Vec<f32>> = vec![items[0].1.clone()];
    while cent.len() < k {
        let far = (0..n).min_by(|&a, &b| {
            let sa = cent.iter().map(|c| dot(c, items[a].1)).fold(f32::MIN, f32::max);
            let sb = cent.iter().map(|c| dot(c, items[b].1)).fold(f32::MIN, f32::max);
            sa.partial_cmp(&sb).unwrap()
        }).unwrap();
        cent.push(items[far].1.clone());
    }
    let mut asg = vec![0usize; n];
    for _ in 0..20 {
        let mut moved = false;
        for (i, (_, v)) in items.iter().enumerate() {
            let best = (0..k).max_by(|&a, &b| dot(&cent[a], v).partial_cmp(&dot(&cent[b], v)).unwrap().then(b.cmp(&a))).unwrap();
            if asg[i] != best { asg[i] = best; moved = true }
        }
        for (c, centre) in cent.iter_mut().enumerate() {
            let mut s = vec![0f32; DIM];
            let mut any = false;
            for (i, (_, v)) in items.iter().enumerate() { if asg[i] == c { any = true; for d in 0..DIM { s[d] += v[d] } } }
            if any { let nn = s.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12); *centre = s.into_iter().map(|x| x / nn).collect() }
        }
        if !moved { break }
    }
    // labels
    let docs: Vec<Vec<String>> = items.iter().map(|(e, _)| { let mut t = crate::tags::tokens(&e.item.title); t.sort(); t.dedup(); t }).collect();
    let mut df: HashMap<&str, usize> = HashMap::new();
    for d in &docs { for t in d { *df.entry(t).or_default() += 1 } }
    let mut out: Vec<Topic> = vec![];
    for c in 0..k {
        let members: Vec<usize> = (0..n).filter(|&i| asg[i] == c).collect();
        if members.len() < 3 { continue }
        let mut tf: HashMap<&str, usize> = HashMap::new();
        for &i in &members { for t in &docs[i] { *tf.entry(t).or_default() += 1 } }
        let label = tf.iter()
            .filter(|(_, &f)| f >= 2)
            .map(|(t, &f)| (*t, f as f64 / members.len() as f64 * (n as f64 / df[t] as f64).ln()))
            .filter(|(t, _)| !out.iter().any(|o| o.label == *t))
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap().then(b.0.cmp(a.0)))
            .map(|x| x.0.to_string());
        let Some(label) = label else { continue };
        out.push(Topic { label, keys: members.iter().map(|&i| key(items[i].0)).collect() });
    }
    out.sort_by(|a, b| b.keys.len().cmp(&a.keys.len()).then(a.label.cmp(&b.label)));
    out
}
