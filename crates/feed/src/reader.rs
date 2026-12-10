//! Reader view: a small readability-style extractor. Output is plain blocks the UI draws with
//! Tang fonts; no scripts, styles or remote JS survive. Images are listed, loaded only on demand.
use crate::discover::resolve;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline { Text(String), Link { text: String, href: String } }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading(u8, String),
    Para(Vec<Inline>),
    Quote(Vec<Inline>),
    Bullet(Vec<Inline>),
    Code(String),
    /// `w`/`h` from the tag's width/height attributes (CSS px), when given: the reader
    /// reserves the box at that aspect ratio before the bytes land.
    Image { src: String, alt: String, w: Option<u32>, h: Option<u32> },
    /// A data table: header cells (may be empty) and body rows, as plain text.
    Table { head: Vec<String>, rows: Vec<Vec<String>> },
}

/// A table being read: rows so far, the open row and cell, and nesting depth.
#[derive(Default)]
struct Tbl { depth: usize, rows: Vec<(bool, Vec<String>)>, row: Vec<String>, row_th: bool, cell: Option<String> }
impl Tbl {
    fn end_cell(&mut self) { if let Some(c) = self.cell.take() { self.row.push(collapse(&c)) } }
    fn end_row(&mut self) {
        self.end_cell();
        let r = std::mem::take(&mut self.row);
        if r.iter().any(|c| !c.is_empty()) { self.rows.push((self.row_th, r)) }
        self.row_th = true;
    }
    fn finish(mut self) -> Option<Block> {
        self.end_row();
        let mut rows = self.rows;
        if rows.is_empty() { return None }
        let head = if rows[0].0 { rows.remove(0).1 } else { vec![] };
        let rows: Vec<Vec<String>> = rows.into_iter().map(|r| r.1).collect();
        Some(Block::Table { head, rows })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub title: Option<String>,
    pub hero: Option<String>,
    pub blocks: Vec<Block>,
    pub words: u32,
    /// The page's own byline (JSON-LD, meta, rel=author, byline classes), sanitised.
    pub byline: Option<String>,
}

impl Article {
    pub fn minutes(&self, wpm: f64) -> u32 { ((self.words as f64 / wpm).round() as u32).max(1) }
}

const DROP: &[&str] = &["script", "style", "noscript", "nav", "header", "footer", "aside", "form", "svg", "iframe", "button", "select", "template", "figcaption"];

/// Lightweight tag tokenizer.
#[derive(Debug)]
pub(crate) enum Tok<'a> { Open(String, &'a str), Close(String), Text(&'a str) }

pub(crate) fn tokenize(h: &str) -> Vec<Tok<'_>> {
    let mut out = vec![];
    let b = h.as_bytes();
    let mut i = 0;
    while i < h.len() {
        if b[i] == b'<' {
            if h[i..].starts_with("<!--") { i = h[i..].find("-->").map_or(h.len(), |e| i + e + 3); continue }
            let end = match h[i..].find('>') { Some(e) => i + e, None => break };
            let inner = &h[i + 1..end];
            if let Some(n) = inner.strip_prefix('/') { out.push(Tok::Close(n.trim().to_ascii_lowercase())) }
            else if !inner.starts_with('!') && !inner.starts_with('?') {
                let name_end = inner.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(inner.len());
                out.push(Tok::Open(inner[..name_end].to_ascii_lowercase(), &inner[name_end..]));
            }
            i = end + 1;
        } else {
            let end = h[i..].find('<').map_or(h.len(), |e| i + e);
            out.push(Tok::Text(&h[i..end]));
            i = end;
        }
    }
    out
}

pub(crate) fn attr(a: &str, name: &str) -> Option<String> {
    let l = a.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = l[from..].find(name) {
        let at = from + p;
        let ok_before = at == 0 || l.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = &a[at + name.len()..];
        let rest_t = rest.trim_start();
        if ok_before && rest_t.starts_with('=') {
            let v = rest_t[1..].trim_start();
            let (q, body) = match v.chars().next() { Some(c @ ('"' | '\'')) => (Some(c), &v[1..]), _ => (None, v) };
            let end = match q { Some(c) => body.find(c), None => body.find(char::is_whitespace) }.unwrap_or(body.len());
            return Some(decode(&body[..end]));
        }
        from = at + name.len();
    }
    None
}

pub fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let r = &rest[p..];
        let end = r.find(';').filter(|e| *e < 10);
        let rep = end.and_then(|e| {
            let ent = &r[1..e];
            let ch = match ent { "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '), "mdash" => Some('—'), "ndash" => Some('–'), "hellip" => Some('…'), "rsquo" => Some('’'), "lsquo" => Some('‘'),
                "ldquo" => Some('“'), "rdquo" => Some('”'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32), _ => None };
            ch.map(|c| (c, e))
        });
        match rep { Some((c, e)) => { out.push(c); rest = &r[e + 1..] } None => { out.push('&'); rest = &r[1..] } }
    }
    out.push_str(rest);
    out
}

/// Pick the content root: <article>, else <main>, else the element with the most <p> text.
pub(crate) fn content_slice(h: &str) -> &str {
    let l = h.to_ascii_lowercase();
    for tag in ["article", "main"] {
        if let Some(s) = l.find(&format!("<{tag}")) {
            if let Some(e) = l.rfind(&format!("</{tag}>")) { if e > s { return &h[s..e] } }
        }
    }
    // densest window of paragraphs: span from first to last <p> in the largest cluster
    let ps: Vec<usize> = l.match_indices("<p").filter(|(i, _)| l[i + 2..].starts_with(|c: char| c == '>' || c.is_whitespace())).map(|x| x.0).collect();
    if ps.len() >= 2 { if let Some(e) = l[*ps.last().unwrap()..].find("</p>") { return &h[ps[0]..ps.last().unwrap() + e + 4] } }
    l.find("<body").map_or(h, |s| &h[s..])
}

/// The page's declared language: `<html lang="…">` (or `xml:lang`), trimmed; None if absent.
pub fn html_lang(html: &str) -> Option<String> {
    let lo = html.to_ascii_lowercase();
    let i = lo.find("<html")?;
    let tag = &html[i..i + lo[i..].find('>')?];
    let tl = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(j) = tl[from..].find("lang=") {
        let at = from + j;
        let before = tl[..at].chars().last();
        if matches!(before, Some(' ' | '\t' | '\n' | ':')) {
            let v = &tag[at + 5..];
            let (q, rest) = match v.chars().next()? { c @ ('"' | '\'') => (Some(c), &v[1..]), _ => (None, v) };
            let end = rest.find(|c: char| q.map_or(c.is_whitespace() || c == '>', |q| c == q)).unwrap_or(rest.len());
            let l = rest[..end].trim();
            return (!l.is_empty()).then(|| l.to_string());
        }
        from = at + 5;
    }
    None
}

pub fn extract(base_url: &str, html: &str) -> Article {
    let title = { let l = html.to_ascii_lowercase(); l.find("<title").and_then(|s| { let a = l[s..].find('>')? + s + 1; let e = l[a..].find("</title>")? + a; Some(collapse(&decode(&html[a..e]))) }) };
    let hero = meta(html, "og:image").map(|u| resolve(base_url, &u));
    let mut blocks: Vec<Block> = vec![];
    let mut cur: Vec<Inline> = vec![];
    let mut kind: Option<&'static str> = None;
    let mut drop_depth = 0usize;
    let mut link: Option<(String, String)> = None;
    let mut pre = false;
    let mut pre_buf = String::new();
    let mut tbl: Option<Tbl> = None;
    let flush = |blocks: &mut Vec<Block>, cur: &mut Vec<Inline>, kind: Option<&str>| {
        let txt: String = cur.iter().map(|i| match i { Inline::Text(t) => t.as_str(), Inline::Link { text, .. } => text.as_str() }).collect();
        if !txt.trim().is_empty() {
            let v = std::mem::take(cur);
            blocks.push(match kind { Some(h) if h.starts_with('h') => Block::Heading(h[1..].parse().unwrap_or(2), collapse(&txt)),
                Some("blockquote") => Block::Quote(v), Some("li") => Block::Bullet(v), _ => Block::Para(v) });
        }
        cur.clear();
    };
    for t in tokenize(content_slice(html)) {
        match t {
            Tok::Open(n, a) => {
                if DROP.contains(&n.as_str()) && !a.trim_end().ends_with('/') { drop_depth += 1; continue }
                if drop_depth > 0 { continue }
                if n == "table" {
                    match &mut tbl { Some(t) => t.depth += 1, None => { flush(&mut blocks, &mut cur, kind); kind = None; tbl = Some(Tbl { depth: 1, row_th: true, ..Default::default() }) } }
                    continue;
                }
                if let Some(t) = &mut tbl {
                    match n.as_str() {
                        "tr" => t.end_row(),
                        "td" | "th" => { t.end_cell(); if n == "td" { t.row_th = false } t.cell = Some(String::new()) }
                        "br" | "p" | "div" | "li" => if let Some(c) = &mut t.cell { c.push(' ') },
                        _ => {}
                    }
                    continue;
                }
                match n.as_str() {
                    "p" | "div" | "section" | "br" | "tr" => { if n != "br" { flush(&mut blocks, &mut cur, kind); kind = None } else { cur.push(Inline::Text(" ".into())) } }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => { flush(&mut blocks, &mut cur, kind); kind = Some(["h1","h2","h3","h4","h5","h6"][n.as_bytes()[1] as usize - b'1' as usize]) }
                    "blockquote" => { flush(&mut blocks, &mut cur, kind); kind = Some("blockquote") }
                    "li" => { flush(&mut blocks, &mut cur, kind); kind = Some("li") }
                    "pre" => { flush(&mut blocks, &mut cur, kind); pre = true; pre_buf.clear() }
                    "a" => { if let Some(h) = attr(a, "href") { if !h.starts_with("javascript:") { link = Some((resolve(base_url, &h), String::new())) } } }
                    "img" => {
                        let src = attr(a, "src").or_else(|| attr(a, "data-src"));
                        let (w, h) = (dim(a, "width"), dim(a, "height"));
                        // 1×1 beacons and spacers are not pictures.
                        let pixel = w.is_some_and(|w| w <= 2) || h.is_some_and(|h| h <= 2);
                        // SVG (logos, avatars) can't be drawn: a broken box helps nobody.
                        let svg = src.as_deref().is_some_and(|s| s.split(['?', '#']).next().is_some_and(|p| p.to_ascii_lowercase().ends_with(".svg")));
                        if let Some(s) = src.filter(|s| !s.starts_with("data:") && !pixel && !svg) {
                            flush(&mut blocks, &mut cur, kind);
                            blocks.push(Block::Image { src: resolve(base_url, &s), alt: attr(a, "alt").unwrap_or_default(), w, h });
                        }
                    }
                    _ => {}
                }
            }
            Tok::Close(n) => {
                if DROP.contains(&n.as_str()) { drop_depth = drop_depth.saturating_sub(1); continue }
                if drop_depth > 0 { continue }
                if n == "table" {
                    if let Some(t) = &mut tbl { t.depth -= 1; if t.depth == 0 { if let Some(b) = tbl.take().and_then(Tbl::finish) { blocks.push(b) } } }
                    continue;
                }
                if let Some(t) = &mut tbl { if n == "td" || n == "th" { t.end_cell() } else if n == "tr" { t.end_row() } continue }
                match n.as_str() {
                    "a" => if let Some((href, text)) = link.take() { let text = collapse(&text); if !text.is_empty() { cur.push(Inline::Link { text, href }) } },
                    "pre" => { pre = false; if !pre_buf.trim().is_empty() { blocks.push(Block::Code(decode(pre_buf.trim_matches('\n')))) } }
                    "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "li" | "div" | "section" => { flush(&mut blocks, &mut cur, kind); kind = None }
                    _ => {}
                }
            }
            Tok::Text(s) => {
                if drop_depth > 0 { continue }
                if pre { pre_buf.push_str(s); continue }
                let d = decode(s);
                if let Some(t) = &mut tbl { if let Some(c) = &mut t.cell { c.push_str(&d) } continue }
                match &mut link { Some((_, t)) => t.push_str(&d), None => cur.push(Inline::Text(d)) }
            }
        }
    }
    flush(&mut blocks, &mut cur, kind);
    if let Some(b) = tbl.take().and_then(Tbl::finish) { blocks.push(b) }
    // normalise whitespace inside inlines
    for b in &mut blocks { if let Block::Para(v) | Block::Quote(v) | Block::Bullet(v) = b { normalise(v) } }
    drop_chrome(&mut blocks, title.as_deref());
    // Script-rendered pages (GitLab, SPAs) leave "Loading…" placeholders where content would go.
    blocks.retain(|b| !is_placeholder(b));
    let words = blocks.iter().map(|b| match b { Block::Heading(_, t) | Block::Code(t) => t.split_whitespace().count(),
        Block::Para(v) | Block::Quote(v) | Block::Bullet(v) => v.iter().map(|i| match i { Inline::Text(t) => t.split_whitespace().count(), Inline::Link { text, .. } => text.split_whitespace().count() }).sum(),
        Block::Table { head, rows } => head.iter().chain(rows.iter().flatten()).map(|c| c.split_whitespace().count()).sum(),
        Block::Image { .. } => 0 }).sum::<usize>() as u32;
    Article { title, hero, blocks, words, byline: byline(html) }
}

/// Site chrome that survives the tag filter (share bars, "Read later", a repeated title):
/// the reader shows it as text and read-aloud speaks it. Only short blocks that are wholly a
/// known chrome phrase go, and a copy of the page title before the body starts; quotes, code,
/// images and anything longer always stay.
const CHROME: &[&str] = &[
    "home", "share", "share this", "share this article", "share on facebook", "share on twitter", "share on x",
    "copied", "copy link", "link copied", "comments", "comment", "read later", "save", "save for later", "saved",
    "print", "email", "tweet", "facebook", "twitter", "x", "linkedin", "reddit", "whatsapp", "follow", "following",
    "subscribe", "sign in", "log in", "sign up", "newsletter", "menu", "search", "advertisement", "skip to content",
    "skip to main content", "close", "listen", "listen to this article", "more", "related", "back to top",
];

fn chrome_text(b: &Block) -> Option<String> {
    let t = match b {
        Block::Heading(_, t) => t.clone(),
        Block::Para(v) | Block::Bullet(v) => v.iter().map(|i| match i { Inline::Text(t) => t.as_str(), Inline::Link { text, .. } => text.as_str() }).collect(),
        Block::Quote(_) | Block::Code(_) | Block::Image { .. } | Block::Table { .. } => return None,
    };
    Some(t)
}

fn norm_chrome(t: &str) -> String {
    t.trim().trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn drop_chrome(blocks: &mut Vec<Block>, title: Option<&str>) {
    let title = title.map(norm_chrome).filter(|t| t.len() >= 8);
    // Where the body starts: the first block with a real sentence's worth of words.
    let body = blocks.iter().position(|b| chrome_text(b).is_some_and(|t| t.split_whitespace().count() >= 12)).unwrap_or(blocks.len());
    let mut i = 0usize;
    blocks.retain(|b| {
        let at = i;
        i += 1;
        let Some(t) = chrome_text(b) else { return true };
        let n = norm_chrome(&t);
        if n.is_empty() { return true }
        let short = t.split_whitespace().count() <= 4 && n.len() <= 32;
        if short && CHROME.contains(&n.as_str()) { return false }
        // The page's own title repeated above the body (<title> may add " | Site").
        if at < body && title.as_ref().is_some_and(|tt| n.len() >= 8 && tt.starts_with(&n)) { return false }
        true
    });
}

fn normalise(v: &mut Vec<Inline>) {
    let mut out: Vec<Inline> = vec![];
    for i in v.drain(..) {
        match (out.last_mut(), i) {
            (Some(Inline::Text(a)), Inline::Text(b)) => a.push_str(&b),
            (_, x) => out.push(x),
        }
    }
    for i in &mut out { if let Inline::Text(t) = i { let ends = t.ends_with(char::is_whitespace); let starts = t.starts_with(char::is_whitespace); let mut c = collapse(t); if starts && !c.is_empty() { c.insert(0, ' ') } if ends && !c.is_empty() { c.push(' ') } *t = c } }
    if let Some(Inline::Text(t)) = out.first_mut() { *t = t.trim_start().into() }
    if let Some(Inline::Text(t)) = out.last_mut() { *t = t.trim_end().into() }
    out.retain(|i| !matches!(i, Inline::Text(t) if t.is_empty()));
    *v = out;
}

/// A width/height attribute as whole px ("640", "640px"); percentages and junk are None.
pub(crate) fn dim(a: &str, name: &str) -> Option<u32> {
    let v = attr(a, name)?;
    let v = v.trim().trim_end_matches("px").trim();
    v.parse::<f32>().ok().filter(|x| x.is_finite() && *x > 0.0).map(|x| x.round() as u32)
}

/// Collapse whitespace and drop emoji. Android 13+ ships only a COLR v1 emoji face
/// that the text stack cannot draw, so emoji would show as tofu boxes; dropping them
/// here keeps the reader's text and the read-aloud script (same `plain_text`) aligned.
fn collapse(s: &str) -> String {
    // Symbols in U+2600..27BF (✓ ★ ♥ ➜) draw from text fonts, so only drop them when an
    // emoji-presentation selector follows; ZWJ is invisible on its own and Indic text needs it.
    let v: Vec<char> = s.chars().collect();
    let s: String = v.iter().enumerate().filter(|&(i, &c)| match c as u32 {
        0x2600..=0x27BF => v.get(i + 1) != Some(&'\u{FE0F}'),
        0x200D => true,
        _ => !is_emoji(c),
    }).map(|(_, &c)| c).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Pictographs, dingbats and their joiners / presentation selectors.
pub fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0xFE0F | 0x200D | 0xE0020..=0xE007F)
}

pub(crate) fn meta(html: &str, prop: &str) -> Option<String> {
    for t in tokenize(html) {
        if let Tok::Open(n, a) = &t { if n == "meta" && attr(a, "property").or_else(|| attr(a, "name")).as_deref() == Some(prop) { return attr(a, "content") } }
        if let Tok::Open(n, _) = &t { if n == "body" { break } }
    }
    None
}

/// The article's author as the page states it, in order: JSON-LD `author.name`, `meta[name=author]`,
/// `meta[property=article:author]` (names only, not profile URLs), `rel=author` link text, byline classes.
pub fn byline(html: &str) -> Option<String> {
    ld_author(html)
        .or_else(|| meta_attr(html, "name", "author").and_then(|v| sanitize_author(&v)))
        .or_else(|| meta_attr(html, "property", "article:author").and_then(|v| sanitize_author(&v)))
        .or_else(|| tagged_text(html, |n, a| n == "a" && attr(a, "rel").is_some_and(|r| r.split_whitespace().any(|x| x.eq_ignore_ascii_case("author")))))
        .or_else(|| tagged_text(html, |_, a| attr(a, "class").is_some_and(|c| c.split_whitespace().any(|x| BYLINE_CLASSES.contains(&x.to_ascii_lowercase().as_str()))))
            .or_else(|| tagged_text(html, |_, a| attr(a, "itemprop").as_deref() == Some("author"))))
}

const BYLINE_CLASSES: &[&str] = &["byline", "byline-name", "author", "author-name", "post-author", "article-author", "entry-author", "p-author", "c-byline__author", "byline__author"];

fn meta_attr(html: &str, key: &str, val: &str) -> Option<String> {
    tokenize(html).into_iter().find_map(|t| match t {
        Tok::Open(n, a) if n == "meta" && attr(a, key).is_some_and(|v| v.eq_ignore_ascii_case(val)) => attr(a, "content"),
        _ => None,
    })
}

/// Text of the first element matching `pick` whose text is a plausible name.
fn tagged_text(html: &str, pick: impl Fn(&str, &str) -> bool) -> Option<String> {
    let toks = tokenize(html);
    for (i, t) in toks.iter().enumerate() {
        let Tok::Open(n, a) = t else { continue };
        if n == "meta" || n == "link" || !pick(n, a) { continue }
        let (mut depth, mut txt, mut skip) = (0i32, String::new(), 0usize);
        for t in &toks[i + 1..] {
            match t {
                Tok::Open(m, a) if !a.trim_end().ends_with('/') && !matches!(m.as_str(), "br" | "img" | "meta" | "link" | "input" | "hr") => {
                    if matches!(m.as_str(), "script" | "style" | "time" | "svg") { skip += 1 }
                    if m == n { depth += 1 }
                }
                Tok::Close(m) => {
                    if matches!(m.as_str(), "script" | "style" | "time" | "svg") { skip = skip.saturating_sub(1) }
                    if m == n { if depth == 0 { break } depth -= 1 }
                }
                Tok::Text(s) if skip == 0 => { txt.push(' '); txt.push_str(&decode(s)) }
                _ => {}
            }
            if txt.len() > 400 { break }
        }
        // "By Jane Doe | Nov 3" → "Jane Doe"
        let first = txt.split(['|', '·', '•', '\n']).map(str::trim).find(|s| !s.is_empty()).unwrap_or("");
        if let Some(n) = sanitize_author(first) { return Some(n) }
    }
    None
}

fn ld_author(html: &str) -> Option<String> {
    let l = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = l[from..].find("application/ld+json") {
        let at = from + p;
        let s = l[at..].find('>').map(|x| at + x + 1)?;
        let e = l[s..].find("</script").map_or(l.len(), |x| s + x);
        from = e;
        let Ok(v) = serde_json::from_str::<serde_json::Value>(html[s..e].trim()) else { continue };
        if let Some(n) = ld_find(&v, 0) { return Some(n) }
    }
    None
}

fn ld_find(v: &serde_json::Value, depth: u8) -> Option<String> {
    use serde_json::Value as V;
    if depth > 6 { return None }
    match v {
        V::Array(a) => a.iter().find_map(|x| ld_find(x, depth + 1)),
        V::Object(o) => o.get("author").and_then(ld_names)
            .or_else(|| o.get("@graph").and_then(|g| ld_find(g, depth + 1)))
            .or_else(|| o.get("mainEntity").and_then(|g| ld_find(g, depth + 1))),
        _ => None,
    }
}

/// `author` may be a string, a Person/Organization, or a list of them.
fn ld_names(v: &serde_json::Value) -> Option<String> {
    use serde_json::Value as V;
    let one = |x: &V| match x { V::String(s) => sanitize_author(s), V::Object(o) => o.get("name").and_then(V::as_str).and_then(sanitize_author), _ => None };
    match v {
        V::Array(a) => {
            let mut names: Vec<String> = vec![];
            for n in a.iter().filter_map(one) { if !names.contains(&n) { names.push(n) } }
            join_names(names)
        }
        x => one(x),
    }
}

/// "A", "A & B", "A, B & C"; more than three → "A, B & others".
pub fn join_names(names: Vec<String>) -> Option<String> {
    match names.len() {
        0 => None,
        1 => names.into_iter().next(),
        2 | 3 => { let (last, rest) = names.split_last().unwrap(); Some(format!("{} & {last}", rest.join(", "))) }
        _ => Some(format!("{}, {} & others", names[0], names[1])),
    }
}

const MAX_AUTHOR: usize = 80;
const JUNK_AUTHORS: &[&str] = &["admin", "administrator", "unknown", "anonymous", "author", "authors", "editor", "editors", "staff", "null", "none", "undefined", "by", "posted by", "written by"];

/// Trim, collapse whitespace, strip "By "; None for URLs, emails, @handles, numbers or boilerplate.
pub fn sanitize_author(raw: &str) -> Option<String> {
    let mut s = collapse(&decode(raw));
    for pre in ["by:", "by ", "written by ", "posted by ", "words by ", "author:"] {
        if s.get(..pre.len()).is_some_and(|h| h.eq_ignore_ascii_case(pre)) { s = s[pre.len()..].trim().to_string() }
    }
    let s = s.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '-' | '–' | '—' | '|')).to_string();
    let l = s.to_ascii_lowercase();
    let junk = s.is_empty() || s.chars().count() > MAX_AUTHOR
        || l.contains("://") || l.starts_with("www.") || s.contains('@') || s.contains('/') || s.contains('{') || s.contains('<')
        || !s.chars().any(char::is_alphabetic)
        || JUNK_AUTHORS.contains(&l.as_str())
        || s.split_whitespace().count() > 8;
    (!junk).then_some(s)
}

/// "Loading", "Loading…", "Please wait", "Loading comments..." — text a page shows before its
/// scripts fill it in; never content.
pub fn is_placeholder(b: &Block) -> bool {
    let t: String = match b {
        Block::Para(v) | Block::Quote(v) | Block::Bullet(v) => v.iter().map(|i| match i { Inline::Text(t) => t.as_str(), Inline::Link { text, .. } => text.as_str() }).collect(),
        Block::Heading(_, t) => t.clone(),
        _ => return false,
    };
    let t = t.trim().trim_end_matches(['.', '…', '!']).trim().to_lowercase();
    t.split_whitespace().count() <= 3 && (t.starts_with("loading") || t == "please wait" || t == "one moment" || t.starts_with("fetching"))
}

#[cfg(test)]
mod placeholder_tests {
    use super::*;
    #[test]
    fn loading_paras_dropped() {
        let a = extract("https://x.test/", "<article><p>Loading</p><p>Real text here for the reader.</p><p>Loading…</p><p>Loading comments...</p></article>");
        assert_eq!(a.blocks.len(), 1);
        assert!(!is_placeholder(&Block::Para(vec![Inline::Text("Loading the truck took all day.".into())])));
    }
}
