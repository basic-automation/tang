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
    /// Card style in the list: big photo cards (default) or compact side thumbnails.
    pub density: Density,
    /// Read aloud: voice id ("" = the phone's default offline voice).
    pub read_voice: String,
    /// Read aloud speed (1.0 = normal; the mini player writes this same value).
    pub read_rate: f32,
    /// Read aloud reads code blocks instead of skipping them with a cue.
    pub read_code: bool,
}

/// How the feed list draws its cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Density {
    /// Items with a thumbnail get the large photo card; the rest a text card.
    #[default]
    Big,
    /// Every item gets the small side-thumbnail card.
    Compact,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { algorithm: Algorithm::Latest, weights: Weights::default(), tag_weights: TagWeights::default(), speed: Speed::default(), mark_read_on_scroll: true, rules: Default::default(), scripts: Default::default(), smart_topics: false, density: Density::Big, read_voice: String::new(), read_rate: 1.0, read_code: false }
    }
}

const KEY: &str = "prefs";

impl Prefs {
    pub fn load(s: &Store) -> Self { s.kv(KEY).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default() }
    /// Feed reset "Reset learning". Audit of everything stored in `kv` (2026-11-28):
    /// the only kv key is `prefs` (this struct). Its fields:
    ///
    /// | field               | kind    | on reset                 |
    /// |---------------------|---------|--------------------------|
    /// | weights             | learned | `Weights::default()`     |
    /// | tag_weights         | learned | emptied                  |
    /// | speed               | learned | `speed.reset()`          |
    /// | algorithm           | config  | kept                     |
    /// | mark_read_on_scroll | config  | kept                     |
    /// | rules               | config  | kept                     |
    /// | scripts             | config  | kept                     |
    /// | smart_topics        | config  | kept                     |
    /// | density             | config  | kept                     |
    /// | read_voice/rate/code| config  | kept                     |
    ///
    /// kv `speak_resume` (read-aloud places, `speak::save_resume`) is position, not learning: kept.
    ///
    /// Per-item signals live in `items` columns (`Store::reset_signals`), and
    /// vectors are content embeddings, so neither is touched here.
    pub fn reset_learning(&mut self) {
        self.weights = Weights::default();
        self.tag_weights = TagWeights::default();
        self.speed.reset();
    }
    pub fn save(&self, s: &Store) -> rusqlite::Result<()> { s.set_kv(KEY, &serde_json::to_string(self).unwrap()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_learning_keeps_config() {
        let mut p = Prefs { algorithm: Algorithm::ForYou, mark_read_on_scroll: false, smart_topics: true, density: Density::Compact, ..Default::default() };
        p.scripts.insert("s".into(), "1".into());
        p.rules.insert("r".into(), "x".into());
        p.tag_weights.step("rust", 2);
        p.speed.samples.push(400.0);
        p.weights.recency = 3.0;
        let keep = p.clone();
        p.reset_learning();
        assert_eq!(p.algorithm, keep.algorithm);
        assert_eq!(p.scripts, keep.scripts);
        assert_eq!(p.rules, keep.rules);
        assert!(!p.mark_read_on_scroll && p.smart_topics);
        assert_eq!(p.density, Density::Compact);
        assert_eq!(p.tag_weights, TagWeights::default());
        assert!(p.speed.samples.is_empty());
        assert_eq!(p.weights, Weights::default());
    }

    #[test]
    fn old_prefs_load_with_big_density() {
        let p: Prefs = serde_json::from_str(r#"{"mark_read_on_scroll":false}"#).unwrap();
        assert_eq!(p.density, Density::Big);
        assert!(!p.mark_read_on_scroll);
        let c = Prefs { density: Density::Compact, ..Default::default() };
        let back: Prefs = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.density, Density::Compact);
    }
}
