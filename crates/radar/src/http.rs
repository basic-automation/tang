//! The one network seam. Sources call `Fetch`; tests swap in a fake.

pub trait Fetch: Send + Sync {
    /// GET `url` with extra headers; Ok only for HTTP 200.
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, String>;
}

const USER_AGENT: &str = "Tang-Launcher/0.1 (weather radar)";
const CAP: u64 = 4 << 20;

/// ureq + rustls, HTTPS only, no cookies, 15 s timeout, 4 MB cap (same policy as the feed).
pub struct Http { agent: ureq::Agent }

impl Default for Http {
    fn default() -> Self {
        use ureq::tls::TlsConfig;
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .user_agent(USER_AGENT)
            .timeout_global(Some(std::time::Duration::from_secs(15)))
            .http_status_as_error(false)
            .tls_config(TlsConfig::builder().root_certs(root_certs()).build())
            .build()
            .new_agent();
        Self { agent }
    }
}

impl Fetch for Http {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, String> {
        let mut r = self.agent.get(url);
        for (k, v) in headers { r = r.header(*k, *v) }
        let mut resp = r.call().map_err(|e| e.to_string())?;
        let code = resp.status().as_u16();
        if code != 200 { return Err(format!("HTTP {code}")) }
        resp.body_mut().with_config().limit(CAP).read_to_vec().map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "android"))]
fn root_certs() -> ureq::tls::RootCerts { ureq::tls::RootCerts::PlatformVerifier }

#[cfg(target_os = "android")]
fn root_certs() -> ureq::tls::RootCerts {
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
