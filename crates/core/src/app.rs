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
}

impl Source {
    pub const ALL: [Source; 13] = [
        Source::Alias, Source::ActivityLabel, Source::Shortcut, Source::Tag, Source::Role,
        Source::Package, Source::UrlHost, Source::Category, Source::Profile, Source::Installer,
        Source::MimeType, Source::Description, Source::Permission,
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
}

impl App {
    /// New app; package-name tokens are added automatically.
    pub fn new(id: impl Into<AppId>, label: impl Into<String>) -> Self {
        let id = id.into();
        let tokens = package_tokens(id.package());
        Self { id, label: label.into(), keywords: vec![], work: false, paused: false }.with(Source::Package, tokens)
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

    pub fn keywords_from(&self, source: Source) -> impl Iterator<Item = &str> {
        self.keywords.iter().filter(move |k| k.source == source).map(|k| k.text.as_str())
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
    fn every_source_has_a_weight_and_all_is_complete() {
        for s in Source::ALL {
            assert!((0.0..=1.0).contains(&s.default_weight()));
        }
    }
}
