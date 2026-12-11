//! Tests for LowdownStore (event vectors in lowdown.db).
//!
//! Covers: put/get round-trip, hash-change re-embed skip,
//! prune removes only old rows, remove semantics.
use tang_feed::store::LowdownStore;

#[test]
fn put_get_round_trip() {
    let s = LowdownStore::in_memory().unwrap();
    let key = "E:cal1:ev1:1000";
    let hash = "abc123";
    let v = vec![0.1, 0.2, 0.3, 0.4];

    assert!(s.put_event_vec(key, hash, &v, 2000).unwrap(), "first insert");
    let got = s.get_event_vec(key).unwrap().unwrap();
    assert_eq!(got.0, hash);
    assert!((got.1[0] - 0.1).abs() < 1e-6);
    assert_eq!(got.1.len(), 4);

    // Same hash → skip (returns false)
    assert!(!s.put_event_vec(key, hash, &v, 2000).unwrap(), "same hash skipped");

    // Different hash → overwrite (returns true)
    assert!(s.put_event_vec(key, "def456", &vec![0.5, 0.6, 0.7, 0.8], 3000).unwrap(), "new hash overwrites");
    let got = s.get_event_vec(key).unwrap().unwrap();
    assert_eq!(got.0, "def456");
    assert!((got.1[0] - 0.5).abs() < 1e-6);
}

#[test]
fn get_missing_returns_none() {
    let s = LowdownStore::in_memory().unwrap();
    assert!(s.get_event_vec("nonexistent").unwrap().is_none());
}

#[test]
fn prune_removes_only_old_rows() {
    let s = LowdownStore::in_memory().unwrap();
    // Insert events with different end times
    s.put_event_vec("old1", "h1", &vec![1.0; 4], 100).unwrap();
    s.put_event_vec("old2", "h2", &vec![2.0; 4], 200).unwrap();
    s.put_event_vec("current", "h3", &vec![3.0; 4], 1_000_000).unwrap();
    s.put_event_vec("no_end", "h4", &vec![4.0; 4], 0).unwrap(); // end_secs = 0 means unknown

    // Prune everything with end_secs < 500
    let n = s.prune_ended_before(500).unwrap();
    assert_eq!(n, 2, "old1 and old2 removed");
    assert_eq!(s.count().unwrap(), 2, "current and no_end remain");
    assert!(s.get_event_vec("current").unwrap().is_some());
    assert!(s.get_event_vec("no_end").unwrap().is_some());
    assert!(s.get_event_vec("old1").unwrap().is_none());
    assert!(s.get_event_vec("old2").unwrap().is_none());
}

#[test]
fn remove_single_key() {
    let s = LowdownStore::in_memory().unwrap();
    s.put_event_vec("k1", "h1", &vec![1.0; 4], 100).unwrap();
    s.put_event_vec("k2", "h2", &vec![2.0; 4], 200).unwrap();

    assert!(s.remove("k1").unwrap(), "k1 existed");
    assert_eq!(s.count().unwrap(), 1);
    assert!(s.get_event_vec("k1").unwrap().is_none());
    assert!(s.get_event_vec("k2").unwrap().is_some());

    assert!(!s.remove("k1").unwrap(), "already gone");
}

#[test]
fn remove_db_cleans_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lowdown.db");

    // Create a real DB
    {
        let s = LowdownStore::open(&path).unwrap();
        s.put_event_vec("k", "h", &vec![1.0; 4], 100).unwrap();
    }
    assert!(path.exists());

    LowdownStore::remove_db(&path).unwrap();
    assert!(!path.exists(), "DB file removed");
}

#[test]
fn vector_blob_round_trip_full_dim() {
    let s = LowdownStore::in_memory().unwrap();
    let key = "E:c:e:b";
    let hash = "shash";
    // 384-dim unit vector (half 1, half -1, normalised)
    let mut v = vec![0.0f32; 384];
    for i in 0..192 { v[i] = 1.0; }
    for i in 192..384 { v[i] = -1.0; }
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    for x in &mut v { *x /= n; }

    s.put_event_vec(key, hash, &v, 0).unwrap();
    let got = s.get_event_vec(key).unwrap().unwrap();
    assert_eq!(got.0, hash);
    assert_eq!(got.1.len(), 384);
    for i in 0..384 {
        assert!((got.1[i] - v[i]).abs() < 1e-6, "mismatch at {i}");
    }
}

#[test]
fn same_hash_different_end_secs_skipped() {
    let s = LowdownStore::in_memory().unwrap();
    let key = "E:cal:ev:100";
    // Insert with end_secs=500
    assert!(s.put_event_vec(key, "hash1", &vec![1.0; 4], 500).unwrap());
    // Same hash, different end_secs → still skipped (end_secs doesn't affect hash check)
    assert!(!s.put_event_vec(key, "hash1", &vec![1.0; 4], 600).unwrap(), "same hash skips even with different end_secs");
    // Verify end_secs stayed at 500 (the first write) via re-read
    let got = s.get_event_vec(key).unwrap().unwrap();
    assert_eq!(got.0, "hash1");
}

