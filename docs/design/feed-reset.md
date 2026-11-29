# Feed reset — design (2026-11-28)

The user chose **two separate resets**. Both live in **Feed settings** (the ⋮ / long-press sheet, `feed_sheet_settings` in `crates/app/src/feed_view.rs`). They go in a new group placed after "Your tags" and before "Turn the feed page off".

| Row | Clears | Keeps |
|---|---|---|
| **Clear articles** | Every row in `items`. Every row in `fetch_state`, so the next fetch is unconditional, with no ETag or Last-Modified. Every row in `vectors`. | Subscriptions, prefs, the smart-topics flag and model, and all other `kv` keys. |
| **Reset learning** | Per-item signals: `read`, `opened`, `read_secs`, `depth`, `scrolled_past`, `shared`, `less_like`, `user_tags`, `rejected_tags`. Prefs: `weights` returns to `Weights::default()`, `tag_weights` is emptied, `speed.reset()`. Any other learned `kv` state the implementer finds (see audit below). | The articles themselves, subscriptions, `algorithm`, `scripts`, `mark_read_on_scroll`, the smart-topics flag and model, and `vectors`. Vectors are content embeddings, not learning. |

## Flow
1. Tapping a row opens a confirm sheet. The sheet animates in and out like every other feed sheet (see the [[nothing-pops]] memory and the `no_new_pops` lint).
2. The confirm sheet has:
   - a title;
   - one line saying what goes and what stays;
   - a primary destructive button;
   - Cancel.

   Both actions are irreversible, so they get a confirm step, not an Undo snackbar.
3. **Clear articles.**
   1. Run off the UI thread, holding the engine mutex.
   2. Bump `feed.gen` so any in-flight reload is discarded.
   3. In one transaction: `DELETE FROM items`, `DELETE FROM fetch_state`, `DELETE FROM vectors`.
   4. Close the sheets, show the empty feed state, call `feed_reload`, then `feed_refresh(false)`.
   5. If `feed.refreshing` is true, clear first, then start the refresh when the current one finishes. A refresh already in flight must not re-insert stale results with no fetch state. The simplest correct approach is fine, for example a `pending_refresh` flag.
4. **Reset learning.**
   1. Run the `items` UPDATE in one transaction.
   2. Reset the prefs, then call `feed_save_prefs()`, `feed_rerank()` and `cx.notify()`.
   3. Close the sheets.
5. Background `FeedJob` / `SmartJob` running in the other process or thread: every store write already goes through the engine mutex or SQLite WAL. A job that is mid-fetch may upsert items after a clear. That is acceptable, because they are fresh items.

## Store API (crates/feed/src/store.rs)
- `pub fn clear_articles(&mut self) -> rusqlite::Result<()>`: one transaction over the three tables.
- `pub fn reset_signals(&mut self) -> rusqlite::Result<()>`: one UPDATE that sets every signal column back to its default.
- Prefs: `Prefs::reset_learning(&mut self)` in `crates/feed/src/prefs.rs`. It resets only the learned fields listed above.

## Audit before coding
- `grep` every `kv` / `set_kv` key, and every field of `Prefs`.
- Sort each one into **learned** (Reset learning clears it) or **config** (it is kept). Record the result in a comment by `reset_learning`.
- The smart-topics flag in `feed.db` prefs is config and must survive both resets.

## Copy
All text follows the Tang voice: loud, cheeky *-ang* rhymes, everywhere, with no carve-outs (see the [[tang-voice-ang-rhyme]] memory). Match the existing feed strings. Example tone only:
- **Clear articles:** "Clear the gang — fresh articles go bang."
- **Reset learning:** "Forget my slang — re-learn what you like from a blank page."

## Tests
- Store unit tests:
  - `clear_articles` empties the three tables and keeps `kv`.
  - `reset_signals` zeroes the signals and keeps the articles and vectors.
- A Prefs test: `reset_learning` keeps `algorithm`, `scripts`, `mark_read_on_scroll` and the smart flag.
- `cargo test` passes for the workspace, including `no_new_pops`.
- Device check, following the phone-sharing protocol:
  - Clear articles, then check the feed refills.
  - Reset learning, then check the read dots are gone and tag weights are at 0.
  - Check that Smart topics is still on.
  - Restore the user's files afterwards.

## Third reset: Start over (added 2026-11-28)
The user asked for a reset that leaves the feed as if it had never been used.

- **Placement.** A third row, last in the reset group, styled as a destructive action, behind its own confirm sheet.
- **What it removes:**
  - every subscription;
  - every row in `items`, `fetch_state`, `vectors` and `kv`;
  - prefs reset to `Prefs::default()` (this includes algorithm, scripts and tag weights);
  - the smart-topics flag, set back to off;
  - the downloaded smart-topics model files, plus any feed image/thumbnail cache directory;
  - the layout of the feed page itself, which stays. Only the feed's data is removed.
- **Safest implementation.** Under the engine mutex, delete every row in one transaction, delete the cache and model directories, then re-init the prefs.
- **Afterwards.** The feed page shows its first-run / empty state. It must look exactly like a fresh install, so verify against the code path a fresh install takes.
- **Background jobs.** FeedJob and SmartJob must see no subscriptions and the smart feature off, and do nothing. Reschedule or cancel them through the existing `reschedule_jobs` logic.
- **Tests.**
  - The store and dirs end up identical to a freshly created feed dir: every table empty, `Prefs` equal to the default.
  - A device check confirms the first-run state.
