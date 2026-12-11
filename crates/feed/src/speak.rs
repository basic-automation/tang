//! Read this thang: text prep for read-aloud (docs/design/read-aloud.md §4).
//! Pure, engine-agnostic: turns a reader `Article` into a `Script` of short
//! sentence chunks, each pointing back into its block so the reader can
//! highlight it. No audio, no threads here.
use crate::reader::{Article, Block, Inline};

/// Spoken in place of a skipped code block.
pub const CODE_CUE: &str = "Code here, skip that thang.";
/// Longest chunk handed to one synthesis call (bytes).
pub const MAX_CHUNK: usize = 300;

/// Where a chunk came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Title,
    Byline,
    /// Index into `Article::blocks`.
    Block(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub source: Source,
    /// Byte range into the source's plain text (`plain_text`), for the highlight hook.
    pub start: usize,
    pub end: usize,
    /// What the engine speaks.
    pub text: String,
    /// Longer pause after (headings, title, byline).
    pub pause_after: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub chunks: Vec<Chunk>,
    /// Hash of all spoken text; a resume position is only valid for the same hash.
    pub hash: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub read_code: bool,
}
impl Default for Options {
    fn default() -> Self { Options { read_code: false } }
}

/// Plain text of a block as the reader shows it (links read as their text only).
/// The chunk of `src` containing byte `at` of its plain text (or the last one
/// starting before it): where a tap in the reader starts reading.
pub fn chunk_at(script: &Script, src: Source, at: usize) -> Option<usize> {
    let mut best = None;
    for (i, c) in script.chunks.iter().enumerate() {
        if c.source != src { continue; }
        if c.start <= at && at < c.end.max(c.start + 1) { return Some(i) }
        if c.start <= at { best = Some(i) } else if best.is_none() { best = Some(i) }
    }
    best
}

pub fn plain_text(b: &Block) -> Option<String> {
    match b {
        Block::Heading(_, t) | Block::Code(t) => Some(t.clone()),
        Block::Para(v) | Block::Quote(v) | Block::Bullet(v) => Some(
            v.iter().map(|i| match i { Inline::Text(t) => t.as_str(), Inline::Link { text, .. } => text.as_str() }).collect(),
        ),
        Block::Image { .. } | Block::Table { .. } => None,
    }
}

/// A table row as speech: each cell after its column's header ("Rank 1, Affiliate THORSwap, …").
pub fn table_row(head: &[String], row: &[String]) -> String {
    let parts: Vec<String> = row.iter().enumerate().filter(|(_, c)| !c.trim().is_empty()).map(|(k, c)| {
        match head.get(k).map(|h| h.trim()).filter(|h| !h.is_empty()) { Some(h) => format!("{h}: {c}"), None => c.clone() }
    }).collect();
    let mut t = parts.join("; ");
    if !t.ends_with(['.', '!', '?']) { t.push('.') }
    t
}

fn words(t: &str) -> usize { t.split_whitespace().count() }

fn same_text(a: &str, b: &str) -> bool {
    let n = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (a, b) = (n(a), n(b));
    // An empty title matches nothing (it's a prefix of every line).
    !a.is_empty() && !b.is_empty() && (a == b || (a.len() > 20 && (a.starts_with(&b) || b.starts_with(&a))))
}

/// A paragraph that reads like article prose: enough words, written as a sentence.
fn is_prose(b: &Block) -> bool {
    match b {
        Block::Para(_) | Block::Quote(_) => plain_text(b).is_some_and(|t| {
            let t = t.trim();
            words(t) >= 15 && ends_sentence(t, &['.', '!', '?', '"', '”', ')', ':', '…'])
        }),
        _ => false,
    }
}

/// Ends with one of `p`, ignoring a trailing footnote marker ("curious.1", "curious.[2]", "curious.¹").
fn ends_sentence(t: &str, p: &[char]) -> bool {
    let t = t.trim();
    let core = t.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '[' | ']' | '*' | '†' | '¹' | '²' | '³' | '⁴' | '⁵' | '⁶' | '⁷' | '⁸' | '⁹' | '⁰'));
    let core = if core.len() + 4 >= t.len() { core } else { t };
    core.ends_with(p) || t.ends_with(p)
}

/// Headings where the article proper is over.
const END_HEADINGS: &[&str] = &[
    "references", "bibliography", "related", "related articles", "related posts", "related stories", "read more", "more from",
    "more stories", "you may also like", "you might also like", "recommended", "comments", "leave a comment", "leave a reply",
    "about the author", "about the authors", "share", "share this", "share this article", "subscribe", "newsletter",
    "footnotes", "notes", "tags", "popular", "trending", "submission history", "cite as", "full-text links", "access paper",
];

fn is_end_heading(t: &str) -> bool {
    let t = t.trim().trim_end_matches([':', '.']).to_lowercase();
    END_HEADINGS.iter().any(|h| t == *h || (t.starts_with(h) && t.len() < h.len() + 15))
}

/// Short leftovers inside the body: ad labels, "Read more", photo credits.
/// A line that is only a URL ("https://github.com/…"): shown, never read aloud.
fn is_bare_url(t: &str) -> bool {
    let t = t.trim();
    (t.starts_with("http://") || t.starts_with("https://")) && !t.contains(char::is_whitespace)
}

fn is_clutter(b: &Block) -> bool {
    let Some(t) = plain_text(b) else { return false };
    if is_bare_url(&t) { return true }
    let l = t.trim().to_lowercase();
    if words(&l) > 8 { return false }
    ["advertisement", "sponsored", "read more", "continue reading", "image credit", "photo credit", "image:", "photo:", "credit:", "getty images", "click here", "sign up", "subscribe"]
        .iter().any(|k| l.starts_with(k)) || l == "ad"
}

/// Block indices of the article proper: from the first real paragraph (with the heading or
/// short lead-in, lists and their "…:" intros just above it) to the first "References / Related / Comments …" heading.
/// Breadcrumbs, IDs, dates and a repeated title above the body are skipped.
pub fn main_blocks(a: &Article, title: Option<&str>) -> std::ops::Range<usize> {
    let n = a.blocks.len();
    let Some(first) = a.blocks.iter().position(is_prose) else {
        // No paragraph looks like prose (very short items): read it all but the repeated title.
        let s = a.blocks.iter().position(|b| !plain_text(b).is_some_and(|t| title.is_some_and(|ti| same_text(&t, ti)))).unwrap_or(n);
        return s..n;
    };
    // Keep a heading or a short lead-in sentence right above the first paragraph.
    let mut start = first;
    while start > 0 {
        let b = &a.blocks[start - 1];
        let t = plain_text(b).unwrap_or_default();
        let keep = match b {
            Block::Heading(..) => !title.is_some_and(|ti| same_text(&t, ti)) && !is_end_heading(&t) && !matches!(a.blocks[start], Block::Heading(..)),
            Block::Para(_) if is_bare_url(&t) => true,
            // A lead-in to a list ("Changes since the last release:") at any length.
            Block::Para(_) => (words(&t) >= 6 && ends_sentence(&t, &['.', '!', '?'])) || (words(&t) >= 1 && t.trim().ends_with(':')),
            // List items with substance (changelogs, notes); short ones are nav / breadcrumbs.
            Block::Bullet(_) => words(&t) >= 3,
            Block::Image { .. } => true,
            _ => false,
        };
        if !keep { break }
        start -= 1;
    }
    let end = (first..n).find(|&i| matches!(&a.blocks[i], Block::Heading(_, t) if is_end_heading(t))).unwrap_or(n);
    // A trailing run of short lines (link lists, tags) isn't article.
    let mut end = end;
    while end > first + 1 && matches!(&a.blocks[end - 1], Block::Bullet(_) | Block::Para(_)) && plain_text(&a.blocks[end - 1]).is_some_and(|t| words(&t) <= 4 && !t.trim().ends_with(['.', '!', '?'])) { end -= 1 }
    start..end
}

pub fn build_script(title: Option<&str>, byline: Option<&str>, a: &Article, opts: Options) -> Script {
    let mut chunks = Vec::new();
    let title = title.or(a.title.as_deref());
    if let Some(t) = title { push_text(&mut chunks, Source::Title, t, true); }
    if let Some(b) = byline.map(str::trim).filter(|b| !b.is_empty()) {
        let spoken = clean(&format!("by {b}"));
        if !spoken.is_empty() { chunks.push(Chunk { source: Source::Byline, start: 0, end: b.len(), text: spoken, pause_after: true }); }
    }
    let body = main_blocks(a, title);
    for (i, b) in a.blocks.iter().enumerate() {
        if !body.contains(&i) || is_clutter(b) { continue }
        match b {
            Block::Image { .. } => {}
            Block::Table { head, rows } => for r in rows {
                let spoken = clean(&table_row(head, r));
                if !spoken.is_empty() { chunks.push(Chunk { source: Source::Block(i), start: 0, end: 0, text: spoken, pause_after: false }) }
            },
            Block::Code(t) if !opts.read_code => {
                // One cue per run of code blocks.
                if !matches!(chunks.last(), Some(Chunk { text, .. }) if text == CODE_CUE) {
                    chunks.push(Chunk { source: Source::Block(i), start: 0, end: t.len(), text: CODE_CUE.into(), pause_after: false });
                }
            }
            Block::Heading(_, t) => push_text(&mut chunks, Source::Block(i), t, true),
            _ => if let Some(t) = plain_text(b) { push_text(&mut chunks, Source::Block(i), &t, false) },
        }
    }
    let hash = chunks.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
        c.text.bytes().chain(std::iter::once(0)).fold(h, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
    });
    Script { chunks, hash }
}

fn push_text(out: &mut Vec<Chunk>, source: Source, text: &str, pause: bool) {
    let parts = split_sentences(text);
    let n = parts.len();
    for (k, (s, e)) in parts.into_iter().enumerate() {
        let spoken = clean(&text[s..e]);
        if spoken.is_empty() { continue; }
        out.push(Chunk { source, start: s, end: e, text: spoken, pause_after: pause && k + 1 == n });
    }
}

/// Collapse whitespace, drop footnote markers like `[3]` and emoji, read TeX math as words.
pub fn clean(s: &str) -> String {
    let s = &crate::numspeak::speak_numbers(&unbracket(&crate::mathspeak::speak_math(s)));
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut space = false;
    while let Some(c) = chars.next() {
        if c == '[' {
            let rest: String = chars.clone().take(5).collect();
            if let Some(close) = rest.find(']') {
                if close > 0 && rest[..close].chars().all(|d| d.is_ascii_digit()) {
                    for _ in 0..=rest[..close].chars().count() { chars.next(); }
                    continue;
                }
            }
        }
        if is_emoji(c) { continue; }
        if c.is_whitespace() { space = !out.is_empty(); continue; }
        if space { out.push(' '); space = false; }
        out.push(c);
    }
    out
}

use crate::reader::is_emoji;

/// Labels in square brackets ("[Abstract]", "[ANN]", "[Updated]") are spoken as the word
/// with a pause, never as "left bracket"; "Abstract:Large" gets its missing space.
/// Footnote numbers like [3] are left for `clean` to drop.
pub fn unbracket(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find(']') {
            // Only a bracket that opens a word (not array[i]) and holds words, not [3] / [12, 13].
            Some(e) if e > 0 && e <= 40 && !out.ends_with(|c: char| c.is_alphanumeric()) && after[..e].starts_with(char::is_alphabetic) => {
                let label = after[..e].trim();
                let tail = &after[e + 1..];
                out.push_str(label);
                // A label leading into text gets a comma pause unless punctuation follows.
                if !tail.trim_start().is_empty() && !tail.trim_start().starts_with([',', '.', ':', ';', '!', '?']) { out.push(',') }
                rest = tail;
            }
            _ => { out.push('['); rest = after; }
        }
    }
    out.push_str(rest);
    // "Abstract:Large" → "Abstract: Large" (not "3:45" or URLs).
    let mut fixed = String::with_capacity(out.len() + 4);
    let cs: Vec<char> = out.chars().collect();
    for (k, &c) in cs.iter().enumerate() {
        fixed.push(c);
        if c == ':' && k > 0 && cs[k - 1].is_alphabetic() && cs.get(k + 1).is_some_and(|n| n.is_uppercase()) { fixed.push(' ') }
    }
    fixed
}

const ABBREV: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc", "e.g", "i.e", "u.s", "u.k", "inc", "ltd", "co", "no", "fig", "approx", "mt",
];

/// Split into sentence byte ranges (trimmed), each at most `MAX_CHUNK` bytes.
pub fn split_sentences(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut start = 0;
    let idx: Vec<(usize, char)> = text.char_indices().collect();
    for (k, &(i, c)) in idx.iter().enumerate() {
        let end_mark = matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？');
        // A mark already swallowed by the previous sentence's closing run
        // (`?.`, `!".`) sits before `start`: nothing to cut there.
        if !end_mark || i < start { continue; }
        let mut j = k + 1;
        // Closing quotes/brackets and repeated marks stay with the sentence.
        while j < idx.len() && matches!(idx[j].1, '"' | '\'' | '”' | '’' | ')' | ']' | '.' | '!' | '?') { j += 1; }
        let cut = if j < idx.len() { idx[j].0 } else { text.len() };
        let cjk = matches!(c, '。' | '！' | '？');
        if !cjk {
            if j >= idx.len() { continue; }
            if !idx[j].1.is_whitespace() { continue; } // 3.14, example.com
            let next = idx[j..].iter().map(|x| x.1).find(|c| !c.is_whitespace());
            match next { Some(n) if n.is_uppercase() || n.is_ascii_digit() || matches!(n, '"' | '“' | '\'' | '‘' | '(') => {} _ => continue }
            if c == '.' && is_abbrev(&text[start..i]) { continue; }
        }
        push_range(text, start, cut, &mut out);
        start = cut;
    }
    push_range(text, start, b.len(), &mut out);
    out
}

fn is_abbrev(before: &str) -> bool {
    let w = before.rsplit(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("");
    let w = w.to_lowercase();
    ABBREV.contains(&w.as_str()) || (w.chars().count() == 1 && w.chars().all(char::is_alphabetic))
}

fn push_range(text: &str, s: usize, e: usize, out: &mut Vec<(usize, usize)>) {
    let seg = &text[s..e];
    let lead = seg.len() - seg.trim_start().len();
    let (s, e) = (s + lead, s + seg.trim_end().len());
    if s >= e { return; }
    let (mut s, e) = (s, e);
    while e - s > MAX_CHUNK {
        let window = &text[s..floor_char(text, s + MAX_CHUNK)];
        let cut = [';', ',', ' '].iter().find_map(|d| window.rfind(*d).filter(|&p| p > MAX_CHUNK / 3)).map(|p| p + 1).unwrap_or(window.len());
        let piece = text[s..s + cut].trim_end();
        if !piece.is_empty() { out.push((s, s + piece.len())); }
        s += cut;
        s += text[s..e].len() - text[s..e].trim_start().len();
    }
    if s < e { out.push((s, e)); }
}

fn floor_char(t: &str, mut i: usize) -> usize {
    while !t.is_char_boundary(i) { i -= 1; }
    i
}

/// Saved place in one article.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resume { pub hash: u64, pub index: usize }

/// Chunk to start from: the saved one if the article text is unchanged, else the top.
pub fn resume_index(script: &Script, saved: Option<Resume>) -> usize {
    match saved {
        Some(r) if r.hash == script.hash && r.index < script.chunks.len() => r.index,
        _ => 0,
    }
}

// ---------------------------------------------------------------- resume store

const RESUME_KEY: &str = "speak_resume";
/// Saved places kept at most (oldest dropped first).
pub const RESUME_CAP: usize = 200;

/// Per-article saved places, kv `speak_resume` as JSON `[[key, hash, index], ...]`, newest last.
pub fn load_resume(store: &crate::store::Store, key: &str) -> Option<Resume> {
    resume_list(store).into_iter().rev().find(|(k, _, _)| k == key).map(|(_, hash, index)| Resume { hash, index })
}

/// Save (or with `None`, clear: the article finished) one article's place.
pub fn save_resume(store: &crate::store::Store, key: &str, r: Option<Resume>) -> rusqlite::Result<()> {
    let mut v = resume_list(store);
    v.retain(|(k, _, _)| k != key);
    if let Some(r) = r { v.push((key.to_string(), r.hash, r.index)); }
    let drop = v.len().saturating_sub(RESUME_CAP);
    v.drain(..drop);
    store.set_kv(RESUME_KEY, &serde_json::to_string(&v).unwrap())
}

fn resume_list(store: &crate::store::Store) -> Vec<(String, u64, usize)> {
    store.kv(RESUME_KEY).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

// ---------------------------------------------------------------- player

/// Speed steps the mini player cycles through.
pub const RATES: &[f32] = &[0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

pub fn next_rate(r: f32) -> f32 {
    RATES.iter().copied().find(|&x| x > r + 0.01).unwrap_or(RATES[0])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State { Idle, Playing, Paused, Done }

/// What the engine should do after a player transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    /// (Re)start the engine at this chunk (it queues everything after it too).
    PlayFrom(usize),
    Pause,
    Resume,
    Stop,
    None,
}

/// Engine-agnostic read-aloud queue: owns the chunk index, so highlight, skip and resume
/// live in one tested place. The engine (Java `ReadAloud`) only reports which chunk it is on.
#[derive(Debug, Clone)]
pub struct Player {
    pub len: usize,
    pub index: usize,
    pub state: State,
    /// Skipped while paused: the engine still holds the old chunk, so play restarts here.
    pub seek: bool,
}

impl Player {
    pub fn new(len: usize, from: usize) -> Self { Player { len, index: from.min(len.saturating_sub(1)), state: State::Idle, seek: false } }
    pub fn play(&mut self) -> Cmd {
        match self.state {
            _ if self.len == 0 => Cmd::None,
            State::Paused if self.seek => { self.seek = false; self.state = State::Playing; Cmd::PlayFrom(self.index) }
            State::Paused => { self.state = State::Playing; Cmd::Resume }
            State::Playing => Cmd::None,
            State::Done => { self.index = 0; self.state = State::Playing; Cmd::PlayFrom(0) }
            State::Idle => { self.state = State::Playing; Cmd::PlayFrom(self.index) }
        }
    }
    pub fn pause(&mut self) -> Cmd {
        if self.state == State::Playing { self.state = State::Paused; Cmd::Pause } else { Cmd::None }
    }
    pub fn toggle(&mut self) -> Cmd { if self.state == State::Playing { self.pause() } else { self.play() } }
    /// ±n chunks, clamped; keeps paused players paused (and the player on screen: Idle would
    /// hide it), restarting from the new chunk on play.
    pub fn skip(&mut self, by: isize) -> Cmd {
        if self.len == 0 { return Cmd::None }
        let to = (self.index as isize + by).clamp(0, self.len as isize - 1) as usize;
        if to == self.index && self.state != State::Done { return Cmd::None }
        self.index = to;
        match self.state {
            State::Playing => Cmd::PlayFrom(to),
            State::Paused => { self.seek = true; Cmd::None }
            State::Idle => Cmd::None,
            State::Done => { self.state = State::Playing; Cmd::PlayFrom(to) }
        }
    }
    /// Tapped a sentence in the reader: read from chunk `to` now, whatever the state.
    pub fn jump(&mut self, to: usize) -> Cmd {
        if self.len == 0 { return Cmd::None }
        self.index = to.min(self.len - 1);
        self.seek = false;
        self.state = State::Playing;
        Cmd::PlayFrom(self.index)
    }
    /// Speed changed mid-read: replay the current chunk at the new rate.
    pub fn rate_changed(&mut self) -> Cmd { if self.state == State::Playing { Cmd::PlayFrom(self.index) } else { Cmd::None } }
    /// Engine report: now speaking `i`.
    pub fn on_chunk(&mut self, i: usize) { if i < self.len { self.index = i } }
    /// Engine report: the queue ran out.
    pub fn on_done(&mut self) { self.state = State::Done }
    pub fn stop(&mut self) -> Cmd { self.state = State::Idle; self.seek = false; Cmd::Stop }
    /// Place to save: `None` once finished.
    pub fn resume(&self, hash: u64) -> Option<Resume> {
        (self.state != State::Done && self.index > 0).then_some(Resume { hash, index: self.index })
    }
}

// ---------------------------------------------------------------- Tang voice download

/// Pinned release for the neural voice: Kokoro-82M int8 on Tang's own ONNX Runtime, misaki
/// lexicon + g2p_en fallback (no espeak, no GPL). Licences in NOTICE.txt.
pub const VOICE_RELEASE: &str = "https://github.com/physics515/tang-models/releases/download/read-aloud-v1/";

pub const VOICE_FILES: &[crate::smart::ModelFile] = &[
    crate::smart::ModelFile { name: "af_alloy.f32", sha256: "c4a6b876047fd7fb472edf4ebd63cfac7c3b958a7cae7c106e8f038ca6308c45", bytes: 522240 },
    crate::smart::ModelFile { name: "af_aoede.f32", sha256: "4a004c33430762e2461eedb2013fad808ef4ab3121f5300f554476caf58d8361", bytes: 522240 },
    crate::smart::ModelFile { name: "af_bella.f32", sha256: "f69d836209b78eb8c66e75e3cda491e26ea838a3674257e9d4e5703cbaf55c8b", bytes: 522240 },
    crate::smart::ModelFile { name: "af_heart.f32", sha256: "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b", bytes: 522240 },
    crate::smart::ModelFile { name: "af_jessica.f32", sha256: "a240a5e3c15b43563d6e923bdca8ef5613a23471d9b77653694012435df23bd8", bytes: 522240 },
    crate::smart::ModelFile { name: "af_kore.f32", sha256: "9be5221b6a941c04b561959b8ff0b06e809444dcc4ab7e75a7b23606f691819e", bytes: 522240 },
    crate::smart::ModelFile { name: "af_nicole.f32", sha256: "cd2191ab31b914ed7b318416b0e4440fdf392ddad9106a060819aa600a64f59a", bytes: 522240 },
    crate::smart::ModelFile { name: "af_nova.f32", sha256: "18778272caa0d0eebaea251c35fd635f038434f9eee5e691d02a174bd328414f", bytes: 522240 },
    crate::smart::ModelFile { name: "af_river.f32", sha256: "00a2bcf82b1d86e8f19902ede58c65ccf6c0e43b44b7d74fad54e5d8933c9c30", bytes: 522240 },
    crate::smart::ModelFile { name: "af_sarah.f32", sha256: "4409fbc125afabacc615d94db5398d847006a737b0247d6892b7a9a0007a2f0a", bytes: 522240 },
    crate::smart::ModelFile { name: "af_sky.f32", sha256: "4435255c9744f3f31659e0d714ab7689bf65d9e77ec1cce060f083912614f0b9", bytes: 522240 },
    crate::smart::ModelFile { name: "am_adam.f32", sha256: "162b035ed91cfc48b6046982184c645f72edcdd1b82843347f605d7bf7b15716", bytes: 522240 },
    crate::smart::ModelFile { name: "am_echo.f32", sha256: "3968b92c3c4cd1c4416dbded36c13eaa388a90d5788d02a13e4d781f5f8cf3c3", bytes: 522240 },
    crate::smart::ModelFile { name: "am_eric.f32", sha256: "e8b5be17edd1e3636901ce7598baafe2dc8dd8ff707a0c23bf9e461add7e2832", bytes: 522240 },
    crate::smart::ModelFile { name: "am_fenrir.f32", sha256: "c27989f741f7ee34d273a39d8a595cc0837d35f5ced9a29b7cc162614616df43", bytes: 522240 },
    crate::smart::ModelFile { name: "am_liam.f32", sha256: "52403be32fd047c6a44517cb0bcd6b134f2a18baa73e70ef41651e0eab921ade", bytes: 522240 },
    crate::smart::ModelFile { name: "am_michael.f32", sha256: "1d1f21dd8da39c30705cd4c75d039d265e9bc4a2a93ed09bc9e1b1225eb95ba1", bytes: 522240 },
    crate::smart::ModelFile { name: "am_onyx.f32", sha256: "da5d135b424164916d75a68ffb4c2abce3d7d5ccc82dd1ee6cf447ce286145e6", bytes: 522240 },
    crate::smart::ModelFile { name: "am_puck.f32", sha256: "fcf73c989033e9233e0b98713eca600c8c74dcc1614b37009d5450ff4a2274a0", bytes: 522240 },
    crate::smart::ModelFile { name: "am_santa.f32", sha256: "61150cf726ab6c5ed7a99f90a304f91f5a72c00c592e89ec94e5df11c319227a", bytes: 522240 },
    crate::smart::ModelFile { name: "bf_alice.f32", sha256: "08afa6ba24da61ea5e8efa139e5aadc938d83f0a6da5a900adaf763ac1da5573", bytes: 522240 },
    crate::smart::ModelFile { name: "bf_emma.f32", sha256: "669fe0647f9dd04fcab92f1439a40eeb4c8b4ab1f82e4996fe3d918ce4a63b73", bytes: 522240 },
    crate::smart::ModelFile { name: "bf_isabella.f32", sha256: "3754352c4aaa46d17f27654ab7518d65b62ad6163a0f55a5f4330c2da2c4e94f", bytes: 522240 },
    crate::smart::ModelFile { name: "bf_lily.f32", sha256: "5e0ee32ebe64a467124976b14e69590746f1c4ce41a12b587a50c862edfea335", bytes: 522240 },
    crate::smart::ModelFile { name: "bm_daniel.f32", sha256: "6b3194bbceffb746733cbc22c8f593dd44e401a71d53895a2dca891bc595a1e8", bytes: 522240 },
    crate::smart::ModelFile { name: "bm_fable.f32", sha256: "f889083196807b4adb15e9204252165f503b8d33d3982e681c52443c49d798f1", bytes: 522240 },
    crate::smart::ModelFile { name: "bm_george.f32", sha256: "c4b235a4c1f2cd3b939fed08b899ce9385638b763f7b73a59616c4fc9bd6c9bc", bytes: 522240 },
    crate::smart::ModelFile { name: "bm_lewis.f32", sha256: "b8f671cef828c30e66fdf0b0756a76bba58f6bb3398cbbf27058642acbcedb97", bytes: 522240 },
    crate::smart::ModelFile { name: "g2p.bin", sha256: "9216fed77d19d94395f148c9a4fab3553dd0a90298fe833f38f2dc0d707c8369", bytes: 3339560 },
    crate::smart::ModelFile { name: "kokoro.onnx", sha256: "6e742170d309016e5891a994e1ce1559c702a2ccd0075e67ef7157974f6406cb", bytes: 92361271 },
    crate::smart::ModelFile { name: "lexicon.tsv", sha256: "7d33f53aed4e1d6946ab726cda27cef897bbeb17911cbf70e01b63d5b581206b", bytes: 4592212 },
    crate::smart::ModelFile { name: "NOTICE.txt", sha256: "05479a66444b6f6613765f73a2a8ba6b9ad9f1f8e612afc02b16ffe2bd9c70fc", bytes: 432 },
    crate::smart::ModelFile { name: "tokens.tsv", sha256: "14b75a949b914dab38c98a36dd13fa3e3db6ee63ec45ffce781064fda8b5011b", bytes: 687 },
];

/// `read_voice` values for Tang voices start with this; the rest is the voice name.
pub const TANG_PREFIX: &str = "tang:";
/// Default Tang voice once installed.
pub const TANG_DEFAULT: &str = "tang:af_heart";

/// Tang voices: (name, label, group). a = American, b = British; f/m = female/male.
pub fn tang_voices() -> Vec<(String, String, &'static str)> {
    VOICE_FILES.iter().filter_map(|f| f.name.strip_suffix(".f32")).map(|n| {
        let (acc, rest) = n.split_at(2);
        let group = match &acc[..1] { "a" => "American", _ => "British" };
        let who = if acc.ends_with('f') { "female" } else { "male" };
        let mut name = rest.trim_start_matches('_').to_string();
        if let Some(f) = name.get_mut(0..1) { f.make_ascii_uppercase() }
        (n.to_string(), format!("{name} · {who}"), group)
    }).collect()
}

/// Where the old fast voice (Kitten) lived; only ever deleted now.
fn legacy_kitten_dir(feed_dir: &std::path::Path) -> std::path::PathBuf { feed_dir.join("kitten") }

pub fn voice_available() -> bool { !VOICE_FILES.is_empty() }
pub fn voice_dir(feed_dir: &std::path::Path) -> std::path::PathBuf { feed_dir.join("voice") }
pub fn voice_bytes() -> u64 { VOICE_FILES.iter().map(|f| f.bytes).sum() }
pub fn voice_installed(feed_dir: &std::path::Path) -> bool {
    let d = voice_dir(feed_dir);
    voice_available() && VOICE_FILES.iter().all(|f| std::fs::metadata(d.join(f.name)).map(|m| m.len() == f.bytes).unwrap_or(false))
}
pub fn voice_download(feed_dir: &std::path::Path, progress: &dyn Fn(u64, u64), cancel: &std::sync::atomic::AtomicBool) -> Result<(), String> {
    if !voice_available() { return Err("The Tang voice isn't ready to hang yet".into()) }
    let all = voice_bytes();
    crate::smart::fetch_files(VOICE_RELEASE, &voice_dir(feed_dir), VOICE_FILES, &|d, _| progress(d, all), cancel)
}
pub fn voice_remove(feed_dir: &std::path::Path) -> Result<(), String> {
    let d = voice_dir(feed_dir);
    if d.exists() { std::fs::remove_dir_all(&d).map_err(|e| e.to_string())? }
    drop_legacy(feed_dir);
    Ok(())
}
/// Deletes the retired Kitten fast voice (~25 MB) that older installs downloaded.
pub fn drop_legacy(feed_dir: &std::path::Path) {
    let k = legacy_kitten_dir(feed_dir);
    if k.exists() { let _ = std::fs::remove_dir_all(&k); }
}

// ---------------------------------------------------------------- word timing

/// Kokoro predicts durations in frames of 600 samples at 24 kHz: 25 ms each at 1×.
pub const KOKORO_FRAME_MS: f32 = 25.0;
/// Highlight/audio drift budget (ROADMAP Phase 10).
pub const DRIFT_MS: u32 = 80;

/// One spoken word: byte range into the chunk text, start/end in ms of audio at 1×.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordTime { pub start: usize, pub end: usize, pub t0: u32, pub t1: u32 }

/// Byte ranges of the words in `text` (runs of alphanumerics plus inner ' - . ,), the same
/// split the phonemizer uses, so word i here is phoneme group i there.
pub fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut st: Option<usize> = None;
    let cs: Vec<(usize, char)> = text.char_indices().collect();
    for (k, &(i, c)) in cs.iter().enumerate() {
        let inner = matches!(c, '\'' | '’' | '-' | '.' | ',') && st.is_some() && cs.get(k + 1).is_some_and(|&(_, n)| n.is_alphanumeric());
        if c.is_alphanumeric() || inner { st.get_or_insert(i); } else if let Some(s0) = st.take() { v.push((s0, i)) }
    }
    if let Some(s0) = st { v.push((s0, text.len())) }
    v
}

/// Maps per-token durations (frames) back to word ranges. `tokens_per_word[i]` is how many
/// phoneme tokens word i produced; `durations` has one entry per token including the leading
/// and trailing pad (Kokoro's `[0, ..., 0]`) and one space token between words. Returns
/// `None` when the counts don't line up, so the caller falls back to the sentence band.
pub fn word_times(spans: &[(usize, usize)], tokens_per_word: &[usize], durations: &[f32], frame_ms: f32) -> Option<Vec<WordTime>> {
    if spans.is_empty() || spans.len() != tokens_per_word.len() || tokens_per_word.contains(&0) { return None }
    let need = 2 + tokens_per_word.iter().sum::<usize>() + spans.len() - 1;
    if durations.len() != need || durations.iter().any(|d| !d.is_finite() || *d < 0.0) { return None }
    let mut t = durations[0] * frame_ms;
    let mut k = 1;
    let mut out = Vec::with_capacity(spans.len());
    for (w, (&(a, b), &n)) in spans.iter().zip(tokens_per_word).enumerate() {
        let t0 = t;
        t += durations[k..k + n].iter().sum::<f32>() * frame_ms;
        k += n;
        out.push(WordTime { start: a, end: b, t0: t0.round() as u32, t1: t.round() as u32 });
        if w + 1 < spans.len() { t += durations[k] * frame_ms; k += 1 }
    }
    Some(out)
}

/// What to highlight inside the current chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Highlight { Word { start: usize, end: usize }, Sentence }

/// The word under `t_ms` of audio (already scaled for rate) or, with no timings for this
/// chunk, the sentence band alone. Between words the last started word stays lit.
pub fn highlight_at(times: Option<&[WordTime]>, t_ms: u32) -> Highlight {
    match times.filter(|t| !t.is_empty()) {
        None => Highlight::Sentence,
        Some(t) => {
            let i = t.partition_point(|w| w.t0 <= t_ms).saturating_sub(1);
            Highlight::Word { start: t[i].start, end: t[i].end }
        }
    }
}

/// System voice: `onRangeStart(start, end)` arrives per word; keep it only if it lands on
/// a word boundary inside the chunk, else that chunk drops to the sentence band.
pub fn system_range(text: &str, start: usize, end: usize) -> Highlight {
    if start < end && end <= text.len() && text.is_char_boundary(start) && text.is_char_boundary(end) && !text[start..end].trim().is_empty() {
        Highlight::Word { start, end }
    } else { Highlight::Sentence }
}

// ---------------------------------------------------------------- language

/// Which engine reads an article.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoicePick {
    /// The chosen Tang voice (English, American or British).
    Tang,
    /// An installed system voice for this primary language tag ("de").
    System(String),
    /// Nothing on the phone speaks it: the message to show.
    Cant(String),
}

/// Primary subtag, lowercased: "en-GB" → "en", "" → None.
pub fn primary_lang(tag: &str) -> Option<String> {
    let p = tag.trim().split(['-', '_']).next()?.to_ascii_lowercase();
    (p.len() >= 2 && p.len() <= 3 && p.chars().all(|c| c.is_ascii_alphabetic())).then_some(p)
}

/// The article's `lang` decides: English goes to the Tang voice when it's chosen and
/// installed; any language with an installed system voice goes there; otherwise say why.
/// No `lang` means the reader's language is assumed (same as the article showing at all).
pub fn pick_voice(article_lang: Option<&str>, tang: bool, system_langs: &[String]) -> VoicePick {
    let lang = article_lang.and_then(primary_lang).unwrap_or_else(|| "en".into());
    if tang && lang == "en" { return VoicePick::Tang }
    if system_langs.iter().filter_map(|l| primary_lang(l)).any(|l| l == lang) { return VoicePick::System(lang) }
    VoicePick::Cant(format!("No voice here speaks that lang ({lang}). Add one in Android's text-to-speech settings."))
}

// ---------------------------------------------------------------- download gate

/// Tang voice downloads only on an unmetered network (same rule as smart topics).
pub fn may_download(metered: bool) -> Result<(), &'static str> {
    if metered { Err("Waiting for Wi-Fi to bring the Tang voice in, no data plan pang.") } else { Ok(()) }
}

/// Which voice actually speaks: the Tang voice only when chosen and fully installed,
/// otherwise the System voice (turning Tang off, or deleting it, falls back).
pub fn effective_voice<'a>(chosen: &'a str, tang_installed: bool) -> Option<&'a str> {
    if chosen.starts_with(TANG_PREFIX) && !tang_installed { None } else { Some(chosen) }
}

#[cfg(test)]
mod main_tests {
    use super::*;
    use crate::reader::extract;

    fn spoken(html: &str, title: &str, byline: Option<&str>) -> Vec<String> {
        let a = extract("https://ex.com/a", html);
        build_script(Some(title), byline, &a, Options::default()).chunks.into_iter().map(|c| c.text).collect()
    }

    #[test]
    fn untitled_social_post() {
        // Mastodon RSS: no title, link-only lines between the sentences.
        let h = r#"<p>Auditor app version 93 released:</p><p><a href="https://github.com/x/93">https://github.com/x/93</a></p>
            <p>See the linked release notes for a summary of the improvements over the previous release.</p><p><a href="https://t/g">#GrapheneOS</a></p>"#;
        let s = spoken(h, "", None).join(" | ");
        assert!(s.contains("version 93 released") && s.contains("release notes"), "{s}");
        assert!(!s.contains("https"), "{s}");
    }

    #[test]
    fn changelog_lists_above_the_first_paragraph() {
        // A release note: list intro + bullets come before the first long paragraph.
        let h = r#"<article><p>Tags:</p><ul><li>2026120600 (Pixel 8, Pixel 9, Pixel 10, emulator)</li></ul>
            <p>Changes since the 2026120400 release:</p><ul><li>fix upstream Android 17 QPR2 bug causing a crash loop</li><li>adevtool: improve bulletin command</li></ul>
            <p>All of the Android 17 QPR2 security patches from the current bulletins are included in the release.</p></article>"#;
        let s = spoken(h, "2026120600", None).join(" | ");
        for want in ["Changes since", "crash loop", "improve bulletin command", "security patches"] { assert!(s.contains(want), "{want} missing: {s}") }
    }

    #[test]
    fn arxiv_abstract_page() {
        let h = r#"<main><h1>Computer Science > Cryptography and Security</h1><p>arXiv:2612.06368 (cs)</p><p>[Submitted on 2 Dec 2026]</p>
            <h1>Succinct Post-Quantum Proofs</h1><p>Hassan K, Chen F</p>
            <p>We present a succinct proof system for floating point inference that is secure against quantum adversaries and runs fast.</p>
            <p>Our construction is practical.</p>
            <h2>Submission history</h2><p>From: Hassan K</p><p>[v1] Tue, 2 Dec 2026</p></main>"#;
        let s = spoken(h, "Succinct Post-Quantum Proofs", Some("Hassan K, Chen F"));
        assert_eq!(s[0], "Succinct Post-Quantum Proofs");
        assert_eq!(s[1], "by Hassan K, Chen F");
        assert!(s[2].starts_with("We present"), "{s:?}");
        assert_eq!(s.last().unwrap(), "Our construction is practical.");
        assert!(!s.iter().any(|t| t.contains("arXiv:") || t.contains("Submitted") || t.contains("Computer Science")));
    }

    #[test]
    fn news_page_with_clutter() {
        let h = r#"<article><p>Home</p><p>Markets</p><p>Dec 7, 2026</p>
            <h2>A quiet rebound</h2>
            <p>A twenty percent rebound on the previous day has left Monero holding above three hundred dollars on Monday.</p>
            <p>Advertisement</p>
            <p>Traders say the move could continue into next year, though analysts remain unconvinced by it.</p>
            <h3>Related articles</h3><p>Bitcoin dips again as markets wobble across the world today.</p>
            <ul><li>Crypto</li><li>Monero</li></ul></article>"#;
        let s = spoken(h, "Monero rebounds", None);
        assert_eq!(s[1], "A quiet rebound");
        assert!(s.iter().any(|t| t.starts_with("Traders")));
        assert!(!s.iter().any(|t| t == "Advertisement" || t == "Home" || t.contains("Bitcoin") || t == "Crypto"));
    }

    #[test]
    fn bracket_labels() {
        assert_eq!(clean("[Abstract] Large models are big."), "Abstract, Large models are big.");
        assert_eq!(clean("[ANN] MMGen Wallet released"), "ANN, MMGen Wallet released");
        assert_eq!(clean("Abstract:Large models"), "Abstract: Large models");
        assert_eq!(clean("as shown [3] here at 3:45"), "as shown here at 3:45");
        assert_eq!(clean("see [12, 13] and [Updated]."), "see [12, 13] and Updated.");
    }

    #[test]
    fn short_items_still_read() {
        let s = spoken("<p>Fix the build.</p><p>Bump version.</p>", "Commit", None);
        assert_eq!(s, vec!["Commit", "Fix the build.", "Bump version."]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tap_jumps_to_the_sentence() {
        use crate::reader::{Article, Block, Inline};
        let a = Article { title: None, hero: None, byline: None, words: 0, blocks: vec![Block::Para(vec![Inline::Text("One here. Two there. Three.".into())])] };
        let s = super::build_script(None, None, &a, super::Options::default());
        let i = super::chunk_at(&s, super::Source::Block(0), 12).unwrap();
        assert!(s.chunks[i].text.starts_with("Two"));
        let mut p = super::Player::new(s.chunks.len(), 0);
        assert_eq!(p.jump(i), super::Cmd::PlayFrom(i));
        assert_eq!(p.state, super::State::Playing);
    }
    use super::*;

    fn sents(t: &str) -> Vec<&str> { split_sentences(t).into_iter().map(|(s, e)| &t[s..e]).collect() }

    #[test]
    fn mark_runs_dont_panic() {
        // Regression: a `.` swallowed by the previous `?`'s closing run used to
        // slice text[start..i] backwards (crashed read-aloud on an HN article).
        assert_eq!(sents("Really?. Yes. Wow!\". Then \"ok?\". Done."), vec!["Really?.", "Yes.", "Wow!\".", "Then \"ok?\".", "Done."]);
        for t in ["a?. B", "a!.. B", "x?\". Y", "?.", ". . .", "e.g.. Z"] { let _ = split_sentences(t); }
    }
    #[test]
    fn splits_basic() {
        assert_eq!(sents("Hello there. How are you? Fine!"), vec!["Hello there.", "How are you?", "Fine!"]);
    }
    #[test]
    fn keeps_abbrev_decimals_urls() {
        assert_eq!(sents("Dr. Smith paid 3.14 dollars at example.com today. Then left."), vec!["Dr. Smith paid 3.14 dollars at example.com today.", "Then left."]);
        assert_eq!(sents("Use e.g. Rust. Or the U.S. Army. Ok."), vec!["Use e.g. Rust.", "Or the U.S. Army.", "Ok."]);
        assert_eq!(sents("Ask J. Doe now. Yes."), vec!["Ask J. Doe now.", "Yes."]);
    }
    #[test]
    fn quotes_stay_with_sentence() {
        assert_eq!(sents("He said \"go.\" Then \"Stop!\" she said."), vec!["He said \"go.\"", "Then \"Stop!\" she said."]);
    }
    #[test]
    fn lowercase_after_period_does_not_split() {
        assert_eq!(sents("It was 5 p.m. and late."), vec!["It was 5 p.m. and late."]);
    }
    #[test]
    fn cjk_splits() {
        assert_eq!(sents("你好。世界！"), vec!["你好。", "世界！"]);
    }
    #[test]
    fn caps_long_runs() {
        let long = "word, ".repeat(120);
        let parts = split_sentences(&long);
        assert!(parts.len() > 1);
        for (s, e) in parts { assert!(e - s <= MAX_CHUNK, "{}", e - s); assert!(long.is_char_boundary(s) && long.is_char_boundary(e)); }
        let multibyte = "é".repeat(400);
        for (s, e) in split_sentences(&multibyte) { assert!(e - s <= MAX_CHUNK); }
    }
    #[test]
    fn clean_strips() {
        assert_eq!(clean("  Hi\n\tthere[3] 🎉 ok "), "Hi there ok");
        assert_eq!(clean("array[i] stays"), "array[i] stays");
    }

    fn article() -> Article {
        Article {
            title: Some("Fallback".into()),
            hero: None,
            byline: None,
            words: 0,
            blocks: vec![
                Block::Heading(2, "Intro".into()),
                Block::Para(vec![Inline::Text("Read ".into()), Inline::Link { text: "this".into(), href: "https://x.y".into() }, Inline::Text(". Then more.".into())]),
                Block::Image { src: "a.png".into(), alt: "alt".into(), w: None, h: None },
                Block::Code("fn main() {}".into()),
                Block::Code("let x = 1;".into()),
                Block::Bullet(vec![Inline::Text("Point.".into())]),
            ],
        }
    }

    #[test]
    fn script_order_and_mapping() {
        let s = build_script(Some("Big News"), Some("Ann Lee"), &article(), Options::default());
        let texts: Vec<&str> = s.chunks.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["Big News", "by Ann Lee", "Intro", "Read this.", "Then more.", CODE_CUE, "Point."]);
        assert_eq!(s.chunks[0].source, Source::Title);
        assert!(s.chunks[2].pause_after);
        let c = &s.chunks[4];
        assert_eq!(c.source, Source::Block(1));
        assert_eq!(&plain_text(&article().blocks[1]).unwrap()[c.start..c.end], "Then more.");
        assert!(!texts.iter().any(|t| t.contains("https") || t.contains("alt")));
    }
    #[test]
    fn reads_code_when_asked_and_title_fallback() {
        let s = build_script(None, None, &article(), Options { read_code: true });
        assert_eq!(s.chunks[0].text, "Fallback");
        assert!(s.chunks.iter().any(|c| c.text == "fn main() {}"));
        assert!(!s.chunks.iter().any(|c| c.text == CODE_CUE));
    }
    #[test]
    fn hash_stable_and_resume() {
        let a = build_script(Some("T"), None, &article(), Options::default());
        let b = build_script(Some("T"), None, &article(), Options::default());
        assert_eq!(a.hash, b.hash);
        assert_eq!(resume_index(&a, Some(Resume { hash: a.hash, index: 3 })), 3);
        assert_eq!(resume_index(&a, Some(Resume { hash: a.hash, index: 999 })), 0);
        let changed = build_script(Some("T2"), None, &article(), Options::default());
        assert_ne!(changed.hash, a.hash);
        assert_eq!(resume_index(&changed, Some(Resume { hash: a.hash, index: 3 })), 0);
        assert_eq!(resume_index(&a, None), 0);
    }
    #[test]
    fn player_transitions() {
        let mut p = Player::new(5, 2);
        assert_eq!(p.play(), Cmd::PlayFrom(2));
        assert_eq!(p.play(), Cmd::None);
        assert_eq!(p.skip(1), Cmd::PlayFrom(3));
        assert_eq!(p.skip(10), Cmd::PlayFrom(4));
        assert_eq!(p.skip(1), Cmd::None);
        assert_eq!(p.toggle(), Cmd::Pause);
        assert_eq!(p.toggle(), Cmd::Resume);
        assert_eq!(p.pause(), Cmd::Pause);
        // Skipping while paused stays paused (the mini player stays up) and play starts there.
        assert_eq!(p.skip(-10), Cmd::None);
        assert_eq!((p.index, p.state), (0, State::Paused));
        assert_eq!(p.play(), Cmd::PlayFrom(0));
        assert_eq!(p.pause(), Cmd::Pause);
        assert_eq!(p.toggle(), Cmd::Resume);
        p.on_chunk(3);
        assert_eq!(p.rate_changed(), Cmd::PlayFrom(3));
        assert_eq!(p.resume(7), Some(Resume { hash: 7, index: 3 }));
        p.on_done();
        assert_eq!(p.resume(7), None);
        assert_eq!(p.play(), Cmd::PlayFrom(0));
        assert_eq!(p.stop(), Cmd::Stop);
        assert_eq!(Player::new(0, 0).play(), Cmd::None);
    }
    #[test]
    fn rates_cycle() {
        assert_eq!(next_rate(1.0), 1.25);
        assert_eq!(next_rate(2.0), 2.5);
        assert_eq!(next_rate(3.0), 0.75);
        assert_eq!(next_rate(1.1), 1.25);
    }
    #[test]
    fn resume_store_roundtrip_and_cap() {
        let d = tempfile::tempdir().unwrap();
        let s = crate::store::Store::open(&d.path().join("f.db")).unwrap();
        assert_eq!(load_resume(&s, "a"), None);
        save_resume(&s, "a", Some(Resume { hash: 1, index: 4 })).unwrap();
        assert_eq!(load_resume(&s, "a"), Some(Resume { hash: 1, index: 4 }));
        save_resume(&s, "a", None).unwrap();
        assert_eq!(load_resume(&s, "a"), None);
        for i in 0..RESUME_CAP + 5 { save_resume(&s, &i.to_string(), Some(Resume { hash: 0, index: i })).unwrap(); }
        assert_eq!(load_resume(&s, "0"), None);
        assert!(load_resume(&s, &(RESUME_CAP + 4).to_string()).is_some());
    }
    #[test]
    fn voice_install_state() {
        // No network here: an empty dir isn't installed, remove is safe, and the old Kitten dir goes.
        let d = tempfile::tempdir().unwrap();
        assert!(voice_available());
        assert!(!voice_installed(d.path()));
        std::fs::create_dir_all(legacy_kitten_dir(d.path())).unwrap();
        drop_legacy(d.path());
        assert!(!legacy_kitten_dir(d.path()).exists());
        voice_remove(d.path()).unwrap();
    }
}
