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
    /// Which provider an Android account type (CalendarContract ACCOUNT_TYPE)
    /// belongs to, for the device-synced path. None for anything else
    /// (DAVx⁵, local, unknown).
    pub fn from_account_type(t: &str) -> Option<Provider> {
        let t = t.trim().to_ascii_lowercase();
        if t == "com.google" || t.starts_with("com.google.") && !t.contains("exchange") { return Some(Provider::Google) }
        if t.contains("exchange") || t.starts_with("com.microsoft.") || t.split('.').any(|seg| seg == "eas") || t.contains("outlook") { return Some(Provider::Microsoft) }
        if t.starts_with("com.osp.app.signin") || t.starts_with("com.samsung.") { return Some(Provider::Samsung) }
        None
    }
    /// The picker's one-line hint, from what the phone actually syncs.
    /// `granted`: calendar permission; `synced`: providers with at least one
    /// visible device calendar, or None while the first read is in flight.
    pub fn pick_hint(self, granted: bool, synced: Option<&[Provider]>) -> &'static str {
        match self.path() {
            Path::Device if !granted => "Needs calendar permission first, then it hangs",
            Path::Device if synced.is_none() => "Checkin' this phone's accounts, hang",
            Path::Device if synced.is_some_and(|s| s.contains(&self)) => "Already synced on this phone thang",
            Path::Device => "Not synced yet — add the account in Settings, bang",
            Path::DavOrLink => "DAVx⁵ or a share link, your bang",
            Path::Link => "Paste a share link, bang",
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
    /// An imported .ics file: a snapshot copied into the cache once, never
    /// refreshed (no URL, nothing in the Keystore).
    File,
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

    /// Imported files.
    pub fn files(&self) -> impl Iterator<Item = &Source> { self.sources.iter().filter(|s| matches!(s.kind, SourceKind::File)) }

    /// Everything read from `calendars/<id>.ics`: links and imported files.
    pub fn cached(&self) -> impl Iterator<Item = &Source> { self.sources.iter().filter(|s| matches!(s.kind, SourceKind::Ics { .. } | SourceKind::File)) }

    /// Fresh id for an imported file ("file-1", "file-2", …).
    pub fn new_file_id(&self) -> String {
        (1..).map(|n| format!("file-{n}")).find(|id| !self.sources.iter().any(|s| &s.id == id)).unwrap()
    }

    /// Adopt the import inbox (`calendars/inbox.ics`, written by the picker or
    /// "Open with Tang"): check it is a calendar, move it to `<id>.ics` and add
    /// a File source named after the calendar (else the file name). The inbox
    /// is gone afterwards either way. Ok((id, events)) or a literal reason.
    pub fn adopt_inbox(&mut self, dir: &std::path::Path, file_name: &str) -> Option<Result<(String, usize), &'static str>> {
        let inbox = dir.join(INBOX);
        let text = std::fs::read_to_string(&inbox).ok()?;
        let _ = std::fs::remove_file(dir.join(INBOX_NAME));
        let cal = ics::parse(&text);
        if !text.contains("BEGIN:VCALENDAR") {
            let _ = std::fs::remove_file(&inbox);
            return Some(Err("That file isn't a calendar (.ics)."));
        }
        // Same bytes as a file already imported: keep the one we have.
        if self.files().any(|f| std::fs::read_to_string(dir.join(format!("{}.ics", f.id))).is_ok_and(|t| t == text)) {
            let _ = std::fs::remove_file(&inbox);
            return Some(Err(DUPLICATE));
        }
        let id = self.new_file_id();
        if std::fs::rename(&inbox, dir.join(format!("{id}.ics"))).is_err() {
            let _ = std::fs::remove_file(&inbox);
            return Some(Err("Couldn't save the file."));
        }
        let stem = file_name.trim().trim_end_matches(".ics").trim_end_matches(".ICS").trim();
        let name = cal.name.clone().filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| if stem.is_empty() { "Imported calendar".into() } else { stem.to_string() });
        let colour = LINK_COLOURS[self.cached().count() % LINK_COLOURS.len()];
        self.sources.push(Source { id: id.clone(), name, colour, enabled: true, kind: SourceKind::File });
        Some(Ok((id, cal.events.len())))
    }
}

/// Import inbox in `files/calendars/`: the copied file, and its display name.
pub const INBOX: &str = "inbox.ics";
pub const INBOX_NAME: &str = "inbox.name";
/// Message when the imported file matches one already in the gang, byte for byte.
pub const DUPLICATE: &str = "Already in the gang — that exact file's imported.";

impl CalendarPrefs {

    /// Fresh id for a new link ("ics-1", "ics-2", …).
    pub fn new_link_id(&self) -> String {
        (1..).map(|n| format!("ics-{n}")).find(|id| !self.sources.iter().any(|s| &s.id == id)).unwrap()
    }
}

/// Palette for new links (cycled), readable on light and dark.
pub const LINK_COLOURS: [u32; 6] = [0x6D4AFF, 0xE8710A, 0x1A73E8, 0x188038, 0xD93025, 0x9334E6];
/// Literal names for [`LINK_COLOURS`] (screen-reader labels on the picker).
pub const LINK_COLOUR_NAMES: [&str; 6] = ["Indigo", "Orange", "Blue", "Green", "Red", "Purple"];

impl CalendarPrefs {
    /// Rename a source; blank names are ignored. True when it changed.
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let n = name.trim();
        match self.sources.iter_mut().find(|s| s.id == id) {
            Some(s) if !n.is_empty() && s.name != n => { s.name = n.to_string(); true }
            _ => false,
        }
    }
    /// Set a source's dot colour (0xRRGGBB). True when it changed.
    pub fn recolour(&mut self, id: &str, colour: u32) -> bool {
        match self.sources.iter_mut().find(|s| s.id == id) {
            Some(s) if s.colour != colour => { s.colour = colour; true }
            _ => false,
        }
    }
}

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

#[cfg(test)]
mod pick_tests {
    use super::*;

    #[test]
    fn inbox_is_adopted_once_as_a_file_source() {
        let dir = std::env::temp_dir().join(format!("tang-inbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = CalendarPrefs::default();
        assert_eq!(p.adopt_inbox(&dir, "x.ics"), None, "no inbox, nothing to do");
        std::fs::write(dir.join(INBOX), "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Soccer\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Game\r\nDTSTART:20261212T150000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n").unwrap();
        assert_eq!(p.adopt_inbox(&dir, "season.ics"), Some(Ok(("file-1".into(), 1))));
        assert!(dir.join("file-1.ics").is_file() && !dir.join(INBOX).exists());
        assert_eq!(p.sources[0].name, "Soccer");
        assert_eq!(p.sources[0].kind, SourceKind::File);
        // Named after the file when the calendar has no name; ids don't collide.
        std::fs::write(dir.join(INBOX), "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").unwrap();
        assert_eq!(p.adopt_inbox(&dir, "Holidays 2027.ics"), Some(Ok(("file-2".into(), 0))));
        assert_eq!(p.sources[1].name, "Holidays 2027");
        // The same file again: skipped, nothing added, inbox cleaned up.
        std::fs::write(dir.join(INBOX), "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").unwrap();
        assert_eq!(p.adopt_inbox(&dir, "Holidays 2027.ics"), Some(Err(DUPLICATE)));
        assert!(!dir.join(INBOX).exists() && !dir.join("file-3.ics").exists());
        assert_eq!(p.files().count(), 2);
        // Not a calendar: refused and cleaned up.
        std::fs::write(dir.join(INBOX), "hello").unwrap();
        assert_eq!(p.adopt_inbox(&dir, "notes.txt"), Some(Err("That file isn't a calendar (.ics).")));
        assert!(!dir.join(INBOX).exists());
        assert_eq!(p.cached().count(), 2);
        assert_eq!(p.links().count(), 0, "files are never fetched");
        // Round-trips through calendars.toml.
        let back: CalendarPrefs = toml::from_str(&toml::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn account_types_map() {
        assert_eq!(Provider::from_account_type("com.google"), Some(Provider::Google));
        assert_eq!(Provider::from_account_type("com.google.android.gm.exchange"), Some(Provider::Microsoft));
        assert_eq!(Provider::from_account_type("com.microsoft.office.outlook"), Some(Provider::Microsoft));
        assert_eq!(Provider::from_account_type("com.osp.app.signin"), Some(Provider::Samsung));
        assert_eq!(Provider::from_account_type("bitfire.at.davdroid"), None);
        assert_eq!(Provider::from_account_type("LOCAL"), None);
        assert_eq!(Provider::from_account_type(""), None);
        assert_eq!(Provider::from_account_type("com.android.eas"), Some(Provider::Microsoft));
        assert_eq!(Provider::from_account_type("com.example.easysync"), None);
        assert_eq!(Provider::Google.pick_hint(true, None), "Checkin' this phone's accounts, hang");
    }
    #[test]
    fn hint_follows_device_state() {
        let g = Provider::Google;
        assert_eq!(g.pick_hint(true, Some(&[Provider::Google])), "Already synced on this phone thang");
        assert!(g.pick_hint(true, Some(&[])).starts_with("Not synced"));
        assert!(g.pick_hint(true, Some(&[Provider::Samsung])).starts_with("Not synced"));
        assert!(g.pick_hint(false, Some(&[Provider::Google])).starts_with("Needs calendar permission"));
        assert_eq!(Provider::Proton.pick_hint(false, Some(&[])), "Paste a share link, bang");
        assert_eq!(Provider::Icloud.pick_hint(true, Some(&[])), "DAVx⁵ or a share link, your bang");
    }
}
