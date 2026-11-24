//! Feed auto-discovery from a site URL: `<link rel="alternate">` first, then common paths.
pub const COMMON_PATHS: &[&str] = &["/feed", "/rss", "/feed.xml", "/rss.xml", "/atom.xml", "/index.xml", "/feed.json", "/rss/"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found { pub url: String, pub title: Option<String> }

/// Feed links advertised in an HTML page, resolved against `base`.
pub fn links_in_html(base: &str, html: &str) -> Vec<Found> {
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while let Some(p) = lower[i..].find("<link") {
        let start = i + p;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &html[start..end];
        let a = |n: &str| attr(tag, n);
        let rel = a("rel").unwrap_or_default().to_ascii_lowercase();
        let ty = a("type").unwrap_or_default().to_ascii_lowercase();
        if rel.split_whitespace().any(|r| r == "alternate")
            && (ty.contains("rss") || ty.contains("atom") || ty.contains("feed+json") || ty == "application/json")
        {
            if let Some(h) = a("href") {
                let url = resolve(base, &h);
                if !out.iter().any(|f: &Found| f.url == url) { out.push(Found { url, title: a("title") }) }
            }
        }
        i = end;
    }
    out
}

/// Candidate URLs for a site with no advertised feed.
pub fn common_candidates(base: &str) -> Vec<String> { COMMON_PATHS.iter().map(|p| resolve(base, p)).collect() }

fn attr(tag: &str, name: &str) -> Option<String> {
    let l = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = l[from..].find(name) {
        let at = from + p;
        let before_ok = at == 0 || l.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = l[at + name.len()..].trim_start();
        if before_ok && rest.starts_with('=') {
            let off = tag.len() - rest.len() + 1;
            let v = tag[off..].trim_start();
            let (q, body) = match v.chars().next() { Some(c @ ('"' | '\'')) => (Some(c), &v[1..]), _ => (None, v) };
            let end = match q { Some(c) => body.find(c), None => body.find(|c: char| c.is_whitespace() || c == '/' ) }.unwrap_or(body.len());
            return Some(body[..end].replace("&amp;", "&"));
        }
        from = at + name.len();
    }
    None
}

/// Minimal RFC 3986 resolution for the forms feeds and pages actually use.
pub fn resolve(base: &str, href: &str) -> String {
    if href.contains("://") { return href.to_string() }
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let host_end = base[scheme_end..].find('/').map_or(base.len(), |i| scheme_end + i);
    if let Some(rest) = href.strip_prefix("//") { return format!("{}{}", &base[..scheme_end], rest) }
    if href.starts_with('/') { return format!("{}{}", &base[..host_end], href) }
    let path = &base[host_end..];
    let path = path.split(['?', '#']).next().unwrap_or("");
    let dir = path.rfind('/').map_or("/", |i| &path[..=i]);
    format!("{}{}{}", &base[..host_end], if dir.is_empty() { "/" } else { dir }, href)
}

/// Normalise what the user typed: bare host → https://host/.
pub fn normalise_input(s: &str) -> String {
    let s = s.trim();
    if s.contains("://") { s.to_string() } else { format!("https://{s}") }
}
