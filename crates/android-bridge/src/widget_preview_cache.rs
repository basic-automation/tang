//! Process-local cache for widget preview images.
//!
//! Repeated renders of the same widget preview (same provider × serial × size)
//! avoid the JNI/RemoteViews round trip. Staleness is acceptable because
//! previews refresh on widget update or app restart.
//!
//! # Trade-off
//! The caller re-renders each time the widget picker opens, so a stale entry
//! is visible only within a single picker session. A widget update between
//! two renders of the same key returns the cached image.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use crate::icons::IconRgba;

/// Maximum number of cached preview entries.
const CAP: usize = 64;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Key {
    provider: String,
    serial: u64,
    w: u32,
    h: u32,
}

struct Inner {
    map: HashMap<Key, IconRgba>,
    order: VecDeque<Key>,
}

/// A simple LRU cache for widget preview images.
///
/// Thread-safe via internal `Mutex`. The widget picker calls `preview()` on
/// the GPUI main thread, so contention is negligible.
pub struct PreviewCache(Mutex<Inner>);

impl PreviewCache {
    /// New empty cache with capacity [`CAP`].
    pub fn new() -> Self {
        Self(Mutex::new(Inner { map: HashMap::new(), order: VecDeque::new() }))
    }

    /// Look up an entry and promote it to most-recently-used.
    pub fn get(&self, provider: &str, serial: u64, w: u32, h: u32) -> Option<IconRgba> {
        let mut inner = self.0.lock().unwrap();
        let key = Key { provider: provider.to_owned(), serial, w, h };
        if inner.map.contains_key(&key) {
            // Promote
            if let Some(pos) = inner.order.iter().position(|k| *k == key) {
                inner.order.remove(pos);
            }
            inner.order.push_back(key.clone());
            inner.map.get(&key).cloned()
        } else {
            None
        }
    }

    /// Insert an entry; evict the oldest entry if at capacity.
    pub fn insert(&self, provider: &str, serial: u64, w: u32, h: u32, icon: IconRgba) {
        let mut inner = self.0.lock().unwrap();
        let key = Key { provider: provider.to_owned(), serial, w, h };
        if inner.map.contains_key(&key) {
            // Replace value and promote.
            inner.map.insert(key.clone(), icon);
            if let Some(pos) = inner.order.iter().position(|k| *k == key) {
                inner.order.remove(pos);
            }
            inner.order.push_back(key);
        } else {
            if inner.map.len() >= CAP {
                if let Some(old) = inner.order.pop_front() {
                    inner.map.remove(&old);
                }
            }
            inner.map.insert(key.clone(), icon);
            inner.order.push_back(key);
        }
    }

    /// Remove all entries whose provider matches.
    pub fn remove_provider(&self, provider: &str) {
        let mut inner = self.0.lock().unwrap();
        inner.order.retain(|k| k.provider != provider);
        inner.map.retain(|k, _| k.provider != provider);
    }

    /// Remove all entries.
    pub fn clear(&self) {
        let mut inner = self.0.lock().unwrap();
        inner.map.clear();
        inner.order.clear();
    }

    /// Number of entries currently cached.
    pub fn len(&self) -> usize {
        self.0.lock().unwrap().map.len()
    }

    /// True when no entries are cached.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::IconRgba;

    fn make_icon(w: u32, h: u32) -> IconRgba {
        let len = (w * h * 4) as usize;
        IconRgba { w, h, bgra: vec![0u8; len], stamp: (0, 0), shape: None }
    }

    #[test]
    fn hit_after_same_key() {
        let cache = PreviewCache::new();
        cache.insert("com.example", 1, 100, 100, make_icon(100, 100));
        assert!(cache.get("com.example", 1, 100, 100).is_some());
    }

    #[test]
    fn miss_different_key() {
        let cache = PreviewCache::new();
        cache.insert("com.example", 1, 100, 100, make_icon(100, 100));
        assert!(cache.get("com.other", 1, 100, 100).is_none());
        assert!(cache.get("com.example", 2, 100, 100).is_none());
        assert!(cache.get("com.example", 1, 200, 100).is_none());
    }

    #[test]
    fn miss_after_clear() {
        let cache = PreviewCache::new();
        cache.insert("com.example", 1, 100, 100, make_icon(100, 100));
        assert!(cache.get("com.example", 1, 100, 100).is_some());
        cache.clear();
        assert!(cache.get("com.example", 1, 100, 100).is_none());
    }

    #[test]
    fn miss_after_remove_provider() {
        let cache = PreviewCache::new();
        cache.insert("com.example", 1, 100, 100, make_icon(100, 100));
        cache.insert("com.example", 2, 50, 50, make_icon(50, 50));
        cache.remove_provider("com.example");
        assert!(cache.is_empty());
    }

    #[test]
    fn remove_provider_keeps_other_providers() {
        let cache = PreviewCache::new();
        cache.insert("com.example", 1, 100, 100, make_icon(100, 100));
        cache.insert("com.other", 1, 100, 100, make_icon(100, 100));
        cache.remove_provider("com.example");
        assert_eq!(cache.len(), 1);
        assert!(cache.get("com.other", 1, 100, 100).is_some());
    }

    #[test]
    fn eviction_at_cap() {
        // CAP = 64, insert 65 entries.
        let cache = PreviewCache::new();
        for i in 0..=CAP {
            cache.insert(&format!("com.p{i}"), 0, 10, 10, make_icon(10, 10));
        }
        assert_eq!(cache.len(), CAP);
        // The first inserted (com.p0) should be evicted.
        assert!(cache.get("com.p0", 0, 10, 10).is_none());
        // The last inserted should be present.
        assert!(cache.get(&format!("com.p{CAP}"), 0, 10, 10).is_some());
    }

    #[test]
    fn eviction_skips_recently_used() {
        let cache = PreviewCache::new();
        // Fill to cap with distinct providers.
        for i in 0..CAP {
            cache.insert(&format!("com.p{i}"), 0, 10, 10, make_icon(10, 10));
        }
        // Access p0 to promote it.
        cache.get("com.p0", 0, 10, 10);
        // Insert one more → should evict p1 (oldest), not p0.
        cache.insert("com.p_extra", 0, 10, 10, make_icon(10, 10));
        assert_eq!(cache.len(), CAP);
        assert!(cache.get("com.p0", 0, 10, 10).is_some()); // promoted, still there
        assert!(cache.get("com.p1", 0, 10, 10).is_none()); // evicted
    }

    #[test]
    fn get_returns_correct_icon() {
        let cache = PreviewCache::new();
        cache.insert("com.a", 1, 10, 10, make_icon(10, 10));
        cache.insert("com.b", 2, 20, 20, make_icon(20, 20));
        let got = cache.get("com.b", 2, 20, 20).unwrap();
        assert_eq!(got.w, 20);
        assert_eq!(got.h, 20);
    }

    #[test]
    fn empty_cache_returns_none() {
        let cache = PreviewCache::new();
        assert!(cache.get("anything", 0, 1, 1).is_none());
        assert!(cache.is_empty());
    }
}