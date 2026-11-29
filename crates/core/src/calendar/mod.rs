//! Calendars from many places (docs/design/calendars.md): device calendars via
//! CalendarContract, plus ICS links (Proton, iCloud/Fastmail/Nextcloud share
//! links, any webcal). Parsing, recurrence, zones, merge and prefs live here,
//! platform-free; the Android bridge fetches and stores secrets.

pub mod ics;
pub mod merge;
pub mod rrule;
pub mod time;
pub mod zones;

use serde::{Deserialize, Serialize};

pub use merge::{merge, next_event, Instance, Merged};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider { Proton, Google, Microsoft, Icloud, Fastmail, Nextcloud, Samsung, Other }

/// How a provider gets onto the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    /// Already synced by an Android account; nothing to paste.
    Device,
    /// DAVx⁵ (full sync) or a read-only ICS link.
    DavOrLink,
    /// ICS link only.
    Link,
}

impl Provider {
    pub const ALL: [Provider; 8] = [Provider::Proton, Provider::Google, Provider::Microsoft, Provider::Icloud, Provider::Fastmail, Provider::Nextcloud, Provider::Samsung, Provider::Other];
    pub fn label(self) -> &'static str {
        match self {
            Provider::Proton => "Proton Calendar",
            Provider::Google => "Google",
            Provider::Microsoft => "Outlook · Exchange · 365",
            Provider::Icloud => "iCloud",
            Provider::Fastmail => "Fastmail",
            Provider::Nextcloud => "Nextcloud · CalDAV",
            Provider::Samsung => "Samsung",
            Provider::Other => "Any ICS / webcal link",
        }
    }
    pub fn path(self) -> Path {
        match self {
            Provider::Google | Provider::Microsoft | Provider::Samsung => Path::Device,
            Provider::Icloud | Provider::Fastmail | Provider::Nextcloud => Path::DavOrLink,
            Provider::Proton | Provider::Other => Path::Link,
        }
    }
    /// Steps shown on the provider sheet (Tang voice).
    pub fn how(self) -> &'static str {
        match self {
            Provider::Proton => "Proton keeps your calendar end-to-end encrypted, so there's no direct hookup. In Proton Calendar: Settings → Calendars → Share via link → Full view, copy it and paste it here. Heads up: anyone with that link can read the calendar. Tang locks it in the Keystore and keeps it on this phone.",
            Provider::Google => "Already on your phone? Then it's already in the gang. Add the Google account in Android Settings → Passwords & accounts, and its calendars land below.",
            Provider::Microsoft => "Add the Exchange / Microsoft 365 account in Android Settings, or in Outlook turn on Settings → account → Sync calendars. Then it hangs right below.",
            Provider::Samsung => "Samsung Calendar syncs into the phone's calendar. Sign in to your Samsung account and the calendars hang below.",
            Provider::Icloud => "Full sync: DAVx⁵ with an Apple app password (best bang). Or in iCloud Calendar share it as a Public Calendar and paste that link — read-only, anyone with it can peek.",
            Provider::Fastmail => "Full sync: DAVx⁵ with a Fastmail app password. Or Settings → Calendars → Share → copy the ICS link and paste it here.",
            Provider::Nextcloud => "Full sync: DAVx⁵ with a Nextcloud app password. Or Calendar → ⋯ → Share link → copy the subscription link and paste it here.",
            Provider::Other => "Paste any https or webcal ICS link — school, team, holidays, the whole shebang.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SourceKind {
    /// A CalendarContract calendar.
    Device { calendar_id: i64, #[serde(default)] account: String },
    /// An ICS link; the URL itself lives encrypted in the Android Keystore box.
    Ics { provider: Provider },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    /// 0xRRGGBB.
    #[serde(default)]
    pub colour: u32,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(flatten)]
    pub kind: SourceKind,
}

fn yes() -> bool { true }
fn six() -> u8 { 6 }

pub const REFRESH_CHOICES: [u8; 4] = [3, 6, 12, 24];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalendarPrefs {
    #[serde(default)]
    pub sources: Vec<Source>,
    /// ICS refresh period in hours (JobScheduler, unmetered).
    #[serde(default = "six")]
    pub refresh_h: u8,
}

impl Default for CalendarPrefs {
    fn default() -> Self { CalendarPrefs { sources: vec![], refresh_h: 6 } }
}

impl CalendarPrefs {
    pub fn load(path: &std::path::Path) -> CalendarPrefs {
        std::fs::read_to_string(path).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        let s = toml::to_string(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, s)?;
        std::fs::rename(tmp, path)
    }
    pub fn device_id(calendar_id: i64) -> String { format!("dev-{calendar_id}") }

    /// Reconcile with the phone's calendar list: add new ones (enabled), keep
    /// toggles, drop vanished ones. `(id, name, account, colour)`.
    pub fn sync_device(&mut self, device: &[(i64, String, String, u32)]) {
        self.sources.retain(|s| match s.kind { SourceKind::Device { calendar_id, .. } => device.iter().any(|d| d.0 == calendar_id), _ => true });
        for (id, name, account, colour) in device {
            match self.sources.iter_mut().find(|s| matches!(s.kind, SourceKind::Device { calendar_id, .. } if calendar_id == *id)) {
                Some(s) => { s.name = name.clone(); if let SourceKind::Device { account: a, .. } = &mut s.kind { *a = account.clone() } }
                None => self.sources.push(Source { id: Self::device_id(*id), name: name.clone(), colour: *colour, enabled: true, kind: SourceKind::Device { calendar_id: *id, account: account.clone() } }),
            }
        }
    }

    pub fn hidden_device_ids(&self) -> Vec<i64> {
        self.sources.iter().filter(|s| !s.enabled).filter_map(|s| match s.kind { SourceKind::Device { calendar_id, .. } => Some(calendar_id), _ => None }).collect()
    }

    pub fn links(&self) -> impl Iterator<Item = &Source> { self.sources.iter().filter(|s| matches!(s.kind, SourceKind::Ics { .. })) }

    /// Fresh id for a new link ("ics-1", "ics-2", …).
    pub fn new_link_id(&self) -> String {
        (1..).map(|n| format!("ics-{n}")).find(|id| !self.sources.iter().any(|s| &s.id == id)).unwrap()
    }
}

/// Palette for new links (cycled), readable on light and dark.
pub const LINK_COLOURS: [u32; 6] = [0x6D4AFF, 0xE8710A, 0x1A73E8, 0x188038, 0xD93025, 0x9334E6];

/// `webcal://` → `https://`; only https is allowed (secret URLs never go in clear).
pub fn normalize_url(raw: &str) -> Result<String, &'static str> {
    let u = raw.trim();
    let u = if let Some(r) = u.strip_prefix("webcal://").or_else(|| u.strip_prefix("webcals://")) { format!("https://{r}") } else { u.to_string() };
    if u.starts_with("http://") { return Err("That link's plain http. Only https links hang here.") }
    if !u.starts_with("https://") || u.len() < 12 || u.contains(char::is_whitespace) { return Err("That ain't a link. Paste the whole https or webcal thang.") }
    Ok(u)
}

/// Parse + expand one ICS file into merge instances for `source`.
pub fn ics_instances(source: &str, text: &str, zones: &zones::Zones, from_utc: i64, to_utc: i64) -> (Option<String>, Vec<Instance>) {
    let cal = ics::parse(text);
    let occ = ics::expand(&cal, zones, from_utc, to_utc, 500);
    (cal.name.clone(), occ.into_iter().map(|o| Instance {
        source: source.to_string(), uid: o.uid, title: o.title, location: o.location,
        start_utc: o.start_utc, end_utc: o.end_utc, all_day: o.all_day, event_id: None,
    }).collect())
}

/// Count line for a source row ("12 thangs this week").
pub fn count_line(n: usize) -> String {
    match n { 0 => "Nothin' this week — quiet gang".into(), 1 => "1 thang this week".into(), n => format!("{n} thangs this week") }
}
