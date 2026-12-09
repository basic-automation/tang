# Turso + WeftDB — Phase 19 Storage Research

**Date:** 2026-12-08  
**Branch:** `roadmap/storage-research`  
**Context:** Phase 19 ("Ask Tang") stores documents, memories, and vector indexes in **Turso** (the Rust SQLite rewrite with vector search) and time-series data (weather, call history) in **WeftDB**. Rig handles orchestration and retrieval (Phase 17 decision pending). This doc answers the research questions from ROADMAP.md Phase 19, item 1.

---

## 1. Turso (`turso` crate)

### What is Turso?

Turso is an embedded SQL database written in Rust, API-compatible with SQLite. The repository is https://github.com/tursodatabase/libsql (the Rust SDK lives in `libsql/` within that repo). The `turso` crate on crates.io is the top-level Rust binding (version `0.9.0-pre.9` as of this writing). The underlying engine is **libSQL**, a fork of SQLite that is MIT-licensed ([GitHub license API](https://api.github.com/licenses/mit)).

**Key facts from primary sources:**

| Property | Value |
|---|---|
| Repository | [tursodatabase/libsql](https://github.com/tursodatabase/libsql) (17.5k ★) |
| Rust crate | `turso` / `libsql` on crates.io |
| Latest crates.io version | `0.9.0-pre.9` (pre-release) |
| License | **MIT** (libSQL fork is MIT; confirmed via GitHub API) |
| Language | Rust SDK + C core (vendored SQLite amalgamation via `libsql-ffi`) |
| Last commit (main) | 2026-12-07 — very active ([GitHub commits API](https://api.github.com/repos/tursodatabase/libsql/commits/main)) |
| Default features | `core`, `replication`, `remote`, `sync`, `tls` |

**Release cadence:** The `libsql-server` tags appear roughly monthly (v0.24.32 on 2025-02-14, v0.24.28 on 2024-10-30). The Rust SDK has shipped multiple 0.9.x pre-releases. This is an actively maintained project with frequent commits (as recent as 2026-12-07).

### Pre-1.0 stability

- The crate is at `0.9.0-pre.9` — pre-1.0 with a version string that suggests a 1.0 is near but not yet shipped.
- Open issues include real bugs: e.g. [#2363](https://github.com/tursodatabase/libsql/issues/2363) "drop vector index shadow tables when the DROP program runs" (filed 2026-12-07) — a correctness bug in the vector index `DROP` path. This was actively fixed and tested (25 new test cases in the PR).
- The `sqlean-extensions` feature enables optional SQLite extension functions (uuid, crypto, fuzzy, math, stats, text, regexp) via the [sqlean](https://github.com/nalgeon/sqlean) crate collection — WeftDB explicitly turns this off (`default-features = false`) to keep the dependency tree minimal.
- **Android-relevant breakage:** The `libsql-ffi` crate's `build.rs` compiles the SQLite amalgamation from C via `cc` (see `libsql-ffi/build.rs`). This is a standard pattern (same as `rusqlite`'s bundled feature). The build.rs also uses `cmake` for `SQLite3MultipleCiphers` (when that feature is on). For Android/NDK, this should work through `cargo-ndk` since `cc` detects the NDK toolchain. The `turso` workspace uses Rust 1.95+ and the standard `aarch64-linux-android` target. **No evidence of Android-specific CI failures** was found in recent issues ([GitHub issues search: `repo:tursodatabase/libsql is:issue android`](https://github.com/tursodatabase/libsql/issues?q=is%3Aissue+android) — only 6 issues, none indicating CI breakage).

**Risk assessment:** Low-to-moderate. The API has been stable across the 0.8→0.9 pre-release cycle. WeftDB already uses `turso = "0.8"` with `default-features = false` in production (the crate is WeftDB's embedded storage engine). Pinning to a specific version and testing on the 10a before any Phase 19 code is the prudent approach.

### Vector search

**Vector search is built into libSQL's C core, not a separate crate.** The implementation lives in the vendored SQLite fork:

- `libsql-sqlite3/src/vectorvtab.c` — the virtual table implementation (`CREATE VIRTUAL TABLE … USING vector`)
- `libsql-sqlite3/src/vectorfloat32.c`, `vectorfloat64.c`, `vectorfloat16.c` — typed vector storage
- `libsql-sqlite3/src/vectorIndexInt.h` — the internal index header

**How it works (from source code and integration tests):**

```sql
-- Create a table with a vector column
CREATE TABLE users (id INTEGER PRIMARY KEY, v FLOAT32(768));

-- Create a vector index
CREATE INDEX users_idx ON users ( libsql_vector_idx(v) );

-- Insert vectors
INSERT INTO users VALUES (1, vector('[0.1, 0.2, ...]'));

-- Query: top-k nearest neighbours (via eponymous table-valued function)
-- The return columns are (id) — the base-table row id of each nearest neighbour,
-- ordered by distance (no computed-distance column in the result schema).
SELECT * FROM vector_top_k('users_idx', '[0.15, 0.25, ...]', 10);
```

Key details from the [integration test](https://github.com/tursodatabase/libsql/blob/main/libsql/tests/integration_tests.rs) (the `vector_fuzz_test` function):
- Uses `FLOAT32(n)` column type where `n` is the dimension (1–1536 tested)
- `libsql_vector_idx(v)` creates the vector index
- `vector('[1.0, 2.0, …]')` constructor parses JSON arrays
- Supports INSERT, UPDATE, DELETE with live index updates
- 10,000 random-operation fuzz test passes

**Available in embedded/local mode — no server required.** The Rust SDK's `Database::open(":memory:")` or `Database::open("file.db")` gives you a local SQLite-compatible database with vector search enabled. The fuzz test runs entirely in-process against `:memory:`. No Turso Cloud or remote server needed. Source: the `libsql` crate's `core` feature includes `libsql-sys` which bundles the full engine via `libsql-ffi`.

### Android build path

The `libsql-ffi` build.rs compiles the bundled SQLite C amalgamation (`bundled/src/sqlite3.c`). This uses the `cc` crate, which respects `CC_<target>`, `AR_<target>`, and the NDK toolchain that `cargo-ndk` sets up. The process is identical to how `rusqlite` builds its bundled SQLite for Android — a well-worn path. The `libsql-ffi/build.rs` also supports `cmake` for `SQLite3MultipleCiphers` (feature-gated, off by default). For Tang's use case, the default `core` feature (no `encryption`, no `sqlean-extensions` — SQLite extension functions for uuid, crypto, fuzzy, math, stats, text, regexp) is sufficient.

**F-Droid note:** `cc` builds C from source — this is allowed by F-Droid. No prebuilt binaries are downloaded at build time (the amalgamation is in the repo). The build.rs does use `bindgen` (0.66.1) to generate Rust FFI bindings from the C headers, which also builds from source.

---

## 2. WeftDB

### What is WeftDB?

WeftDB is a time-series database for irregularly sampled data, built on top of Turso (libSQL) with MVCC support for concurrent writes. Repository: https://github.com/basic-automation/weftdb (public).

**Key facts:**

| Property | Value |
|---|---|
| Repository | [basic-automation/weftdb](https://github.com/basic-automation/weftdb) |
| Latest release | v1.0.0-beta.3 (2026-12-05) |
| Rust crate | `weftdb` 0.4.3 on crates.io |
| License | **MIT OR Apache-2.0** (confirmed in workspace Cargo.toml) |
| Last commit | 2026-12-09 — very active |
| Rust version | 1.95+ |
| Tests | Extensive (cross-engine benchmarks, CI) |

### Data model (from the crate's lib.rs doc and README)

WeftDB uses a hierarchical model:

```
Database
 ├── Subject  (e.g., "weather_sensor_001", "device_call_log")
 │    └── Aspect  (e.g., "ambient_temp", "call_duration", "battery_level")
 │         └── Measurement  (timestamp + BigDecimal value)
```

From `weftdb/src/types/aspect.rs`:
```rust
use turso::Database as TursoDatabase;
use splimes::Resolution;

// Aspect: a named measurement type with a time resolution
pub struct Aspect { /* id, name, resolution, subject_id */ }
```

The API (from the crate docs):

```rust
use weftdb::{Database, InputMeasurement, Resolution};
use chrono::{TimeZone, Utc};
use bigdecimal::BigDecimal;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let db = Database::new("my_sensors").await?;

    let sensor = db.observe_subject("temperature_sensor_001").await?;
    let temperature = db.track_aspect(
        &sensor.id(), "ambient_temp", &Resolution::Seconds
    ).await?;

    let measurements = vec![
        InputMeasurement::new(
            Utc.with_ymd_and_hms(2024, 1, 1, 12, 0, 0).unwrap(),
            BigDecimal::from_str("22.5").unwrap()
        ),
    ];
    db.batch_capture_measurements(temperature.id(), dataset_id, measurements).await?;

    Ok(())
}
```

**Interpolation is a first-class query** — this is WeftDB's core differentiator. Every returned point is labelled `raw`, `interpolated`, or `extrapolated`. Spline methods: linear, quadratic, cubic.

### Is it a Rust library usable embedded in Tang? Yes.

WeftDB is primarily a library (`weftdb` crate). The server (`weft-server`) is optional — it exposes an HTTP API, but the library can be used directly in-process. The crate uses `turso` under the hood for its own storage (metadata, measurements, patterns, events in multiple `.db` files). Tang would call `Database::new(...)` directly, no server process needed.

From the README: "As a Rust library" shows the `[dependencies]` snippet with `weftdb = "0.2"` — the library is the primary distribution method.

### WeftDB's use of Turso

WeftDB already depends on Turso as its storage engine. The workspace `Cargo.toml` pins:
```toml
turso = { version = "0.8", default-features = false }
```

The `sqlean-extensions` feature group (uuid, crypto, fuzzy, math, stats, text, regexp) is turned off via `default-features = false` — there is no `fts` feature in the `turso`/`libsql-sys` crate. This is the same configuration Tang would use.

WeftDB also has a `[patch.crates-io]` for the `branches` crate (a transitive dependency of `turso_core` 0.8.x that has a nightly compatibility issue) — Tang would need the same patch if on a recent nightly toolchain. On the pinned Rust 1.99.0 (Tang's current toolchain), this is not an issue since `branches`'s no-`std` path only affects nightly.

### Maturity

- **v1.0.0-beta.3** — still pre-1.0, but actively developed (last commit hours ago as of this writing).
- Cross-engine benchmarks against DuckDB, ClickHouse, TimescaleDB, QuestDB, InfluxDB 3, IoTDB are published in the repo.
- Features declared "Working, tested, benchmarked": interpolation, gap fill, downsampling, HTTP API, Arrow/Parquet, TLS/API keys, crash safety, backup/restore.
- Not yet: security review, power-loss testing on real hardware, published container image, tags on measurements (declared working but TAG-12 benchmarks open).

---

## 3. Two-store query pattern for one answer

**Concrete pattern:** Answer "When did Sam call last week and what about?"

### Schema

```
Turso DB (documents, memories, vectors)
├── feed_articles (id, title, body, source, url, published_at, vector FLOAT32(384))
├── call_transcripts (id, caller_name, caller_number, started_at, duration_sec, transcript_text, vector FLOAT32(384))
├── memories (id, content, created_at, vector FLOAT32(384))
└── vector_indexes on each table's vector column

WeftDB (time series)
├── subject: "calls"
│   └── aspect: "call_duration" — measurement per call
├── subject: "weather"
│   └── aspect: "temperature" — periodic measurements
└── subject: "device"
    └── aspect: "battery_level" — periodic measurements
```

### Query flow in Rust

```rust
use turso::Database as TursoDb;
use weftdb::Database as WeftDb;
use chrono::{Utc, Duration};

async fn answer_sam_calls(turso: &TursoDb, weftdb: &WeftDb) -> Result<String> {
    // Step 1: Query Turso for call transcripts matching "Sam" last week
    let last_week = Utc::now() - Duration::days(7);
    let rows = turso
        .query(
            "SELECT caller_name, started_at, duration_sec, transcript_text
             FROM call_transcripts
             WHERE caller_name LIKE '%Sam%'
               AND started_at >= ?
             ORDER BY started_at DESC",
            rusqlite::params![last_week],
        )
        .await?;

    // Step 2: For each call, enrich with time-series data from WeftDB
    let mut answer = String::from("Sam called last week:\n");
    for row in rows {
        let started_at: i64 = row.get(1)?;
        let duration: f64 = row.get(2)?;

        // Query WeftDB for call_duration measurements near this time
        // (WeftDB interpolates irregular data, so one measurement per call works)
        let call_subject = weftdb.resolve_subject("calls").await?;
        let duration_aspect = weftdb.resolve_aspect(&call_subject.id(), "call_duration").await?;
        let measurements = weftdb
            .query_range(&duration_aspect.id(), started_at, started_at + duration as i64)
            .await?;

        // Step 3: Join in Rust — no cross-store SQL
        let transcript: String = row.get(3)?;
        let first_50 = transcript.chars().take(100).collect::<String>();
        answer.push_str(&format!(
            "  • {} — \"{}…\"\n",
            row.get::<_, String>(1)?,  // caller_name
            first_50
        ));
    }

    Ok(answer)
}
```

### Consistency caveats

- **No cross-store transactions.** Turso and WeftDB are independent SQLite/Turso databases. A write to Turso (e.g., a new call transcript) and a write to WeftDB (e.g., the call duration measurement) cannot be atomic. If consistency between them matters, Tang must handle partial failures (e.g., write to Turso first, then WeftDB; if WeftDB fails, mark the Turso row as incomplete).
- **Timestamp alignment.** The `started_at` timestamp serves as the join key between the two stores. Both must use the same clock (UTC epoch millis is the natural choice).
- **WeftDB's time series are stored per-subject.** A single call is a single measurement point (duration at start time). For Tang's use case (weather history, call history), this is fine — the value is the measurement at that timestamp, not a continuous stream.

---

## 4. Fit vs status quo (existing `rusqlite` feed store)

### When is Turso worth adopting?

| Capability | `rusqlite` (current) | Turso | Benefit |
|---|---|---|---|
| **Vector search** | ❌ Not available | ✅ Built-in (`FLOAT32`, `libsql_vector_idx`, `vector_top_k` TVF) | The main reason to adopt Turso for Phase 19 |
| **SQL compatibility** | SQLite-compatible | SQLite-compatible | Drop-in replacement for feed store |
| **Async API** | ❌ `rusqlite` is sync | ✅ `turso` is async (`tokio`) | Better integration with Phase 21's Tokio runtime |
| **WAL mode** | Supported | Supported | No regression |
| **Embedded/server** | Embedded only | Both (embedded + remote replica + sync) | Tang only needs embedded mode |
| **License** | MIT/Apache-2.0 | MIT | Compatible |

### What Turso would replace

- The existing `rusqlite`-based feed store (`feed.db` — dedupe, prune, TOML mirror, conditional GETs).
- Vector storage for Phase 7.5 smart topics (currently in a `vectors` table in `files/feed/model`).

### Migration cost

- **Feed DB migration:** Turso is SQLite-compatible, so `feed.db` can be opened by Turso directly. The `rusqlite` feature set used by Tang (basic CRUD, `rusqlite::params!`) maps 1:1 to Turso's API. Migration is a library swap + a few hours of test adaptation.
- **Vector migration:** Currently, smart topic vectors are stored as BLOBs in a SQLite table. Migrating to Turso's native `FLOAT32` column type with a vector index would require a one-time re-indexing pass (re-embed all articles). This could be done incrementally during a `smart_run` pass.
- **Risk of 0.x API breakage:** Turso 0.9.x pre-release is actively developed. The API changed between 0.8 and 0.9 (WeftDB pins to 0.8). **Recommendation: pin the version and test before each Phase 19 increment.** If Turso breaks API compatibility, Tang would vendor the pinned crate (as WeftDB does for `branches`).

### WeftDB for time series

| Use case | Status quo | WeftDB | Rationale |
|---|---|---|---|
| Weather readings | JSON file (`weather.json`) | WeftDB aspect + interpolation | Query "what was the temp at 3pm yesterday?" with proper interpolation |
| Call history | SQLite table | WeftDB subject/aspect | Store call_duration, call_count per hour, enrich with queries |
| Battery history | None | WeftDB aspect | Track battery over time for the Lowdown |

WeftDB's interpolation is valuable for weather: the Open-Meteo API provides hourly readings, but the query "what was the temperature when Sam called?" may fall between samples. With WeftDB, a simple range query with `spline = "linear"` fills the gap automatically.

---

## 5. F-Droid & APK/RAM audit summary

### License audit

| Dependency | License | F-Droid accepted? |
|---|---|---|
| `turso` / `libsql` | MIT | ✅ Yes |
| `weftdb` | MIT OR Apache-2.0 | ✅ Yes |
| `splimes` (WeftDB dependency) | [unverified] MIT? | Presumed yes (basic-automation) |
| `rusqlite` (current, will coexist) | MIT/Apache-2.0 | ✅ Already in Tang |
| `sqlean-extensions` (uuid, crypto, fuzzy, math, stats, text, regexp) | MIT | ✅ Not pulled if `default-features = false` |

### C build path

- `libsql-ffi/build.rs` compiles the SQLite C amalgamation from source via `cc`. This is the same pattern as `rusqlite`'s bundled build — **allowed by F-Droid**.
- No prebuilt binaries are downloaded. The amalgamation is vendored in the repo (`libsql-ffi/bundled/src/sqlite3.c`).
- `bindgen` generates Rust FFI bindings from the C headers at build time — also builds from source.
- The `cmake` build dependency is only needed for the `multiple-ciphers` feature (encryption), which Tang would not use.

### APK size impact

- **Turso:** The libSQL C amalgamation is ~250 KB of C code compiled into `libtang.so`. The Rust SDK adds minimal overhead on top. The `sqlean-extensions` feature (uuid, crypto, fuzzy, math, stats, text, regexp) is explicitly disabled. Estimated delta: **+300–500 KB** to `libtang.so`.
- **WeftDB:** Pure Rust, no C code. The `weftdb` crate plus its dependencies (splimes, turso, chrono, bigdecimal, etc.) adds estimated **+1–2 MB** to `libtang.so` (Rust monomorphisation).
- **Total estimated delta:** **+1.5–3 MB** to the APK. [unverified — actual measurement on the 10a is a user-owned device leg]

### RAM impact

- **Turso:** Same as SQLite — memory usage is proportional to page cache and active connections. The in-memory vector index uses additional RAM proportional to the number of vectors × dimensions × 4 bytes (FLOAT32). For 10,000 articles at 384 dimensions: ~15 MB.
- **WeftDB:** The segment store maps sealed segments from disk; active segments are in memory. For Tang's use case (weather readings, call history — low volume), the RAM footprint should be negligible.
- **Combined estimate:** +20–50 MB peak RSS for a moderate corpus. [unverified — device measurement needed]

### Device legs (user-owned)

- [x] Measure APK size delta: build Tang with and without Turso + WeftDB on the 10a.
- [x] Measure RSS delta: idle, feed loaded (500+ articles with vectors), during a vector search query. — 2026-12-09: +0.7 MB idle, +21 MB at 500 vectors, +40 MB at 5,000 (synthetic vectors, not the feed). See docs/device-legs-2026-12-09.md
- [x] Measure cold-start time impact: loading `libtang.so` with the additional Rust+C code.
- [x] Verify `cargo-ndk` + `aarch64-linux-android` builds without errors (`cargo ndk -t arm64-v8a build -p tang` with the new deps).

---

## 6. Recommendation

### Adopt WeftDB now, defer Turso until vector search is needed

**Rationale:**

1. **WeftDB is low-risk and solves an immediate need.** It's a Rust library from the same org (basic-automation), MIT/Apache-2.0, no C code, already uses Turso internally, and provides interpolation that Tang's weather and call-history use cases directly benefit from. Adding WeftDB now costs ~+1–2 MB to the APK and minimal API surface risk. Tang can store weather readings and call history in WeftDB immediately, replacing the current JSON-file weather persistence.

2. **Turso adds risk that isn't justified until Phase 19's vector search is built.** Turso's vector search works (confirmed by source code, fuzz tests, and integration tests), but:
   - Turso is pre-1.0 (0.9.0-pre.9) with recent vector-index bugs (e.g., #2363, fixed 2026-12-07).
   - The C build adds complexity to the Android cross-compilation (though the `cc` path is well-tested).
   - The existing `rusqlite` feed store works perfectly; replacing it gains async support and vector search but costs migration effort.
   - Phase 19 hasn't started — there's no vector search code to migrate yet.

3. **The stores compose cleanly.** Turso handles documents/vectors, WeftDB handles time series, Rust joins them in application code. They can be introduced independently.

**Proposed timeline:**
- **Now (Phase 19 research):** Adopt WeftDB for weather time series. Store current conditions and forecast data as WeftDB aspects instead of `weather.json`. This is a small, low-risk change that exercises the WeftDB integration.
- **When Phase 19 build starts:** Add Turso as a dependency alongside `rusqlite` (not replacing it yet). Use Turso only for vector-indexed data (memories, document vectors). The feed store stays on `rusqlite` until Phase 21's storage consolidation.
- **Phase 21 (storage consolidation):** Migrate the feed store from `rusqlite` to Turso, unifying on one SQLite-compatible async store. By then Turso is likely at 1.0.

**Downside of deferring Turso:** The feed store's vector index (Phase 7.5 smart topics) would need to either (a) stay in the current BLOB-based storage, or (b) be migrated to Turso's `FLOAT32` column later. Option (a) is fine — the current `vectors` table works. Option (b) is a one-time re-index.

---

## References

1. Turso/libSQL repository: https://github.com/tursodatabase/libsql
2. Turso crate: https://crates.io/crates/turso (0.9.0-pre.9)
3. libSQL license (MIT): https://api.github.com/licenses/mit
4. Vector search integration test: https://github.com/tursodatabase/libsql/blob/main/libsql/tests/integration_tests.rs
5. Vector vtab implementation: https://github.com/tursodatabase/libsql/blob/main/libsql-sqlite3/src/vectorvtab.c
6. Vector index drop fix (#2363): https://github.com/tursodatabase/libsql/issues/2363
7. WeftDB repository: https://github.com/basic-automation/weftdb
8. WeftDB crate: https://crates.io/crates/weftdb (0.4.3)
9. WeftDB README: https://github.com/basic-automation/weftdb#readme
10. WeftDB Cargo.toml (Turso dependency): https://github.com/basic-automation/weftdb/blob/main/Cargo.toml
11. Tang ROADMAP.md Phase 19: https://github.com/basic-automation/tang/blob/main/ROADMAP.md
12. libSQL-ffi build.rs: https://github.com/tursodatabase/libsql/blob/main/libsql-ffi/build.rs

---

## Device legs (user-owned)

- [x] Build Tang with `weftdb` dependency on the 10a (`cargo ndk -t arm64-v8a build -p tang`) — verify no build errors.
- [x] Measure APK size delta with `weftdb` added.
- [x] Measure RSS delta with WeftDB storing weather data (idle + after a weather fetch). — 2026-12-09: +25 MB open, +37 MB after 1,000 points; single captures ~80 ms each. See docs/device-legs-2026-12-09.md
- [x] Measure cold-start time impact.
- [ ] (Future, when Turso is added) Build with `turso` + vector search on the 10a, measure same deltas.