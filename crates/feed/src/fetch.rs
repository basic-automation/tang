//! Network policy for feeds: HTTPS only, conditional GET, per-feed backoff, caps.
//! The policy is pure (`FetchState`); `HttpTransport` is the only code that touches the network.
use serde::{Deserialize, Serialize};

pub const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android) FeedReader";
/// Full-text feeds run big (danluu.com/atom.xml is ~6.6 MB with every post inline).
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// Shown when a feed is over `MAX_BYTES`.
pub const TOO_BIG_MSG: &str = "feed's too big to hang (over 16 MB)";
pub const TIMEOUT_SECS: u64 = 15;
pub const MAX_BACKOFF_SECS: i64 = 24 * 3600;
/// Opening the −1 page refreshes only feeds older than this.
pub const OPEN_REFRESH_AGE_SECS: i64 = 15 * 60;
const BASE_BACKOFF_SECS: i64 = 15 * 60;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchState {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Unix seconds of the last 200/304.
    pub last_success: Option<i64>,
    pub last_attempt: Option<i64>,
    /// Earliest time the next fetch may happen (backoff / Retry-After / ttl).
    pub not_before: i64,
    pub failures: u32,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    /// Recorded in the exit-test log with the host (see `flog`).
    pub kind: crate::flog::Kind,
    pub if_none_match: Option<String>,
    pub if_modified_since: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// 200 with body.
    Fresh { body: Vec<u8>, etag: Option<String>, last_modified: Option<String>, retry_after: Option<i64> },
    NotModified,
    /// Non-success status, with Retry-After seconds when given.
    Status { code: u16, retry_after: Option<i64> },
    /// The site answered with a bot challenge (Cloudflare `cf-mitigated: challenge`):
    /// only a browser gets through, so retrying soon is pointless.
    Blocked,
    /// Transport failure, timeout, or body over the cap.
    Failed(String),
}

/// Shown on a feed whose site sits behind a bot challenge.
pub const BLOCKED_MSG: &str = "site's bouncer won't let feed readers hang";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("Not HTTPS — Tang only fetches feeds over HTTPS")]
    NotHttps,
}

/// Feeds served over plain HTTP are refused with a visible reason.
pub fn check_url(url: &str) -> Result<(), Refused> {
    if url.len() > 8 && url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) { Ok(()) } else { Err(Refused::NotHttps) }
}

impl Request {
    /// Unconditional GET of `url` for `kind`.
    pub fn plain(url: impl Into<String>, kind: crate::flog::Kind) -> Self { Self { url: url.into(), kind, if_none_match: None, if_modified_since: None } }
}

impl FetchState {
    /// Due for a fetch at `now`. `min_age` is the open-page freshness rule
    /// (or the per-feed refresh floor for the periodic job).
    pub fn due(&self, now: i64, min_age: i64) -> bool {
        now >= self.not_before && self.last_attempt.map_or(true, |t| now - t >= min_age)
    }

    pub fn request(&self, url: &str) -> Result<Request, Refused> {
        check_url(url)?;
        Ok(Request { url: url.into(), kind: crate::flog::Kind::Feed, if_none_match: self.etag.clone(), if_modified_since: self.last_modified.clone() })
    }

    /// Fold a result in. `ttl_secs` is the feed's own `<ttl>` (RSS, minutes×60) if any.
    /// Returns the body to parse on a fresh 200.
    pub fn apply(&mut self, now: i64, outcome: Outcome, ttl_secs: Option<i64>) -> Option<Vec<u8>> {
        self.last_attempt = Some(now);
        match outcome {
            Outcome::Fresh { body, etag, last_modified, retry_after } => {
                self.ok(now, retry_after.or(ttl_secs));
                self.etag = etag;
                self.last_modified = last_modified;
                Some(body)
            }
            Outcome::NotModified => { self.ok(now, ttl_secs); None }
            Outcome::Status { code, retry_after } => { self.fail(now, format!("HTTP {code}"), retry_after); None }
            Outcome::Blocked => { self.fail(now, BLOCKED_MSG.into(), Some(MAX_BACKOFF_SECS)); None }
            Outcome::Failed(e) => { self.fail(now, e, None); None }
        }
    }

    fn ok(&mut self, now: i64, hint: Option<i64>) {
        self.failures = 0;
        self.last_error = None;
        self.last_success = Some(now);
        self.not_before = now + hint.unwrap_or(0).clamp(0, MAX_BACKOFF_SECS);
    }

    fn fail(&mut self, now: i64, err: String, retry_after: Option<i64>) {
        self.failures = self.failures.saturating_add(1);
        self.last_error = Some(err);
        let exp = BASE_BACKOFF_SECS.saturating_mul(1i64 << (self.failures - 1).min(10));
        let wait = retry_after.map_or(exp, |r| r.max(exp)).min(MAX_BACKOFF_SECS);
        self.not_before = now + wait;
    }
}

/// `Retry-After`: delta-seconds only (HTTP-dates fall back to exponential backoff).
pub fn parse_retry_after(v: &str) -> Option<i64> { v.trim().parse::<i64>().ok().filter(|s| *s >= 0) }

/// Cloudflare marks challenge responses with `cf-mitigated: challenge`.
pub fn is_challenge(cf_mitigated: Option<&str>) -> bool { cf_mitigated.is_some_and(|v| v.trim().eq_ignore_ascii_case("challenge")) }

pub trait Transport { fn get(&self, req: &Request) -> Outcome; }

/// ureq + rustls with the platform (system) CA store. No cookies (no jar), no Referer,
/// fixed generic User-Agent, redirects only to HTTPS, 15 s timeout, 16 MB body cap.
pub struct HttpTransport { agent: ureq::Agent }

impl Default for HttpTransport {
    fn default() -> Self { Self::with_timeout(TIMEOUT_SECS) }
}

impl HttpTransport {
    /// Same policy as `default()` with a different whole-request timeout.
    pub fn with_timeout(secs: u64) -> Self {
        use ureq::tls::TlsConfig;
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .user_agent(USER_AGENT)
            .timeout_global(Some(std::time::Duration::from_secs(secs)))
            .http_status_as_error(false)
            .save_redirect_history(false)
            .tls_config(TlsConfig::builder().root_certs(root_certs()).build())
            .build()
            .new_agent();
        Self { agent }
    }
}

/// Desktop: the OS verifier. Android: the system CA store files (Conscrypt APEX on 14+,
/// /system/etc/security/cacerts before), read directly so no JNI init is needed.
#[cfg(not(target_os = "android"))]
pub(crate) fn root_certs() -> ureq::tls::RootCerts { ureq::tls::RootCerts::PlatformVerifier }

#[cfg(target_os = "android")]
pub(crate) fn root_certs() -> ureq::tls::RootCerts {
    use ureq::tls::{Certificate, RootCerts};
    let mut certs = vec![];
    for dir in ["/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts"] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            if let Ok(b) = std::fs::read(e.path()) { if let Ok(c) = Certificate::from_pem(&b) { certs.push(c) } }
        }
        if !certs.is_empty() { break }
    }
    RootCerts::new_with_certs(&certs)
}

impl Transport for HttpTransport {
    fn get(&self, req: &Request) -> Outcome {
        let o = self.get_inner(req);
        let res = match &o { Outcome::Fresh { .. } => "200".to_string(), Outcome::NotModified => "304".into(), Outcome::Status { code, .. } => code.to_string(), Outcome::Blocked => "blocked".into(), Outcome::Failed(_) => "fail".into() };
        crate::flog::event(&["net", &crate::flog::host(&req.url), req.kind.as_str(), &res]);
        o
    }
}

impl HttpTransport {
    /// GET `url` and keep at most `cap` body bytes (a page's `<head>` for its preview
    /// image; the rest is never read). 200 only; anything else is an error.
    pub fn get_prefix(&self, url: &str, kind: crate::flog::Kind, cap: u64) -> Result<Vec<u8>, String> {
        use std::io::Read;
        let res = (|| {
            check_url(url).map_err(|e| e.to_string())?;
            let mut resp = self.agent.get(url).call().map_err(|e| e.to_string())?;
            let code = resp.status().as_u16();
            if code != 200 { return Err(code.to_string()) }
            let mut out = vec![];
            resp.body_mut().with_config().limit(u64::MAX).reader().take(cap).read_to_end(&mut out).map_err(|e| e.to_string())?;
            Ok(out)
        })();
        crate::flog::event(&["net", &crate::flog::host(url), kind.as_str(), if res.is_ok() { "200" } else { "fail" }]);
        res
    }

    /// POST a form body; 200 only, body as text (capped like a GET).
    pub fn post_form(&self, url: &str, body: &str, kind: crate::flog::Kind) -> Result<String, String> {
        let res = (|| {
            check_url(url).map_err(|e| e.to_string())?;
            let mut resp = self.agent.post(url).header("Content-Type", "application/x-www-form-urlencoded;charset=UTF-8").send(body).map_err(|e| e.to_string())?;
            let code = resp.status().as_u16();
            if code != 200 { return Err(code.to_string()) }
            let b = resp.body_mut().with_config().limit(MAX_BYTES).read_to_vec().map_err(|e| e.to_string())?;
            Ok(String::from_utf8_lossy(&b).into_owned())
        })();
        crate::flog::event(&["net", &crate::flog::host(url), kind.as_str(), if res.is_ok() { "200" } else { "fail" }]);
        res
    }

    fn get_inner(&self, req: &Request) -> Outcome {
        if check_url(&req.url).is_err() { return Outcome::Failed(Refused::NotHttps.to_string()) }
        let mut r = self.agent.get(&req.url);
        if let Some(e) = &req.if_none_match { r = r.header("If-None-Match", e) }
        if let Some(m) = &req.if_modified_since { r = r.header("If-Modified-Since", m) }
        let mut resp = match r.call() { Ok(x) => x, Err(e) => return Outcome::Failed(e.to_string()) };
        let h = |n: &str| resp.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
        let retry_after = h("retry-after").as_deref().and_then(parse_retry_after);
        let code = resp.status().as_u16();
        if code != 200 && code != 304 && is_challenge(h("cf-mitigated").as_deref()) { return Outcome::Blocked }
        match code {
            304 => Outcome::NotModified,
            200 => {
                let (etag, last_modified) = (h("etag"), h("last-modified"));
                match resp.body_mut().with_config().limit(MAX_BYTES).read_to_vec() {
                    Ok(body) => Outcome::Fresh { body, etag, last_modified, retry_after },
                    Err(ureq::Error::BodyExceedsLimit(_)) => Outcome::Failed(TOO_BIG_MSG.into()),
                    Err(e) => Outcome::Failed(e.to_string()),
                }
            }
            _ => Outcome::Status { code, retry_after },
        }
    }
}
