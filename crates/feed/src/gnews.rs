//! Google News items link to news.google.com/rss/articles/<id>, a page that only redirects with
//! script. The publisher's URL comes from Google's own decode call: the article page carries a
//! timestamp + signature (`data-n-a-ts` / `data-n-a-sg`), which a `garturlreq` batchexecute POST
//! trades for the real link. Two requests, both to news.google.com; no cookies.
use crate::fetch::HttpTransport;
use crate::flog::Kind;

const DECODE_URL: &str = "https://news.google.com/_/DotsSplashUi/data/batchexecute";

/// The article id when `url` is a Google News article link.
pub fn article_id(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://news.google.com/")?;
    let rest = rest.strip_prefix("rss/").unwrap_or(rest);
    let id = rest.strip_prefix("articles/").or_else(|| rest.strip_prefix("read/"))?;
    let id = id.split(['?', '#', '/']).next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then_some(id)
}

fn attr<'a>(html: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let at = html.find(&key)? + key.len();
    html[at..].split('"').next().filter(|v| !v.is_empty())
}

/// (timestamp, signature) from the article page.
pub fn signature(html: &str) -> Option<(u64, String)> {
    let ts = attr(html, "data-n-a-ts")?.parse().ok()?;
    let sg = attr(html, "data-n-a-sg")?;
    sg.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b)).then(|| (ts, sg.to_string()))
}

/// The form body for the decode call.
pub fn decode_body(id: &str, ts: u64, sg: &str) -> String {
    let inner = format!(
        r#"["garturlreq",[["X","X",["X","X"],null,null,1,1,"US:en",null,1,null,null,null,null,null,0,1],"X","X",1,[1,1,1],1,1,null,0,0,null,0],"{id}",{ts},"{sg}"]"#
    );
    let req = serde_json::json!([[["Fbv4je", inner, null, "generic"]]]).to_string();
    format!("f.req={}", form_encode(&req))
}

fn form_encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.*".contains(&b) { o.push(b as char) } else { o.push_str(&format!("%{b:02X}")) }
    }
    o
}

/// The publisher URL from the decode call's response.
pub fn parse_decoded(body: &str) -> Option<String> {
    let key = "garturlres\\\",\\\"";
    let at = body.find(key)? + key.len();
    let url = body[at..].split("\\\"").next()?.replace("\\\\u003d", "=").replace("\\\\u0026", "&");
    (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
}

/// Resolve a Google News article link to the publisher's page. Other links pass through.
pub fn resolve(url: &str) -> Result<String, String> {
    let Some(id) = article_id(url) else { return Ok(url.to_string()) };
    let t = HttpTransport::default();
    let page = t.get_prefix(&format!("https://news.google.com/rss/articles/{id}"), Kind::Article, 4 << 20)?;
    let (ts, sg) = signature(&String::from_utf8_lossy(&page)).ok_or("Google News: no signature")?;
    let out = t.post_form(DECODE_URL, &decode_body(id, ts, &sg), Kind::Article)?;
    let real = parse_decoded(&out).ok_or("Google News: no link")?;
    crate::fetch::check_url(&real).map_err(|e| e.to_string())?;
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(article_id("https://news.google.com/rss/articles/CBMi0AF_x-1?oc=5"), Some("CBMi0AF_x-1"));
        assert_eq!(article_id("https://news.google.com/articles/ABC"), Some("ABC"));
        assert_eq!(article_id("https://news.google.com/"), None);
        assert_eq!(article_id("https://example.com/rss/articles/ABC"), None);
    }

    #[test]
    fn sig_and_body() {
        let h = r#"<c-wiz><div data-n-a-id="X" data-n-a-ts="1796649298" data-n-a-sg="AcrgZTAz_D2y"></div>"#;
        assert_eq!(signature(h), Some((1796649298, "AcrgZTAz_D2y".into())));
        assert_eq!(signature(r#"data-n-a-ts="1" data-n-a-sg="a\"b""#), None);
        let b = decode_body("ID1", 5, "SG");
        assert!(b.starts_with("f.req=%5B%5B%5B%22Fbv4je%22"));
        assert!(b.contains("ID1") && b.contains("SG"));
    }

    #[test]
    fn decoded() {
        let r = ")]}'\n\n[[\"wrb.fr\",\"Fbv4je\",\"[\\\"garturlres\\\",\\\"https://www.tmgm.com/a/b-1\\\",1]\",null]]";
        assert_eq!(parse_decoded(r).as_deref(), Some("https://www.tmgm.com/a/b-1"));
        assert_eq!(parse_decoded("[[\"wrb.fr\",\"Fbv4je\",null]]"), None);
    }
}
