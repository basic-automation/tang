use crate::model::Item;
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
#[error("feed parse failed: {0}")]
pub struct ParseError(String);

pub struct Parsed {
    pub title: String,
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
            Item {
                feed_url: feed_url.to_string(),
                key,
                title,
                link,
                published,
                summary: e.summary.map(|s| clean(&s.content)),
                thumbnail,
            }
        })
        .collect();
    Ok(Parsed { title, items })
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
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")
        .replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", " ");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
