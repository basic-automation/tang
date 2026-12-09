use crate::model::Item;
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
#[error("feed parse failed: {0}")]
pub struct ParseError(String);

pub struct Parsed {
    pub title: String,
    /// RSS `<ttl>` in seconds.
    pub ttl_secs: Option<i64>,
    pub items: Vec<Item>,
}

/// Parse RSS / Atom / JSON Feed bytes. `feed_url` resolves relative links.
pub fn parse(feed_url: &str, bytes: &[u8]) -> Result<Parsed, ParseError> {
    let f = feed_rs::parser::Builder::new()
        .base_uri(Some(feed_url))
        .build()
        .parse(bytes)
        .map_err(|e| ParseError(e.to_string()))?;
    let title = f.title.map(|t| clean(&t.content)).unwrap_or_default();
    let ttl_secs = f.ttl.map(|m| m as i64 * 60);
    let feed_author = people(&f.authors);
    let site = f.links.iter().find(|l| l.rel.as_deref() != Some("self")).map(|l| l.href.clone());
    let items = f
        .entries
        .into_iter()
        .map(|e| {
            let title = e.title.map(|t| clean(&t.content)).unwrap_or_default();
            let link = e.links.first().map(|l| l.href.clone());
            let published = e.published.or(e.updated).map(|d| d.timestamp());
            // feed-rs synthesises an id hash when the feed has none; only trust real-looking ids.
            let guid = Some(e.id.clone()).filter(|id| !id.is_empty() && !looks_synthetic(id));
            let key = guid
                .or_else(|| link.clone())
                .unwrap_or_else(|| hash_key(&title, published));
            let thumbnail = e
                .media
                .iter()
                .flat_map(|m| m.thumbnails.iter().map(|t| t.image.uri.clone()).chain(m.content.iter().filter_map(|c| c.url.as_ref().map(|u| u.to_string()))))
                .next();
            let summary = e.summary.map(|s| s.content);
            // RSS puts the whole post in <description> (Mastodon, many blogs): keep its HTML as the
            // content so the reader gets its paragraphs and links; `summary` stays plain text.
            let content = e.content.and_then(|c| c.body).or_else(|| summary.clone().filter(|s| s.contains("</p>") || s.contains("<br")));
            // No media element: the first real picture in the item's own HTML (never a tracker or icon).
            let base = link.as_deref().unwrap_or(feed_url);
            let thumbnail = thumbnail.or_else(|| content.as_deref().into_iter().chain(summary.as_deref()).find_map(|h| crate::preview::first_img(base, h)));
            let words = content.as_deref().or(summary.as_deref()).map_or(0, |t| clean(t).split_whitespace().count() as u32);
            // Aggregators (Lobsters, HN, Reddit…) link off-site; their "author" is the submitter.
            let aggregated = link.as_deref().is_some_and(|l| is_aggregated(l, feed_url, site.as_deref()));
            let author = if aggregated { None } else { people(&e.authors).or_else(|| feed_author.clone()) };
            let categories = e.categories.iter().map(|c| c.label.clone().unwrap_or_else(|| c.term.clone())).map(|c| clean(&c)).filter(|c| !c.is_empty()).collect();
            Item {
                feed_url: feed_url.to_string(),
                categories, content, words, author,
                key,
                title,
                link,
                published,
                summary: summary.map(|s| clean(&s)),
                thumbnail,
            }
        })
        .collect();
    Ok(Parsed { title, ttl_secs, items })
}

/// Display name(s) for feed-rs authors (RSS `<author>`, `dc:creator`, Atom/JSON Feed authors).
fn people(ps: &[feed_rs::model::Person]) -> Option<String> {
    let mut names: Vec<String> = vec![];
    for n in ps.iter().filter_map(person) { if !names.contains(&n) { names.push(n) } }
    crate::reader::join_names(names)
}

fn person(p: &feed_rs::model::Person) -> Option<String> {
    let n = clean(&p.name);
    // RSS "jane@example.com (Jane Doe)" — feed-rs puts RSS <author> text in `email`.
    // Only when the text outside the parens is an address; "Jane Doe (Reuters)" stays a name.
    for s in [Some(n.as_str()), p.email.as_deref()].into_iter().flatten() {
        if let (Some(o), Some(c)) = (s.find('('), s.rfind(')')) {
            let outside_is_email = s[..o].contains('@') || s[c + 1..].contains('@');
            if o < c && outside_is_email { if let Some(x) = crate::reader::sanitize_author(&s[o + 1..c]) { return Some(x) } }
        }
    }
    if let Some(x) = crate::reader::sanitize_author(&n) { return Some(x) }
    let email = p.email.as_deref().filter(|e| e.contains('@')).or(n.contains('@').then_some(n.as_str()))?;
    name_from_email(email)
}

/// "jane.doe@x" → "Jane Doe"; only when the local part reads as first.last. Never shows the address.
pub fn name_from_email(email: &str) -> Option<String> {
    let local = email.split('@').next()?.trim().trim_start_matches(['<', '(']);
    let parts: Vec<&str> = local.split(['.', '_']).collect();
    if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|p| p.len() < 2 || !p.chars().all(|c| c.is_ascii_alphabetic())) { return None }
    if ["no", "noreply", "do", "info", "admin", "news", "contact", "hello", "team", "support", "feeds", "feed", "rss", "editor", "webmaster", "users"]
        .iter().any(|j| parts.iter().any(|p| p.eq_ignore_ascii_case(j))) { return None }
    Some(parts.iter().map(|p| { let mut c = p.chars(); c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str().to_ascii_lowercase().as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" "))
}

/// Host without "www." and port, lowercased.
fn host(u: &str) -> Option<String> {
    let rest = u.split_once("://")?.1;
    let h = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    (!h.is_empty()).then(|| h.trim_start_matches("www.").to_string())
}

/// Second-level labels that sit under a ccTLD as a public suffix ("co.uk", "com.au").
const CC_SECOND: &[&str] = &["co", "com", "net", "org", "gov", "edu", "ac", "gob", "ne", "or", "go", "nic", "ltd", "plc", "sch", "mil"];

/// Rough registrable domain: last two labels, three for "co.uk"-style suffixes.
fn site_key(u: &str) -> Option<String> {
    let h = host(u)?;
    let l: Vec<&str> = h.split('.').collect();
    let n = if l.len() >= 3 && l[l.len() - 1].len() == 2 && CC_SECOND.contains(&l[l.len() - 2]) { 3 } else { 2 };
    Some(l[l.len().saturating_sub(n)..].join("."))
}

/// An item that links to a different site than both the feed and the feed's homepage.
pub fn is_aggregated(link: &str, feed_url: &str, site: Option<&str>) -> bool {
    let Some(k) = site_key(link) else { return false };
    // FeedBurner rewrites item links through its own redirector; that is the feed's own item.
    if host(link).is_some_and(|h| h == "feedproxy.google.com" || h.ends_with("feedburner.com")) { return false }
    Some(&k) != site_key(feed_url).as_ref() && site.is_none_or(|s| Some(&k) != site_key(s).as_ref())
}

fn looks_synthetic(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn hash_key(title: &str, published: Option<i64>) -> String {
    let mut h = Sha256::new();
    h.update(title.as_bytes());
    h.update(published.unwrap_or(0).to_le_bytes());
    format!("h:{:x}", h.finalize())
}

/// Strip tags and decode the common entities; titles are plain text in the UI.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            // A tag is a word break: "released:</p><p>https" must not run together.
            '>' if in_tag => { in_tag = false; out.push(' ') }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")
        .replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", " ");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
