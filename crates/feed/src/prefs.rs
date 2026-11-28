//! Per-device feed preferences, kept in the store's kv table (not exported with config).
use crate::rank::{Algorithm, Weights};
use crate::signals::Speed;
use crate::store::Store;
use crate::tags::TagWeights;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub algorithm: Algorithm,
    pub weights: Weights,
    pub tag_weights: TagWeights,
    pub speed: Speed,
    /// Mark items read when they scroll past in the list.
    pub mark_read_on_scroll: bool,
    /// Rules files by name → TOML source.
    pub rules: std::collections::BTreeMap<String, String>,
    /// Rhai scripts by name → source.
    pub scripts: std::collections::BTreeMap<String, String>,
    /// Smart topics opted in (the model is downloaded; the charging job embeds).
    pub smart_topics: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { algorithm: Algorithm::Latest, weights: Weights::default(), tag_weights: TagWeights::default(), speed: Speed::default(), mark_read_on_scroll: true, rules: Default::default(), scripts: Default::default(), smart_topics: false }
    }
}

const KEY: &str = "prefs";

impl Prefs {
    pub fn load(s: &Store) -> Self { s.kv(KEY).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default() }
    pub fn save(&self, s: &Store) -> rusqlite::Result<()> { s.set_kv(KEY, &serde_json::to_string(self).unwrap()) }
}
