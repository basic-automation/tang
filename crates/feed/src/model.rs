use serde::{Deserialize, Serialize};

/// A feed the user follows; mirrored to TOML so config export carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub muted: bool,
    /// Minimum seconds between periodic refreshes for this feed (0 = job default).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub refresh_floor_secs: i64,
    #[serde(default, skip_serializing_if = "OpenIn::is_default")]
    pub open_in: OpenIn,
    /// −2 … +2; used by For you.
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub priority: i8,
    /// Curated or Git list this feed came from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
}

fn is_zero(v: &i64) -> bool { *v == 0 }
fn is_zero_i(v: &i8) -> bool { *v == 0 }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpenIn { #[default] Reader, Browser }
impl OpenIn { fn is_default(&self) -> bool { *self == OpenIn::Reader } }

impl Subscription {
    pub fn new(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self { url: url.into(), title: title.into(), tags: vec![], muted: false, refresh_floor_secs: 0, open_in: OpenIn::Reader, priority: 0, list: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub feed_url: String,
    /// Stable dedupe key: GUID, else link, else hash(title + date).
    pub key: String,
    pub title: String,
    pub link: Option<String>,
    /// Unix seconds; None when the feed gave no parseable date.
    pub published: Option<i64>,
    pub summary: Option<String>,
    pub thumbnail: Option<String>,
    /// Feed-provided `<category>` tags.
    pub categories: Vec<String>,
    /// Full HTML content when the feed carries it (reader uses it before fetching the page).
    pub content: Option<String>,
    /// Word count of content (or summary) — the read-ratio denominator.
    pub words: u32,
    /// Who wrote it (feed author, never an aggregator's submitter); None when unknown.
    pub author: Option<String>,
}

/// A followed OPML list (built-in curated repo or the user's own Git/OPML URL).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListSource {
    pub id: String,
    pub name: String,
    /// Direct OPML URL(s) (raw file URLs).
    pub opml_urls: Vec<String>,
    #[serde(default)]
    pub keep_in_sync: bool,
    /// Feed URLs already offered, so sync only proposes new ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Subscriptions {
    #[serde(default, rename = "feed")]
    pub feeds: Vec<Subscription>,
    #[serde(default, rename = "list", skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<ListSource>,
}

impl Subscriptions {
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> { toml::from_str(s) }
    pub fn to_toml(&self) -> String { toml::to_string(self).expect("serialisable") }
}
