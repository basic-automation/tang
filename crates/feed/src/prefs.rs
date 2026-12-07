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
    /// Reader font, theme and layout (config; kept by Reset learning).
    pub reading: Reading,
    /// Read aloud: voice id ("" = the phone's default offline voice).
    pub read_voice: String,
    /// Read aloud speed (1.0 = normal; the mini player writes this same value).
    pub read_rate: f32,
    /// Read aloud reads code blocks instead of skipping them with a cue.
    pub read_code: bool,
    /// Reader images load by themselves on mobile data too (off: they wait for a tap there).
    pub images_on_data: bool,
}

/// Reader font (docs/design/feed-reading.md). Unknown values load as `Tang` (see `lenient`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadFont {
    #[default]
    Tang,
    Serif,
    Sans,
    Hyperlegible,
    Dyslexic,
}

/// Reader theme; `Wallpaper` follows the wallpaper theme. Unknown values load as it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadTheme {
    #[default]
    Wallpaper,
    Paper,
    Sepia,
    Dusk,
    Night,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leading {
    Compact,
    #[default]
    Normal,
    Airy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Width {
    Narrow,
    #[default]
    Normal,
    Wide,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    #[serde(deserialize_with = "lenient")]
    pub font: ReadFont,
    /// Feed card title + snippet use the reading font too.
    pub cards_use_font: bool,
    #[serde(deserialize_with = "lenient")]
    pub theme: ReadTheme,
    /// Size step 0..=4 → [`Reading::SIZES`].
    pub size: u8,
    #[serde(deserialize_with = "lenient")]
    pub leading: Leading,
    #[serde(deserialize_with = "lenient")]
    pub width: Width,
}

/// Unknown values (a newer build's font, say) load as the field's default instead
/// of failing the whole prefs blob.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}

impl Default for Reading {
    fn default() -> Self { Self { font: ReadFont::Tang, cards_use_font: true, theme: ReadTheme::Wallpaper, size: 1, leading: Leading::Normal, width: Width::Normal } }
}

impl Reading {
    pub const SIZES: [f32; 5] = [14.0, 16.0, 18.0, 20.0, 22.0];
    /// Body size in dp at font scale 1 (out-of-range steps clamp).
    pub fn size_dp(&self) -> f32 { Self::SIZES[(self.size as usize).min(Self::SIZES.len() - 1)] }
    pub fn line_height(&self) -> f32 { match self.leading { Leading::Compact => 1.35, Leading::Normal => 1.5, Leading::Airy => 1.7 } }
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
        Self { algorithm: Algorithm::Latest, weights: Weights::default(), tag_weights: TagWeights::default(), speed: Speed::default(), mark_read_on_scroll: true, rules: Default::default(), scripts: Default::default(), smart_topics: false, reading: Reading::default(), density: Density::Big, read_voice: String::new(), read_rate: 1.0, read_code: false, images_on_data: false }
    }
}

const KEY: &str = "prefs";

impl Prefs {
    pub fn load(s: &Store) -> Self { s.kv(KEY).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default() }
    /// Feed reset "Reset learning". Audit of everything stored in `kv` (2026-11-28):
    /// the kv keys are `prefs` (pre per-page) and `prefs:‹page id›` (this struct). Its fields:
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
    /// | reading             | config  | kept                     |
    /// | read_voice/rate/code| config  | kept                     |
    /// | images_on_data      | config  | kept                     |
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

    /// Each Feed page has its own settings (two Feed pages can differ): kv
    /// `prefs:‹page id›`. A page never saved yet starts from the old global
    /// `prefs` (pre per-page builds), else defaults.
    pub fn load_for(s: &Store, page: &str) -> Self {
        s.kv(&page_key(page)).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_else(|| Self::load(s))
    }
    pub fn save_for(&self, s: &Store, page: &str) -> rusqlite::Result<()> { s.set_kv(&page_key(page), &serde_json::to_string(self).unwrap()) }
}

fn page_key(page: &str) -> String { format!("{KEY}:{page}") }

#[cfg(test)]
mod per_page_tests {
    use super::*;

    #[test]
    fn pages_differ_and_inherit_global() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("f.db")).unwrap();
        let mut g = Prefs::default();
        g.mark_read_on_scroll = !g.mark_read_on_scroll;
        g.save(&s).unwrap();
        // Unsaved page inherits the old global prefs.
        assert_eq!(Prefs::load_for(&s, "p1"), g);
        let mut a = g.clone();
        a.read_rate = 1.5;
        a.save_for(&s, "p1").unwrap();
        assert_eq!(Prefs::load_for(&s, "p1").read_rate, 1.5);
        assert_eq!(Prefs::load_for(&s, "p2"), g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_learning_keeps_config() {
        let mut p = Prefs { algorithm: Algorithm::ForYou, mark_read_on_scroll: false, smart_topics: true, density: Density::Compact, ..Default::default() };
        p.reading = Reading { font: ReadFont::Dyslexic, theme: ReadTheme::Night, size: 4, leading: Leading::Airy, width: Width::Wide, cards_use_font: false };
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
        assert_eq!(p.reading, keep.reading);
    }

    #[test]
    fn reading_round_trips_and_old_blobs_load() {
        let mut p = Prefs::default();
        p.reading = Reading { font: ReadFont::Hyperlegible, theme: ReadTheme::Sepia, size: 3, leading: Leading::Compact, width: Width::Narrow, cards_use_font: false };
        let back: Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        // A blob from before `reading` existed loads with defaults.
        let old: Prefs = serde_json::from_str(r#"{"mark_read_on_scroll":false}"#).unwrap();
        assert_eq!(old.reading, Reading::default());
        assert!(!old.mark_read_on_scroll);
        // Unknown values (a newer build's font) fall back per field, not the whole blob.
        let fut: Prefs = serde_json::from_str(r#"{"smart_topics":true,"reading":{"font":"comic","theme":"neon","leading":"x","width":"y","size":9}}"#).unwrap();
        assert!(fut.smart_topics);
        assert_eq!((fut.reading.font, fut.reading.theme, fut.reading.leading, fut.reading.width), (ReadFont::Tang, ReadTheme::Wallpaper, Leading::Normal, Width::Normal));
        assert_eq!(fut.reading.size_dp(), 22.0);
        assert_eq!(Reading::default().size_dp(), 16.0);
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
