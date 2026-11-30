//! Card preview images for items whose feed carries none (aggregators: Hacker News,
//! Lobsters, Reddit link posts). Pure HTML picking here; the app fetches the page off the
//! UI thread (unmetered only, capped) and caches the answer per item in the store,
//! "none found" included, so a page is asked at most once.
use crate::discover::resolve;
use crate::reader::{attr, content_slice, dim, meta, tokenize, Tok};

/// Page bytes read when hunting for a preview: the `<head>` metas sit near the top.
pub const PAGE_CAP_BYTES: u64 = 512 * 1024;
/// Whole-request cap for one preview page.
pub const PAGE_TIMEOUT_SECS: u64 = 8;
/// Preview pages fetched at once.
pub const MAX_IN_FLIGHT: usize = 2;
/// Smallest side, in px, a declared image may have and still be a card photo.
pub const MIN_SIDE: u32 = 120;

/// Meta tags tried in order: Open Graph first, then Twitter cards.
const METAS: &[&str] = &["og:image:secure_url", "og:image", "og:image:url", "twitter:image", "twitter:image:src"];

/// URL fragments that mark trackers, spacers, icons and site chrome rather than a picture.
const JUNK: &[&str] = &[
    "pixel", "tracking", "tracker", "beacon", "spacer", "blank.gif", "1x1", "transparent.gif", "clear.gif",
    "favicon", "apple-touch-icon", "sprite", "/icons/", "/icon-", "logo", "avatar", "gravatar.com", "emoji",
    "badge", "/ads/", "doubleclick.net", "googletagmanager", "google-analytics", "facebook.com/tr", "scorecardresearch",
    "quantserve", "/feeds.feedburner.com/~r/", "feedburner.com/~ff/",
];

/// True when `url` is worth fetching as a card or inline photo: HTTPS, not a
/// tracker or icon, not vector or icon formats.
pub fn acceptable(url: &str) -> bool {
    let l = url.to_ascii_lowercase();
    if !l.starts_with("https://") || l.len() > 2048 { return false }
    let path = l.split(['?', '#']).next().unwrap_or("");
    if path.ends_with(".svg") || path.ends_with(".ico") { return false }
    !JUNK.iter().any(|j| l.contains(j))
}

/// Declared size too small to be a photo (either side under `MIN_SIDE`).
fn tiny(w: Option<u32>, h: Option<u32>) -> bool {
    w.is_some_and(|w| w < MIN_SIDE) || h.is_some_and(|h| h < MIN_SIDE)
}

/// The preview image a page declares: og:image / twitter:image (with og:image:width/height
/// when given), else the first sizeable `<img>` in the article body. Relative and
/// protocol-relative URLs resolve against `base`; trackers, icons and tiny images are skipped.
pub fn find(base: &str, html: &str) -> Option<String> {
    let mw = meta(html, "og:image:width").and_then(|v| v.trim().parse::<u32>().ok());
    let mh = meta(html, "og:image:height").and_then(|v| v.trim().parse::<u32>().ok());
    if !tiny(mw, mh) {
        for m in METAS {
            if let Some(u) = meta(html, m).map(|u| resolve(base, u.trim())).filter(|u| acceptable(u)) { return Some(u) }
        }
    }
    first_img(base, content_slice(html))
}

/// First sizeable, non-junk `<img>` in `html` (a feed item's content, or a page body).
pub fn first_img(base: &str, html: &str) -> Option<String> {
    tokenize(html).into_iter().find_map(|t| match t {
        Tok::Open(n, a) if n == "img" => {
            if tiny(dim(a, "width"), dim(a, "height")) { return None }
            let s = attr(a, "src").or_else(|| attr(a, "data-src"))?;
            if s.starts_with("data:") { return None }
            Some(resolve(base, s.trim())).filter(|u| acceptable(u))
        }
        _ => None,
    })
}

/// The feed's host and the item link's host differ: the item points off-feed
/// (an aggregator entry), so the linked page may hold a picture the feed lacks.
pub fn off_feed(feed_url: &str, link: &str) -> bool {
    let host = |u: &str| u.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).map(|h| h.trim_start_matches("www.").to_ascii_lowercase());
    match (host(feed_url), host(link)) { (Some(a), Some(b)) => !b.is_empty() && a != b, _ => false }
}

/// Card previews resolve only on unmetered networks (a background nicety, not
/// something the user asked for); the reader's own page fetch may still save one.
pub fn may_resolve(unmetered: bool) -> bool { unmetered }

#[cfg(test)]
mod tests {
    use super::*;

    const B: &str = "https://example.com/posts/a";

    #[test]
    fn og_image_wins_and_resolves() {
        let h = r#"<html><head><meta property="og:image" content="/img/hero.jpg"><meta name="twitter:image" content="https://x.com/t.jpg"></head><body></body></html>"#;
        assert_eq!(find(B, h).as_deref(), Some("https://example.com/img/hero.jpg"));
    }

    #[test]
    fn protocol_relative_and_relative_paths() {
        let h = r#"<head><meta property="og:image" content="//cdn.example.net/a.png"></head>"#;
        assert_eq!(find(B, h).as_deref(), Some("https://cdn.example.net/a.png"));
        let h = r#"<head><meta property="og:image" content="pic.webp"></head>"#;
        assert_eq!(find(B, h).as_deref(), Some("https://example.com/posts/pic.webp"));
    }

    #[test]
    fn twitter_fallback_and_secure_url_first() {
        let h = r#"<head><meta name="twitter:image" content="https://e.com/t.jpg"></head>"#;
        assert_eq!(find(B, h).as_deref(), Some("https://e.com/t.jpg"));
        let h = r#"<head><meta property="og:image" content="http://e.com/plain.jpg"><meta property="og:image:secure_url" content="https://e.com/s.jpg"></head>"#;
        assert_eq!(find(B, h).as_deref(), Some("https://e.com/s.jpg"));
    }

    #[test]
    fn http_only_is_refused() {
        let h = r#"<head><meta property="og:image" content="http://e.com/plain.jpg"></head><body><p>x</p></body>"#;
        assert_eq!(find("http://e.com/", h), None);
    }

    #[test]
    fn trackers_and_icons_rejected() {
        for u in ["https://e.com/pixel.gif", "https://e.com/1x1.png", "https://e.com/favicon.ico", "https://e.com/logo.png",
                  "https://e.com/a.svg", "https://www.facebook.com/tr?id=1", "https://e.com/spacer.gif"] {
            assert!(!acceptable(u), "{u}");
        }
        assert!(acceptable("https://e.com/2026/hero.jpg?w=1200"));
        let h = r#"<head><meta property="og:image" content="https://e.com/site-logo.png"></head><body><article><p>a</p><img src="/big.jpg" width="800" height="450"></article></body>"#;
        assert_eq!(find(B, h).as_deref(), Some("https://example.com/big.jpg"));
    }

    #[test]
    fn tiny_images_rejected() {
        let h = r#"<body><article><img src="/t.gif" width="1" height="1"><img src="/icon.png" width="32" height="32"><img src="/real.jpg" width="640"></article></body>"#;
        assert_eq!(find(B, h).as_deref(), Some("https://example.com/real.jpg"));
        let h = r#"<head><meta property="og:image" content="/small.jpg"><meta property="og:image:width" content="64"></head><body><p>x</p></body>"#;
        assert_eq!(find(B, h), None);
        assert_eq!(find(B, "<html><body><p>No pictures here, gang.</p></body></html>"), None);
    }

    #[test]
    fn off_feed_by_host() {
        assert!(off_feed("https://hnrss.org/frontpage", "https://blog.example.com/x"));
        assert!(off_feed("https://news.ycombinator.com/rss", "https://example.com/x"));
        assert!(!off_feed("https://news.ycombinator.com/rss", "https://news.ycombinator.com/item?id=1"));
        assert!(!off_feed("https://www.example.com/feed", "https://example.com/post"));
    }

    #[test]
    fn previews_wait_for_unmetered() {
        assert!(may_resolve(true));
        assert!(!may_resolve(false));
    }
}
