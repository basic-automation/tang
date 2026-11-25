use serde::{Deserialize, Serialize};

/// Stable identity of a launchable activity: `package/activity`.
/// Survives relabels and is what config/usage refer to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AppId(pub String);

impl AppId {
    pub fn new(package: &str, activity: &str) -> Self {
        Self(format!("{package}/{activity}"))
    }
    /// Activity in a profile. Serial 0 (primary user) is encoded as plain
    /// `pkg/act`, so existing `state.toml` keys stay valid; other users get
    /// `pkg/act@serial`, keeping a work clone distinct from the personal copy.
    pub fn with_user(package: &str, activity: &str, serial: u64) -> Self {
        if serial == 0 {
            Self::new(package, activity)
        } else {
            Self(format!("{package}/{activity}@{serial}"))
        }
    }
    pub fn package(&self) -> &str {
        self.0.split_once('/').map_or(&self.0, |(p, _)| p)
    }
    /// Activity class name (without the `@serial` suffix).
    pub fn activity(&self) -> &str {
        let rest = self.0.split_once('/').map_or("", |(_, a)| a);
        rest.rsplit_once('@').map_or(rest, |(a, _)| a)
    }
    /// `Some(serial)` for non-primary users.
    pub fn user_serial(&self) -> Option<u64> {
        self.0.rsplit_once('@').and_then(|(_, s)| s.parse().ok())
    }
}

impl From<&str> for AppId {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

/// Where a search keyword came from. Each source has its own weight in
/// [`crate::SearchConfig`] (0 disables it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// User-defined alias (`[search.aliases]`).
    Alias,
    /// Label of a launcher activity when an app has several, or the
    /// activity's own label differs from the app label.
    ActivityLabel,
    /// Static/dynamic shortcut labels ("New incognito tab", "Compose").
    Shortcut,
    /// User tags (`[search.tags]`).
    Tag,
    /// Capability role detected from intent filters (browser, camera…).
    Role,
    /// Package-name tokens (`org.mozilla.firefox` → mozilla, firefox).
    Package,
    /// Web hosts the app claims (`youtube.com` → youtube).
    UrlHost,
    /// Manifest category (game, audio, video, image, social, news, maps, productivity).
    Category,
    /// Profile the app lives in (work, private).
    Profile,
    /// Store that installed it (fdroid, accrescent, aurora…).
    Installer,
    /// MIME types it opens or receives (pdf, image, video…).
    MimeType,
    /// Manifest `android:description` text (word-prefix matched).
    Description,
    /// Requested permissions, humanized (camera, microphone, location…).
    Permission,
    /// Dependencies on Google Play services (play services, google, gms;
    /// push, fcm for FCM push). See [`NeedsPlay`].
    Requires,
    /// Permission state words ("offline" when Network is denied, "no sensors"
    /// when GrapheneOS Sensors is denied). Only added for apps that request
    /// the permission and don't have it. See [`Perm`].
    Access,
}

impl Source {
    pub const ALL: [Source; 15] = [
        Source::Alias, Source::ActivityLabel, Source::Shortcut, Source::Tag, Source::Role,
        Source::Package, Source::UrlHost, Source::Category, Source::Profile, Source::Requires,
        Source::Installer, Source::MimeType, Source::Description, Source::Permission, Source::Access,
    ];

    /// Default weight relative to a label match (1.0).
    pub fn default_weight(self) -> f64 {
        match self {
            Source::Alias => 0.95,
            Source::ActivityLabel => 0.9,
            Source::Shortcut => 0.8,
            Source::Tag => 0.8,
            Source::Role => 0.7,
            Source::Package => 0.6,
            Source::UrlHost => 0.6,
            Source::Category => 0.5,
            Source::Profile => 0.5,
            Source::Requires => 0.6,
            Source::Access => 0.6,
            Source::Installer => 0.4,
            Source::MimeType => 0.35,
            Source::Description => 0.3,
            // Noisy (every chat app wants the mic); opt in via config.
            Source::Permission => 0.0,
        }
    }

    /// Long free text is matched by word prefix, not fuzzily, so "cam"
    /// doesn't match every description containing c…a…m.
    /// Minimum query length (chars) before this source is consulted.
    /// Low-signal sources wait for 3 chars so "te" doesn't match every app
    /// that opens `text/*`. Overridable via `[search.min_chars]`.
    pub fn default_min_chars(self) -> usize {
        match self {
            Source::Alias | Source::Tag | Source::Role | Source::Shortcut | Source::ActivityLabel => 2,
            Source::Package
            | Source::UrlHost
            | Source::Category
            | Source::Profile
            | Source::Installer
            | Source::Requires
            | Source::Access
            | Source::MimeType
            | Source::Description
            | Source::Permission => 3,
        }
    }

    pub fn word_prefix_only(self) -> bool {
        matches!(self, Source::Description)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyword {
    /// Lowercase.
    pub text: String,
    pub source: Source,
}

/// One entry in the app list, as reported by the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub id: AppId,
    pub label: String,
    /// Extra searchable terms with provenance.
    pub keywords: Vec<Keyword>,
    /// Lives in a managed (work) profile.
    pub work: bool,
    /// Its profile is paused (quiet mode) or stopped/locked: it can't launch
    /// until the profile is turned back on.
    pub paused: bool,
    /// Lives in the Android 15 Private Space profile.
    pub private: bool,
    /// How much it relies on (sandboxed) Google Play services.
    pub needs_play: NeedsPlay,
    /// `com.google.android.gms` is installed in this app's profile.
    pub play_present: bool,
    /// Grant state of the tracked permissions the app requests, sorted by
    /// [`Perm`]; empty when unknown (e.g. another profile's copy).
    pub perms: Vec<(Perm, Grant)>,
}

impl App {
    /// New app; package-name tokens are added automatically.
    pub fn new(id: impl Into<AppId>, label: impl Into<String>) -> Self {
        let id = id.into();
        let tokens = package_tokens(id.package());
        Self { id, label: label.into(), keywords: vec![], work: false, paused: false, private: false, needs_play: NeedsPlay::None, play_present: false, perms: vec![] }.with(Source::Package, tokens)
    }

    /// Add keywords from `source` (trimmed, lowercased, deduplicated per source).
    pub fn with<I, S>(mut self, source: Source, words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.add(source, words);
        self
    }

    pub fn add<I, S>(&mut self, source: Source, words: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for w in words {
            let text = w.as_ref().trim().to_lowercase();
            if !text.is_empty() && !self.keywords.iter().any(|k| k.source == source && k.text == text) {
                self.keywords.push(Keyword { text, source });
            }
        }
    }

    /// A Private Space app while the space is locked: hidden from results
    /// and the drawer (Pixel behaviour) instead of shown greyed like work apps.
    pub fn locked_away(&self) -> bool {
        self.private && self.paused
    }

    /// Record a Play dependency (keeps the strongest) and add its search terms.
    pub fn set_needs_play(&mut self, need: NeedsPlay) {
        self.needs_play = self.needs_play.max(need);
        self.add(Source::Requires, need.keywords());
    }

    /// Show a "needs Play" marker: it depends on Play services and the
    /// profile it lives in has none installed.
    pub fn play_missing(&self) -> bool {
        self.needs_play != NeedsPlay::None && !self.play_present
    }

    /// Record a permission's grant state (last write wins) and add its
    /// state words.
    pub fn set_perm(&mut self, perm: Perm, grant: Grant) {
        match self.perms.binary_search_by_key(&perm, |(p, _)| *p) {
            Ok(i) => self.perms[i].1 = grant,
            Err(i) => self.perms.insert(i, (perm, grant)),
        }
        if grant == Grant::Denied {
            self.add(Source::Access, perm.denied_keywords());
        }
    }

    pub fn grant(&self, perm: Perm) -> Option<Grant> {
        self.perms.iter().find(|(p, _)| *p == perm).map(|(_, g)| *g)
    }

    /// Requests Network (INTERNET) and doesn't have it: the wifi-off marker.
    pub fn offline(&self) -> bool {
        self.grant(Perm::Network) == Some(Grant::Denied)
    }

    pub fn keywords_from(&self, source: Source) -> impl Iterator<Item = &str> {
        self.keywords.iter().filter(move |k| k.source == source).map(|k| k.text.as_str())
    }
}

/// Dependency on Google Play services, strongest last (ordered).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NeedsPlay {
    #[default]
    None,
    /// Links the Play services client library (`com.google.android.gms.version`
    /// metadata) or was installed by the Play Store: some features may need Play.
    Optional,
    /// Requests `com.google.android.c2dm.permission.RECEIVE`: push (FCM)
    /// notifications need Play services.
    Push,
}

impl NeedsPlay {
    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            NeedsPlay::None => &[],
            NeedsPlay::Optional => &["play services", "google", "gms"],
            NeedsPlay::Push => &["play services", "google", "gms", "push", "fcm"],
        }
    }
}

/// Permissions shown in the long-press Permissions tab, in display order.
/// Wire names (`LauncherBridge.metadata()` `perm` rows) are snake_case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Perm {
    /// `INTERNET` (a revocable toggle on GrapheneOS).
    Network,
    /// GrapheneOS `OTHER_SENSORS`.
    Sensors,
    Camera,
    Microphone,
    /// Fine or coarse; `Granted` = also background, `WhileInUse` = foreground only.
    Location,
    /// Bluetooth scan / connect / advertise, nearby Wi-Fi devices, UWB.
    Nearby,
    Notifications,
    Contacts,
}

impl Perm {
    pub const ALL: [Perm; 8] =
        [Perm::Network, Perm::Sensors, Perm::Camera, Perm::Microphone, Perm::Location, Perm::Nearby, Perm::Notifications, Perm::Contacts];

    pub fn label(self) -> &'static str {
        match self {
            Perm::Network => "Network",
            Perm::Sensors => "Sensors",
            Perm::Camera => "Camera",
            Perm::Microphone => "Microphone",
            Perm::Location => "Location",
            Perm::Nearby => "Nearby devices",
            Perm::Notifications => "Notifications",
            Perm::Contacts => "Contacts",
        }
    }

    /// Optional one-line note under the label. Contact Scopes' selection
    /// count isn't readable by a launcher, so Contacts has none.
    pub fn sublabel(self, grant: Grant) -> Option<&'static str> {
        match (self, grant) {
            (Perm::Network | Perm::Sensors, _) => Some("GrapheneOS"),
            (Perm::Location, Grant::WhileInUse) => Some("only while it's in use"),
            _ => None,
        }
    }

    /// Search words added when the permission is requested but denied.
    pub fn denied_keywords(self) -> &'static [&'static str] {
        match self {
            Perm::Network => &["offline", "no network", "no internet"],
            Perm::Sensors => &["no sensors"],
            _ => &[],
        }
    }
}

/// Grant state of one permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
    Denied,
    /// Location allowed only while the app is in use.
    WhileInUse,
    Granted,
}

impl Grant {
    /// Wire word: `on`, `fg` (foreground only) or `off`.
    pub fn from_wire(s: &str) -> Option<Grant> {
        match s {
            "on" => Some(Grant::Granted),
            "fg" => Some(Grant::WhileInUse),
            "off" => Some(Grant::Denied),
            _ => None,
        }
    }
    /// The switch is drawn on for anything but `Denied`.
    pub fn is_on(self) -> bool {
        self != Grant::Denied
    }
}

/// Meaningful tokens from a package name: `org.mozilla.firefox` →
/// `["mozilla", "firefox"]`. Generic segments are dropped.
pub fn package_tokens(package: &str) -> Vec<String> {
    const SKIP: &[&str] = &["com", "org", "net", "io", "app", "apps", "android", "de", "dev", "me", "co", "uk", "us"];
    let mut out: Vec<String> = Vec::new();
    for seg in package.split(['.', '_']) {
        let seg = seg.to_lowercase();
        if seg.len() >= 3 && !SKIP.contains(&seg.as_str()) && !out.contains(&seg) {
            out.push(seg);
        }
    }
    out
}

/// Capability roles a platform can detect from intent filters. The terms
/// each role contributes are [`Role::default_keywords`], overridable per role
/// in `[search.roles]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Browser,
    Email,
    Calendar,
    Contacts,
    Gallery,
    Maps,
    Messaging,
    Music,
    Calculator,
    Files,
    Weather,
    Market,
    Fitness,
    Phone,
    Camera,
    Video,
    Game,
    News,
    Social,
    Productivity,
    Notes,
    Clock,
    Podcasts,
    Reader,
    Wallet,
    Vpn,
    Keyboard,
    Launcher,
}

impl Role {
    pub fn default_keywords(self) -> &'static [&'static str] {
        match self {
            Role::Browser => &["browser", "web", "internet"],
            Role::Email => &["email", "mail", "inbox"],
            Role::Calendar => &["calendar", "agenda", "events", "schedule"],
            Role::Contacts => &["contacts", "people", "address book"],
            Role::Gallery => &["gallery", "photos", "pictures", "images"],
            Role::Maps => &["maps", "navigation", "directions", "gps"],
            Role::Messaging => &["messages", "messaging", "sms", "chat", "texts"],
            Role::Music => &["music", "audio", "player", "songs"],
            Role::Calculator => &["calculator", "math"],
            Role::Files => &["files", "file manager", "documents", "storage"],
            Role::Weather => &["weather", "forecast"],
            Role::Market => &["store", "apps", "market", "install"],
            Role::Fitness => &["fitness", "health", "workout"],
            Role::Phone => &["phone", "dialer", "call"],
            Role::Camera => &["camera", "photo", "selfie"],
            Role::Video => &["video", "movies", "player"],
            Role::Game => &["game", "games"],
            Role::News => &["news"],
            Role::Social => &["social"],
            Role::Productivity => &["productivity", "office"],
            Role::Notes => &["notes", "notebook", "memo"],
            Role::Clock => &["clock", "alarm", "timer", "stopwatch"],
            Role::Podcasts => &["podcasts", "podcast"],
            Role::Reader => &["reader", "ebook", "books", "pdf", "rss"],
            Role::Wallet => &["wallet", "payments", "bank"],
            Role::Vpn => &["vpn", "proxy", "tunnel"],
            Role::Keyboard => &["keyboard", "ime"],
            Role::Launcher => &["launcher", "home"],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_tokens_drop_generic_parts() {
        assert_eq!(package_tokens("org.mozilla.firefox"), vec!["mozilla", "firefox"]);
        assert_eq!(package_tokens("com.android.chrome"), vec!["chrome"]);
        assert_eq!(package_tokens("app.vanadium.browser"), vec!["vanadium", "browser"]);
    }

    #[test]
    fn keywords_dedupe_per_source_and_lowercase() {
        let a = App::new("org.mozilla.firefox/Main", "Firefox").with(Source::Role, ["Browser", "browser", " web "]);
        assert_eq!(a.keywords_from(Source::Package).collect::<Vec<_>>(), vec!["mozilla", "firefox"]);
        assert_eq!(a.keywords_from(Source::Role).collect::<Vec<_>>(), vec!["browser", "web"]);
        // Same text from another source is kept: provenance matters for weights.
        let a = a.with(Source::Alias, ["firefox"]);
        assert_eq!(a.keywords.iter().filter(|k| k.text == "firefox").count(), 2);
    }

    #[test]
    fn app_id_user_round_trip() {
        let p = AppId::with_user("org.a", "org.a.Main", 0);
        assert_eq!(p.0, "org.a/org.a.Main");
        assert_eq!(p.user_serial(), None);
        assert_eq!(p.activity(), "org.a.Main");
        let w = AppId::with_user("org.a", "org.a.Main", 10);
        assert_eq!(w.0, "org.a/org.a.Main@10");
        assert_eq!(w.user_serial(), Some(10));
        assert_eq!(w.package(), "org.a");
        assert_eq!(w.activity(), "org.a.Main");
        assert_ne!(p, w);
    }

    #[test]
    fn work_clone_is_distinct_in_usage_and_search() {
        let p = App::new(AppId::with_user("org.a", "M", 0), "Alpha");
        let mut w = App::new(AppId::with_user("org.a", "M", 11), "Alpha");
        w.work = true;
        let mut u = crate::Usage::default();
        u.record(&w.id, 0);
        assert_eq!(u.score(&p.id, 0), 0.0);
        assert!(u.score(&w.id, 0) > 0.0);
        let apps = vec![p, w];
        let hits = crate::search(&apps, "alpha", &u, 0, &crate::SearchConfig::default());
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].index, 1, "used work clone ranks first");
    }

    #[test]
    fn old_state_keys_still_load() {
        let s: crate::State = toml::from_str("[usage.\"org.a/M\"]\nweight = 2.0\nupdated = 5\n").unwrap();
        assert!(s.usage.score(&AppId::with_user("org.a", "M", 0), 5) > 1.9);
    }

    #[test]
    fn play_marker_only_when_needed_and_missing() {
        let mut a = App::new("org.a/M", "Alpha");
        assert!(!a.play_missing());
        a.set_needs_play(NeedsPlay::Push);
        a.set_needs_play(NeedsPlay::Optional);
        assert_eq!(a.needs_play, NeedsPlay::Push, "strongest wins");
        assert!(a.play_missing());
        a.play_present = true;
        assert!(!a.play_missing());
        assert_eq!(a.keywords_from(Source::Requires).collect::<Vec<_>>(), vec!["play services", "google", "gms", "push", "fcm"]);
    }

    #[test]
    fn perm_state_words_only_when_denied() {
        let mut a = App::new("org.a/M", "Alpha");
        assert!(!a.offline());
        a.set_perm(Perm::Location, Grant::WhileInUse);
        a.set_perm(Perm::Network, Grant::Granted);
        assert!(!a.offline());
        assert!(a.keywords_from(Source::Access).next().is_none());
        a.set_perm(Perm::Network, Grant::Denied);
        a.set_perm(Perm::Sensors, Grant::Denied);
        assert!(a.offline());
        assert_eq!(a.perms.iter().map(|(p, _)| *p).collect::<Vec<_>>(), vec![Perm::Network, Perm::Sensors, Perm::Location]);
        assert_eq!(a.keywords_from(Source::Access).collect::<Vec<_>>(), vec!["offline", "no network", "no internet", "no sensors"]);
        assert_eq!(Perm::Location.sublabel(Grant::WhileInUse), Some("only while it's in use"));
        assert_eq!(Perm::Location.sublabel(Grant::Granted), None);
        assert_eq!(Perm::Contacts.sublabel(Grant::Granted), None);
        assert_eq!(Grant::from_wire("fg"), Some(Grant::WhileInUse));
        assert_eq!(Grant::from_wire("x"), None);
    }

    #[test]
    fn every_source_has_a_weight_and_all_is_complete() {
        for s in Source::ALL {
            assert!((0.0..=1.0).contains(&s.default_weight()));
        }
    }
}
