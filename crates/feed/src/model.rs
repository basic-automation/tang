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
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Subscriptions {
    #[serde(default, rename = "feed")]
    pub feeds: Vec<Subscription>,
}

impl Subscriptions {
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> { toml::from_str(s) }
    pub fn to_toml(&self) -> String { toml::to_string(self).expect("serialisable") }
}
