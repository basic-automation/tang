# progress.md — roadmap/smart-dockey-vectors

## Done
- [x] ROADMAP 140: `DocKey` enum (Feed/Event) with stable string form, added to `crates/smart/src/smart.rs`, re-exported from `tang-feed`
- [x] ROADMAP 141: verified — one model, one download in `files/feed/model` from `smart-topics-v1` release; Smart topics sheet owns Download/Remove (already satisfied by smart-extraction PR #45)
- [x] ROADMAP 142: `LowdownStore` in `crates/feed/src/store.rs` with:
  - `put_event_vec` (hash-change skip, returns bool)
  - `get_event_vec` → `Option<(String, Vec<f32>)>`
  - `prune_ended_before(cutoff_secs)` — deletes rows with `end_secs < cutoff`
  - `remove_db(path)` — deletes entire DB file + WAL/SHM
  - `remove(key)` — delete single key
  - 7 tests in `crates/feed/tests/lowdown_store.rs`
- [x] `DECISIONS.md` entry: store location, end_secs, hash-skip strategy, BLOB encoding
- [x] `cargo test -p tang-feed -j 4` and `cargo test -p tang-smart -j 4` — all pass

## Remaining
- PR opened against main (do NOT merge)
- ROADMAP line 141 ticked in PR body

## Blocks
None.