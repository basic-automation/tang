//! Feed auto-discovery from a site URL: `<link rel="alternate">` first, then common paths.
pub const COMMON_PATHS: &[&str] = &[
    "/feed", "/rss", "/feed.xml", "/rss.xml", "/atom.xml", "/index.xml", "/feed.json", "/rss/",
    "/feed.atom", "/atom", "/index.atom", "/feed.rss", "/index.rss", "/feed/", "/atom/",
    "/blog/feed", "/blog/rss.xml", "/blog/atom.xml", "/blog/index.xml", "/posts/index.xml",
    "/?feed=rss2", "/feeds/posts/default", "/rss/index.xml",
];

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

/// Feed-looking `<a href>` links in a page (sites that only link their feed from an
/// RSS icon in the body, e.g. `<a class="icon-rss" href="/feed.atom">`), resolved
/// against `base`, same host only, most likely first. Callers must still verify
/// each by fetching and parsing it.
pub fn anchor_candidates(base: &str, html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let host = |u: &str| u.split("://").nth(1).and_then(|r| r.split('/').next()).map(|h| h.trim_start_matches("www.").to_ascii_lowercase());
    let base_host = host(base);
    let mut scored: Vec<(u8, String)> = Vec::new();
    let mut i = 0;
    while let Some(p) = lower[i..].find("<a") {
        let start = i + p;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        i = end.max(start + 2);
        let tag = &html[start..end];
        if !tag[2..].starts_with(|c: char| c.is_whitespace()) { continue }
        let Some(h) = attr(tag, "href") else { continue };
        let hl = h.to_ascii_lowercase();
        let path = hl.split(['?', '#']).next().unwrap_or("");
        let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        let ext = [".atom", ".rss", ".rdf"].iter().any(|e| path.ends_with(e));
        let named = matches!(last, "feed" | "rss" | "atom" | "feed.xml" | "rss.xml" | "atom.xml" | "index.xml" | "feed.json" | "rss2")
            || hl.contains("feed=rss") || hl.contains("feed=atom");
        let hinted = { let t = tag.to_ascii_lowercase(); (t.contains("rss") || t.contains("atom") || t.contains("feed")) && path.ends_with(".xml") };
        let score = if ext { 3 } else if named { 2 } else if hinted { 1 } else { continue };
        let url = resolve(base, &h);
        if host(&url) != base_host || !url.starts_with("https://") && !url.starts_with("http://") { continue }
        if !scored.iter().any(|(_, u)| *u == url) { scored.push((score, url)) }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().map(|(_, u)| u).take(6).collect()
}

/// The same site on its usual sibling hosts: bare ↔ `www.`, plus `blog.`.
/// Roots only; the typed path is dropped.
pub fn sibling_hosts(url: &str) -> Vec<String> {
    let Some((scheme, rest)) = url.split_once("://") else { return vec![] };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    if host.is_empty() || host.parse::<std::net::IpAddr>().is_ok() { return vec![] }
    let bare = host.strip_prefix("www.").unwrap_or(&host).to_string();
    if !bare.contains('.') { return vec![] }
    let mut out = vec![];
    for h in [format!("blog.{bare}"), if host.starts_with("www.") { bare.clone() } else { format!("www.{bare}") }] {
        if h != host && !host.starts_with("blog.") { out.push(format!("{scheme}://{h}/")) }
    }
    out
}

/// Site root of `url` (scheme + host + "/").
pub fn root_of(url: &str) -> String {
    let scheme_end = url.find("://").map_or(0, |i| i + 3);
    let host_end = url[scheme_end..].find('/').map_or(url.len(), |i| scheme_end + i);
    format!("{}/", &url[..host_end])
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
