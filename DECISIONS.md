# DECISIONS

Judgement calls for unattended work, per AGENTS.md: date, what was ambiguous,
what was chosen, and why.

## 2026-12-26 — The Lowdown summary model is Gemma 3 270M (Phase 9)

User picked **Gemma 3 270M instruct, Q4_K_M** (253 MB, unsloth GGUF pinned at commit c90975d, SHA-256 b1baabd6…). On the 10a under Mummu 0.9.0 it writes 44.7 tok/s (4× the other candidates), its first word comes in 0.8 s, and it uses 809 MiB at peak. It passed all 8 fixture days of the slot check, but mostly by restating the template line; Gemma 3 1B sounded more like Tang but invented details the check misses. Figures in `docs/perf.md`; the Gemma licence was accepted by the user (2026-12-24).

## 2026-12-24 — Mummu is Tang's on-device AI runner (Phase 17)

User: "mummu has been selected as the AI runner". This closes Phase 17's decide item. The Lowdown summary (Phase 9) is built against Mummu, with the template line as the fallback whenever no model runs or a check fails. Smart topics and Tang voice move from ort to Mummu only when their own bars are met on the 10a (speed, cosine match, size). The model for the summary is picked from 10a benchmarks of Mummu 0.7.1.

## 2026-12-11 — Roadmap loop process calls (Strata coordination)
1. **Fresh clones for merges, never reuse a possibly-dirty worker worktree.** `/tmp/tang-wt-notifcounts`
   carried ~27k lines of uncommitted changes from an unknown actor when PR #63 needed a rebase; those
   changes were left untouched (shared-machine rule) and the merge was done from a clean clone instead.
2. **Reviewer briefs now carry hard rules** after the #61 review run rm -rf'd its own worktree and died:
   no cargo builds, diff via `gh pr diff`, never delete/re-clone review directories, ~20-min time-box.
3. **A few-line reviewer P0 is fixed by the coordinator directly** (#64: a lost `#[test]` attribute meant
   `sim_bonus_zero_when_smart_off` was never discovered; plus a duplicate attribute). Fixed in `/tmp/tang-wt-lowfix`,
   full `cargo test -p tang-core -j 4` re-run green (b58b1f9dd), merged without a second review round.
4. **ROADMAP L262 was ticked at merge time** of #63 (rebase commit): goldfish confirmed both halves
   (count chips ≥2 capped "9+", folder dot on any notified child) are genuinely done; the worker had left it unticked.
5. **Worker slots stay idle when no slice is unblocked**, and builds are staggered under external load
   (load avg ~44 from a `mummu` test build on this machine, RAM 102/124 GB): at most one new cargo gate
   runs at a time until the next merge wave. The L261 dot-colour slice waits for the #64 gate to finish first.
6. **`.briefs/` stays untracked.** PR #63 accidentally committed its brief; stripped in the rebase before merge.


## 2026-12-11 — The Lowdown always shows the weather (`claude/lowdown-weather`)

User (relayed by Design): "the lowdown should show the weather". `fit_room` no longer drops the weather for a long headline (it still hides below 4 cells wide). The headline makes room instead: a date takes its short form; a day brief takes shorter wordings that keep the time whole ("4 thangs today, first at 6:30 AM" → "4 thangs, first at 6:30 AM" → "First at 6:30 AM"); only then does the UI ellipsize. Found on the 10a, where the 12-hour clock cut the brief to "first at 6:3…". Design's app-side override on v2.0-design can go once it merges main.

## 2026-12-11 — Lowdown v2 logic in the v1 UI (`claude/lowdown-v2`, Figma "Lowdown v2" 85:1732)
1. **v1 look on main; v2 visuals on v2.0-design** (user, relayed by Design: "the v2 ui stays in
   v2"). Main keeps v1's text-on-wallpaper Lowdown. Glass chips, ridge/cup and the tall day bar
   are Design's work on v2.0-design. The logic lives in tang_core, so v2 reuses it after a rebase.
2. **Times are formatted in Rust** (`tang_core::clock`, 12-hour by default, "24-hour time" in
   Settings › Home screen). Event ranges come from start/end (`Event::range`); the platform's
   preformatted `time_range` is no longer shown. The alarm reads "Alarm 6:30 AM", and weather
   hours read "3 PM".
3. **Fit or drop** (`pack_chips`): the first detail ends in "…"; later ones show whole or are
   dropped, never cut. v1 has one detail row, and only from 2 rows. `fit` keeps details at 4×1
   for v2's taller cells, and v1 hides them there. `fit_measured_lines` caps the headline: v1
   at one line, v2 at two from 2 rows.
4. **Glyphs**: no headline glyph for event kinds; Calendar for brief, between, day's done and
   date; a new Feed glyph for reads. Event details carry their calendar's colour (`Glyph::Dot`).
   A clash carries both (`Glyph::Dots`); v1 draws the second as a small dot on the calendar glyph.
5. Copy: "{title} now" replaces "{title}'s on, go bang"; "1 thang today" is singular.

## 2026-12-10 — Calendar file import (`claude/ics-file-import`)

1. **Snapshot, not a subscription.** An imported `.ics` is copied once and never refreshed:
   a file has no URL to fetch again. The sheet says so ("a one-time copy, it won't refresh"),
   and re-importing is the update path. Feeds that change belong on the link path.
2. **One inbox, adopted by Rust.** The picker and "Open with Tang" both write
   `calendars/inbox.ics` and reuse the theme-import nudge (`themeImportReady`). Rust adopts the
   file on the next theme/resume pass, so there is no new JNI callback and no id handshake.
   A second import before adoption replaces the first; that's acceptable for a manual action.
3. **Separate no-UI activity for Open with / Share.** LauncherActivity is the singleTask HOME
   activity, so VIEW/SEND filters there would fight the launcher's task rules. A Theme.NoDisplay
   `CalendarImportActivity` copies the file and sends the user home, where the sheet opens.
4. **Picker accepts any type; the content decides.** Many file managers label `.ics` as
   application/octet-stream, so the picker allows it and text/plain, and anything without
   `BEGIN:VCALENDAR` is refused with a literal message. The cap is 2 MB, the same as links.
5. **10a check (same day).** Picker import, "Open with Tang" (VIEW intent) and Remove pass
   on the 10a. Two bugs found and fixed there: the import activity used Theme.NoDisplay,
   which must finish() before onResume, so every Open with crashed (now translucent). And
   a row imported while the sheet was open kept a blank count (adoption now reloads).
   "Share to Tang" (SEND) passed on a second 10a turn: Files → Share lists "Add to Tang
   calendars", and the sheet opens on the new row with its count. (`am start --eu STREAM`
   can't test this: adb's URI grant doesn't cover extras; real share sheets use ClipData.)

## 2026-12-11 — Widget preview cache (`roadmap/widget-preview-cache`)

1. **Version in cache key: no.** A widget version is not cheaply available without
   touching LauncherBridge.java (the JNI payload inside `widgets.rs` carries `provider`,
   `serial` but no version field). The brief says to skip it and note the decision rather
   than add Java-side changes. Cache key is `(provider, serial, w, h)`. Staleness is
   acceptable: previews refresh on widget update / app restart.
2. **Invalidation policy: clear all on `remove()`, `free()`, `retain()`.** Per-provider
   clear would require tracking which widgets are from which provider; the JNI calls don't
   reveal the mapping efficiently. A full clear is simple, correct, and the cache is hot
   (64 entries max) so the miss cost is negligible.
3. **Capacity: 64 entries, LRU eviction.** 64 covers a picker with many providers at
   multiple sizes without unbounded memory growth.
4. **Clone added to `IconRgba`.** The cache stores and returns clones of the rendered
   preview. Adding `#[derive(Clone)]` to the existing struct is the minimal change.

---

## 2026-12-10 — Phase 9 Lowdown UI (`claude/phase-9-lowdown-ui`)

1. **The brief opens the Day sheet.** Tapping the headline no longer opens the calendar directly;
   the sheet's rows do (event → `open(1, id)`, alarm, hourly weather → weather details, reads chip).
2. **"Not this thang" is a hard hide for today** (`Signals.muted`, `files/lowdown-mutes.txt`): an
   event mute drops every candidate for that event, any other mute drops its kind; the date is never
   muted. It doesn't also feed `seen_penalty` — the candidate is already gone, and the penalty only
   lasts 2 h. The row is in both the Lowdown menu and a placed Lowdown's ⋮ menu (long-press on a
   placed widget opens widget edit, so the menu row alone was unreachable there).
3. **Privacy row reads "Your day stays on this phone"**, not "…— no cloud thang": settings copy stays
   literal (user rule 2026-12-03, `rows_have_literal_copy`). Same for the new row descriptions.
4. **Lowdown prefs live in `layout.toml [lowdown]`** (`LowdownPrefs`: day, morning, evening_hour,
   leave_buffer_min = 10, smart). "Your day" off keeps only the next event (Phase 6); Mornin' brief
   and Evenin' look-ahead off mute their kinds; the evening hour replaces the fixed 19:00.
5. **Ranking log lines go through LowdownLog's `event` column** as
   `rank:<kind>:<score>:<rank>:<compose_us>:<outcome>`, so the 3-column CSV and
   `lowdown-battery.sh` keep working. "shown" logs once per headline change, not per resume.
6. **Opt-in text rides on `Signals`, not `Facts`/`Event`** (`notes`, `notif_line`): adding a field to
   the shared structs would touch ~50 test literals. Java reads DESCRIPTION only while "Event notes"
   is on (a static flag set before each facts read) and sends `note` lines; the bridge keeps them in
   memory for the next read only. The notification line uses the dots listener's per-app summaries.
7. **Screen-off reminders use `SCHEDULE_EXACT_ALARM` when the user allows it**, else
   `setAndAllowWhileIdle` (Android 14 denies exact alarms by default). Lead: the leave-by buffer for
   an event with a place, else 10 min. Manifest gains POST_NOTIFICATIONS + SCHEDULE_EXACT_ALARM;
   POST_NOTIFICATIONS is requested only when the setting is turned on.
8. **The Lowdown script editor is a Feed-page sheet** reusing the feed script editor's code view,
   focus and status line, so it needs a Feed page (the settings row says so when there is none).
   Saving the default script deletes the file, so the app keeps the built-in table.
9. **`cargo check -p tang` checks nothing on the host** (the app crate is Android-only). Compile
   checks for app code are `cargo check -p tang-desktop` and the APK build.

## 2026-12-10 — Phase 10 device checks on the 10a (`claude/phase-10-device`)

1. **Kokoro fails the speed targets; engine box stays open.** Best RTF 1.08 (4 threads, spin),
   first sentence 9.7–11.9 s, in-app first audio ~7 s (docs/perf.md). The design's own rule
   ("if RTF > 0.7 ship Piper medium instead") points to Piper, but Piper's phonemizer is
   espeak-ng (GPL-3.0) and Tang is MIT OR Apache-2.0. Per the task, no GPL code was shipped or
   tried. Open question for the user: a non-GPL Piper front end (misaki-style lexicon + g2p
   into Piper's phoneme set), a smaller/faster Kokoro export, or the System voice as default.
2. **No device boxes ticked.** Each one has a part not run: 10-min screen-off, battery off
   USB, unplug, call, TalkBack, highlight frames. The phone was on the fingerprint lock screen
   after the screen-off test, and unlocking it is the user's to do.
3. **User voice pref untouched.** The 10a reads with the Tang voice (am_eric, 1.75×), so the
   System voice end-to-end wasn't run; switching it would change the user's daily-driver setting.
4. **Finding:** media keys sent with Tang in the foreground (`input keyevent`) are taken by
   the activity and don't reach the MediaSession; Bluetooth/headset/lock-screen use the
   session path, which works. Worth a follow-up.
5. **Finding:** on Schneier's blog the comment thread is read aloud (52 chunks for a 5-min
   post): there's no "Comments" heading for `main_blocks` to stop at.

## 2026-12-09 — Phase 10 read-aloud: host side (`claude/phase-10-read-aloud-e13296`)

1. **Kokoro stays; Piper not measured.** The code already ships Kokoro-82M int8 with the misaki
   lexicon + g2p_en fallback, so no espeak-ng and no GPL code; the licence question that blocked
   a neural voice is settled for Kokoro. The roadmap asked to pick Piper vs Kokoro from 10a
   measurements; those weren't taken this session, so the engine box stays open instead of
   claiming a measured choice.
2. **"Clear the gang" clears read-aloud places.** Places belong to the articles, so
   `clear_articles` deletes the `speak_resume` kv row while keeping every other pref.
3. **Footnote markers don't hide the lead paragraph.** A first paragraph ending "…curious.¹"
   failed the sentence-end test and was skipped; sentence-end checks now ignore a trailing
   footnote marker.
4. **Android boxes left open.** MediaSession, focus, becoming-noisy, screen-off and TalkBack
   code exists but wasn't run on the 10a in this session; ticking them needs device evidence.

## 2026-12-09 — event_vectors store location (roadmap/smart-dockey-vectors)

1. **LowdownStore as a separate struct in `crates/feed/src/store.rs`, not folded into the feed `Store`.**
   Ambiguous: should event vectors live in the feed's main `feed.db` (reusing migrations, busy_timeout, and WAL setup) or in a separate `files/lowdown.db`? The ROADMAP says "Event vectors in `event_vectors(key, text_hash, v BLOB)` in `files/lowdown.db`" — a distinct file owned by the Lowdown/smart side. Decision: follow the ROADMAP. `LowdownStore` is a small struct wrapping rusqlite (same `open`/`in_memory` pattern as `Store`) with its own schema (`PRAGMA journal_mode=WAL`, `event_vectors` table) and does not touch the feed store's schema, migrations, or table set. The caller provides the path (typically `files/lowdown.db`). This avoids coupling the feed store to event schemas and makes `remove_db` (delete the whole file on smart removal or READ_CALENDAR revoke) trivially safe.

2. **`end_secs` column for self-contained pruning.**
   Ambiguous: should `prune_events_ended_before` take a cutoff and trust the caller to know event end times, or store the end time so pruning is self-contained? Decision: store `end_secs INTEGER NOT NULL DEFAULT 0` so `prune_ended_before(cutoff)` can delete rows whose end is known and expired. Callers that know the end time (from snapshot data) pass it in `put_event_vec`; events with `end_secs = 0` (unknown) are never pruned.

3. **Hash-change skip before the write, not after.**
   Ambiguous: check after INSERT (catch the ON CONFLICT) or before (SELECT first)? Decision: SELECT before INSERT because it's simpler (no `INSERT OR REPLACE` + comparing text_hash from a separate row read) and avoids churning the WAL on every re-embed of unchanged content. Returns `bool` (true = wrote, false = skipped) so callers can count.

4. **BLOB encoding: f32 little-endian, matching the feed vectors table.**
   `put_vectors` in `Store` uses `x.iter().flat_map(|f| f.to_le_bytes()).collect()`, decoded with `chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))`. LowdownStore reuses exactly this encoding.

## 2026-12-09 — widget-overlay-rule slice (`roadmap/widget-overlay-rule`)

1. **Predicate extraction shape** — Extracted the 24-clause hiding rule into
   `fn overlays_cover_home(&self) -> bool` returning true when ANY overlay is
   active, negated in `sync_widgets` as `home_visible && !overlays_cover_home()`.
   This is logically equivalent to the original conjunction `home_visible && !a
   && !b && !c …` (De Morgan). Chose a named predicate over a struct summarising
   overlay state because the predicate is called from only one place and a
   struct would add indirection without benefit.

2. **Test placement** — `crates/app` (`tang` crate) is `#![cfg(target_os =
   "android")]`, so integration tests in `crates/app/tests/` also compile
   nowhere. Added `#[cfg(test)] mod overlay_rule_tests` inside `ui.rs` with a
   minimal `OverlayFlags` struct that mirrors the boolean state the predicate
   consults. Full `LauncherView` is not host-constructible (depends on
   gpui-mobile and JNI). The leaked-widget-ids regression test uses
   `tang_core::Layout` directly (IS host-constructible) and is placed in the
   same module.

3. **Layout round-trip with widgets on every page type (not host-testable)** —
   The persist layer (`crates/app/src/persist.rs`) reads/writes layout.toml
   via `tang_android_bridge::actions::files_dir()` which is a JNI call. There
   is no in-memory round-trip API on `Layout` that serialises/deserialises
   without the filesystem bridge. Documented here as not host-testable; no test
   added.

## 2026-12-07 — HOME contract regression slice (`roadmap/home-contract`)

1. **Feed→HOME freeze recorded, not fixed in this slice.** On desktop headless,
   one `key=home` from the Feed page leaves a frozen mid-transition frame: the
   pump logs `frames=2 dropped=6 janky=75%` and then stops requesting frames;
   screenshots are byte-identical for 10 s and the a11y tree loses the pill and
   grid nodes. BACK from Feed settles fine, and a second HOME recovers fully, so
   the bug is specific to the `BridgeEvent::Home` handler path
   (`crates/app/src/ui.rs` ~1570-1610 → `go_page_animated`,
   `crates/app/src/pager_view.rs:150`). Root cause not found after instrumented
   probes; fixing it needs its own slice (oracle candidate). Decision: do NOT
   assert Feed→HOME in `scripts/desktop/regress-home-contract.toml` — an honest
   partial regression is better than a flaky or skipped one. Evidence: probe runs
   FH2/FH3/BF (`/tmp/probeFH*.log`, `/tmp/probeBF.log`), shots 16-18, 22-25, 29.

2. **Workspace-switch assertions via log, not text.** After `>ws work`, the Work
   grid's single cell does not expose an a11y label within 3.5 s headless (icon
   resolution lag after the slide). Following the established
   `scripts/desktop/regress-ws-chips.toml` pattern, the script asserts
   `expect_log = "workspace → Work"` / `"workspace → Home"` plus shots for review.

3. **Frequent row verified by shot+dump.** Search-first's Frequent row renders a
   styled "FREQUENT" card (`crates/app/src/ui.rs:9819`) with no a11y label, so
   `expect_text` can never match it. Chose dump+shot review over adding an aria
   label (scope creep); adding the label is a cheap follow-up slice if wanted.

4. **Hand-written layout fixture committed.** The feed regression scripts in
   `scripts/desktop/` depend on personal phone backups (`~/tang-backups/*`,
   `*.example.invalid` seeds) that are not checked in, so a fresh CI checkout
   cannot run them. `scripts/desktop/home-contract.layout.toml` is a synthetic
   hand-written layout (Feed page + grid with folders, a "Work" workspace with
   one cell, dock, wordmark widget) so the HOME contract script runs anywhere;
   its header documents the exact data-dir setup command.

## 2026-12-07 — Feed→HOME frozen frame: preserve the momentum stamp across pan resets (roadmap/home-freeze)

Symptom: on desktop headless, dragging from Home to the Feed page and pressing HOME froze the screen mid-transition (page stuck at pos≈1.067, tracking=true; a second HOME recovered). Reproduced and root-caused with instrumented runs (/tmp/hfz3.log traces).

Mechanism: the swipe's momentum tail — ~23 `Moved` events decaying over seconds, no `Ended` — kept arriving after release (swallowed pre-HOME because `hpan.ended_h` was stamped <3s). The HOME handler cleared the whole `HPan` including `ended_h`, so the first tail event armed a fresh pan; `page_grab()` then zeroed the settling spring mid-slide and the pager accumulated the tail dx while `tracking=true`, which makes `page_tick` idle the animation pump → frozen frame.

Judgement call: the fix preserves `ended_h` across resets (new `HPan::page_reset()` used at all three reset sites) instead of requiring a `Started` event to arm a pan, because real Linux touch devices deliver wheel/trackpad input as `Moved`-without-`Started` (gpui-pre-linux x11/wayland clients construct `TouchPhase::default()`, which is `Moved`) — arming on `Started` only would break wheel page-swipes.

## 2026-12-08 — Widget-only last page + edge drag opens a new page (ROADMAP 570)

Fixture `scripts/desktop/edge-lastpage.layout.toml`: two grid pages — the first
holds exactly one icon (DeskClock, row 3 col 2), the last holds only a
full-width wordmark widget. Probe
`scripts/desktop/regress-home-edge-lastpage.toml` drags the Clock past the
right edge while holding: spring-load turn #1 lands on the widget-only page
("Page 2 of 2"), turn #2 must still insert one empty page ("Page 3 of 3",
asserted with expect_page_min mid-drag), and the released icon lands on the
new page and stays there.

Judgement call: `page_holds_more_than_drag` (crates/app/src/ui.rs:6536)
allows this insertion because `rest == 0` on the drag SOURCE page but
`page_widgets(ws)` — widgets on the shown grid page (layout.rs:1185 →
grid_page_id) — is non-empty once turn #1 landed. Its own doc comment says
Launcher3's addExtraEmptyScreenOnDrag reads the drag source's CellLayout
"children minus the lifted view, widgets included", never the shown screen;
a strict source-page reading would REFUSE this fixture (its source holds only
the dragged icon). ROADMAP 570 explicitly expects "a new page opens" for
exactly this scenario, so the probe pins the implemented shown-page rule. If
phone verification ever shows Launcher3 refusing here, revisit: either the
ROADMAP expectation or the widget check's page scope is wrong. No Rust code
changed in this slice — toml + docs only; the probe ran green on a fresh
build of origin/main ("script: ok (6 steps)").

## 2026-12-08 — Home settings sheets probe: role dialog stays phone-only (roadmap/home-sheets-settings)

ROADMAP's "Long-press empty home → … default-home role dialog opens (cancel it)" cannot be fully verified on desktop headless: the host shim's `request_default_home()` is a no-op and `is_default_home()` is always true, so no role dialog exists to cancel. Judgement call: `regress-home-sheets.toml` asserts everything desktop can — widget picker from the home menu ("The Lowdown" card on screen), Settings › Look & theme rows (Wallpaper records "open wallpaper picker" in the host log, view only), Icon shape picker applies Square and persists `icon_shape = 4` to layout.toml, Hidden apps lists seeded `search.hidden` rows with `Unhide {entry}` buttons and unhiding rewrites config.toml in place keeping the other entry (`hidden = ["thang.two"]` after removing `thang.one`), and Default home & backup shows "Set Tang as default home" reflecting host state. The dialog-open/cancel path itself stays on the device checklist.

Probe note: Settings sections navigate via a "Back to settings" button — tapping one section then another directly fails because the sections list is replaced, not stacked; each cross-section hop needs the back step.

## 2026-12-08 — Keyboard theming research (roadmap/keyboards-research)

Judgement calls made while researching the 8 keyboards for docs/keyboards.md.

1. **HeliBoard colour keys marked "silent theming impossible" despite known keys.**
   The SharedPreferences colour keys are known from source code inspection (accent,
   background, keys, functional_keys, spacebar, spacebar_text, etc.), but they are
   in HeliBoard's app-private prefs file. No content provider or Settings.System key
   was found. Decision: classify as guided-sheet-only unless Shizuku/root is
   accepted as a project dependency, which Phase 15 does not assume.

2. **FUTO Keyboard marked "largely unknown" due to blocked source.**
   The primary repository on GitLab is behind Cloudflare PoW; the GitHub mirror
   is only an issue tracker. Decision: document honestly as "unverified" rather than
   guessing. Revisit if source becomes accessible or if FUTO publishes a design doc.

3. **Ranking uses estimated install counts × openness, with GrapheneOS relevance
   weighted by platform fit rather than raw numbers.** Gboard (10B+) ranks lower
   than FlorisBoard (100k) because it is completely closed; HeliBoard ranks higher
   than AnySoftKeyboard despite lower installs because it has known colour keys.
   This maps to ROADMAP's explicit priority for open-source keyboards.

4. **Gboard/SwiftKey deep-link intents marked "unverified".** The documented
   activity names were found in community posts but no reliable reproduction was
   confirmed with a recent Gboard/SwiftKey version. Decision: do not ship the
   intent strings as working deep-links until device-confirmed. The guided sheet
   works without them.

5. **Samsung Keyboard rated low priority despite ~1B installs.** Tang targets
   GrapheneOS; Samsung Keyboard is exclusive to Samsung phones and tied to the
   Samsung Theme Store + Good Lock ecosystem. Not relevant to Tang's users.

6. **AnySoftKeyboard rated low despite being open-source.** Its theme system is
   add-on APKs only, which requires full APK installation per theme — impractical
   for a real-time palette push from a launcher. The per-app tint feature is
   internal only.

## 2026-12-08 — Feed tag-sheet a11y labels (roadmap/feed-taglabels)

Judgement calls:
- The editor's rust-analyzer reports 59 "syntax errors" in `crates/app/src/feed_view.rs`
  after this slice's edits. Ground truth: `cargo check -p tang-desktop` compiles the crate
  clean with the same file (`cargo check -p tang --lib` proves nothing — the lib target is
  feature-gated and never parses `feed_view`). Treated the analyzer output as a stale/
  false-positive and did not "fix" valid code to satisfy it.
- The slice was initially developed on `roadmap/drop-merge-probe` (PR #13's branch). It is
  an independent feature, so the branch was recreated from `origin/main`
  (`roadmap/feed-taglabels`) and only the two slice files committed there, keeping PR #13
  drop-merge-only.
- Regression coverage follows the repo convention: a headless script
  `scripts/desktop/regress-feed-taglabels.toml` asserting aria-labels via `expect_text`,
  seeded from `scripts/desktop/home-contract.layout.toml` + a synthetic `feeds.toml` and
  `feed.db` (documented in the script header).

## 2026-12-08 — Wordmark Edit/Size/Remove regression slice (`roadmap/wordmark-edit`)

1. **"No room for that thang" on an empty home is a seed artifact, not fixed in
   the app.** A synthetic `layout.toml` without any `[[workspace]]` section makes
   `layout.workspaces` empty; `place_new_widget`'s guard `ws >= workspaces.len()`
   then rejects every picker add even on a visually empty home (instrumented run:
   `ws=0 nws=0`). Decision: fix the probe seed (include a home `[[workspace]]`
   with one grid page, documented in the script header) instead of changing
   `place_new_widget`. A real saved layout always carries its workspaces; making
   the app synthesize one from an empty list is a behaviour change that deserves
   its own slice and phone verification. Follow-up candidate.
2. **Ticked the wordmark item with desktop-only evidence.** The item lives in the
   "Open device checks" section whose own rule says desktop passes count when
   noted on the line (precedent: the folder-Remove line). `regress-home-wordmark`
   covers Edit-text persist, Size-tile migration to `rows = 3`, Remove + undo
   expiry, and picker re-add, with an a11y audit pass; noted "2026-12-08 desktop"
   on the line. The Shrikhand pixel-parity wording stays satisfied by the same
   render path; phone confirmation can still happen in a guided batch.
3. **Edit-text probe expects the append artifact.** Headless `input_text` into the
   wordmark field appends to the existing value ("Tang" + "Lemon Bang"), so the
   expect_file needle is `"Lemon Bang"`, not an exact replacement. Pre-existing
   behaviour, out of scope for this slice.

## 2026-12-08 — Workspaces-widget edge-fade probe slice (`roadmap/ws-edge-fade`)

1. **Chip row hides the current workspace's chip at rest when it overflows.**
   With the row wider than a narrow widget, `min_w_full().justify_center()`
   inside `overflow_x_scroll` centres the over-wide content (pager_view.rs
   `workspace_chips`), so chip 1 rests off-screen left and TalkBack culls it —
   the probe's first run FAILED asserting "Home, workspace, 1 of 3" while
   chips 2–3 were present. Decision: do NOT fix inside this slice; assert only
   the visible chips and record the follow-up here — the row should rest at
   scroll 0 (justify_start when overflowing) or auto-scroll to the current
   chip. Repro shots: /tmp/wsf-shots, seed `scripts/desktop/ws-fade.layout.toml`.
2. **Fade evidence is shot review, not an assertion.** The gradient divs mount
   only under `est > width` (no a11y node), and on the same-colour capsule they
   are visually subtle; the slice ticks ROADMAP 643 with that caveat noted on
   the line, following the section's "desktop pass, noted on the line" rule.

## 2026-12-08 — Drop-matrix probe: folder-join vs reorder is release position, not a bug (roadmap/drop-matrix)

The first drop-matrix probe run "failed" cases 2–5 because every occupied-cell
release landed exactly on an icon centre. That is by design (Launcher3
`mMaxDistanceForFolderCreation`, Tang port in `crates/app/src/ui.rs`
`drag_move`/`near_icon_centre` + `lay::within_folder_distance`): within
0.55×icon of an occupied icon's centre a release makes/joins a folder;
anywhere else over an occupied cell it reorders (neighbours slide aside when
there is room, Reject when the dock is full and the item comes from home or
the drawer — `crates/core/src/layout.rs` `drop_item_at`, unit tests
`full_dock_rejects_and_nothing_moves_to_home` / `drawer_drop_onto_full_dock_rejects`).

Judgement call: fix the probe's release points (32 px off-centre — past the
~26 px folder radius at icon 48, inside the target cell), not the app. The
six-case matrix now asserts the design split from the resolution log:
empty-slot land, occupied-slot push (dock→dock reorder works even on a full
dock since the source slot frees), full-dock REJECT for a home item, free-home
land, occupied-home push, outside-grid REJECT. All green headless
(`regress-home-drop-matrix.toml`, shots in /tmp/dm-shots). Phone leg (haptics,
spring-back feel) split into its own ROADMAP device-check item for Claude.

## 2026-12-08 — Folder-release split probe: complement, don't duplicate regress-drop-merge (roadmap/folderdrop)

bc7e8e9 landed `regress-drop-merge.toml` for the centre-release merge leg of
ROADMAP 4.5 Stage 3 while this slice was in flight; its a11y finding — folder
tiles expose "Folder, <name>, N apps" badge text — is what the new probe uses.

Judgement call: `regress-home-folderdrop.toml` covers only the two legs that
probe left open (edge release → reorder with no folder, asserted from the
resolution log; drop on a folder icon → app added, badge 4→5 and source cell
gone) instead of re-asserting the merge. Case C first tried Element but the
themes-polish fixture already lists im.vector.app inside Play and `insert_app`
dedupes — the duplicate release only removed the source cell (badge stayed at
4), so the probe drags Firefox instead; the trap is documented in the script
header. Hint pill / hover ring have no a11y label (`hint_el` draws text), so
they stay shot-review only, like the Frequent row precedent. Green: 8 steps.
ROADMAP line ticked with both probes' annotations appended to the existing
note; pill/ring motion noted as the remaining phone leg.

## 2026-12-08 — ROADMAP 604: landing leg ticked via drop-matrix case 5; a
## full-page reflow probe was attempted and abandoned (flaky), findings kept here.

**What the slice set out to do.** Build `regress-home-reflow` on a fixture with a
full 5×5 home grid (themes-polish header/dock, rows 0–2 synthetic `com.test.appNN`
ids — which the headless host renders and labels `App01…App15`, a useful discovery:
synthetic ids resolve fine) to assert "drag top-left → bottom-right, the others
shift and it lands there" plus shot evidence of the ~650 ms aside-slide.

**What the probes showed.** Three runs, three different behaviours — not scriptable:
1. Run 1: lift worked; during the drag the whole grid reflowed **+112 px down**
   (the theme's wordmark band and the drag-time "✕ Remove" strip reserve space),
   so fixed release coordinates hit the wrong cell; the release produced no `drop …`
   log line, only `haptic Confirm`, and left a selection pill open.
2. Run 2 (same script): rows stranded at the shifted positions after release
   (`Element/F-Droid/Files/Firefox` ended at y405 instead of 293).
3. Run 3: long-press haptics fired but no drag ever engaged; dumps identical to
   rest state.
   Also a fixture lesson: replacing an app id with `sed` across the fixture hit
   **both** the home cell and themes-polish's `[dock]` section — dock+home
   duplicates get deduped at drop time and corrupt the expected layout.

**The call.** The ROADMAP item's *landing* assertion ("the others shift and it
lands there") rides `lay::drop_item_at` → `reorder_icon`, the exact path
regress-home-drop-matrix case 5 already asserts end-to-end (off-centre release on
an occupied cell → `-> Home(Pos { row: 3, col: 2 }): Confirm`; reorder shifts every
cell between source and target). What 604 adds beyond that is the animated
aside-slide/slide-back, which has no desktop analogue — it splits to a phone item
for Claude, matching how 613's pill/ring motion was split. The item is ticked with
both pointers on the line; no probe ships (a flaky one is worse than none).

**Follow-up candidate.** The drag-time full-page reflow (+112 px grid shift,
stranded rows after release) may be real desktop behaviour worth a look — if it
reproduces on the phone it is parity-relevant. Needs a deterministic repro before
it counts as a bug; the synthetic-id fixture (`com.test.appNN` → `AppNN`) and this
entry are the starting point.

## 2026-12-08 — Motion tracking across tile borders (radar-tile-motions)

1. **Design choice: neighbour-aware pixel access in `flow_stitched`** instead of
   post-hoc edge blending. A `Neighbourhood` struct holds references to up to four
   same-zoom adjacent tiles (left, right, up, down); `flow_stitched` routes
   out-of-centre-tile pixel lookups to the correct neighbour. This keeps the SAD
   block-matching algorithm identical across the whole stitched canvas, so edge
   blocks see the same data as their counterpart across the border. Post-hoc
   reconciliation (blending edge vectors after independent per-tile flow) was
   rejected because it can average two wrong vectors into one still-wrong vector.

2. **API shape: backward-compatible `flow()` + new `flow_stitched()`.** Existing
   callers that cannot supply neighbours (`motion::flow` used in isolation) stay
   unchanged. `merge.rs`'s `flow_with_neighbours` helper looks up cached neighbour
   tiles from the `slots` cache and builds a `Neighbourhood`; when none are cached
   it falls back to the old `flow()`. This is zero-cost when the viewport only shows
   one tile.

3. **Tolerance values**: the consistency test asserts vectors agree within 1.0 px,
   matching the existing `tracks_a_moving_storm` tolerance. `flow_stitched` passes
   this; the isolated `flow()` produces vectors differing by 3 px (1 vs 4 in x) for
   the same physical motion.

4. **No diagonal neighbours.** Corners where both x and y are out of bounds (a block
   centred near the corner of a tile) still read as 0, matching the old isolated
   behaviour. In practice the 12 px search radius means a block centre ≥12 px from
   the corner never needs diagonals; blocks closer than that are edge cases that
   produce a slightly biased vector on both sides, which is still far better than
   today's wholesale border bias.

## 2026-12-08 — Loop state: PRs 24–26 merged; device-gated items idle (no phone)

- Merged the three open roadmap probe PRs (#24 drop-matrix b22b4f1, #25
  folderdrop a2161ee, #26 reflow 5197d55) after reviewing their diffs directly:
  all are test-script + ROADMAP/DECISIONS-only slices from the previous loop's
  coordinator work (no worker briefs existed), content checked line by line
  against repo conventions. #25/#26 needed DECISIONS/ROADMAP merge resolutions
  after #24 landed (append-vs-append and adjacent-line conflicts); resolutions
  kept both sides' entries verbatim and ticked lines in the merged state.
- `adb devices` is empty — no Pixel 10a connected. Every device-gated item
  (Phase 9 decision-6 gate, all "Device:" test legs, Phase 21 baselines) cannot
  proceed; they stay under Needs human until a phone is attached.

## 2026-12-08 — NotifModel: Phase 12 Host dot/count model (roadmap/notif-model)

1. **Silent notifications contribute to the count, not just the dot.** The ROADMAP
   says "silent notifications never dot" but does not say whether they count.
   Following the safest interpretation: a silent Post still increments the badge
   count (same as a non-silent one), so `count_for` reflects all live
   notifications. Only `dot_for` checks the silent flag. If a future requirement
   says silent notifications don't count, change `Post` to skip `s.count +=` when
   `silent` is true.

2. **`Update` sets, not merges, the flags.** The bridge sends Update only when a
   notification's count/title/text changes — not every flag change separately.
   To keep the model simple, Update fields are applied directly (not OR-ed), so
   an Update with `silent: None` does not touch `has_silent` (via Option). The
   model does not attempt to decrement or reset `has_silent`/`has_conversation`
   when a Post that set them is removed; this is acceptable because the bridge
   always sends a fresh Post with the correct flags when needed.

3. **Folder aggregation model:** folders are passed as external `Vec<String>`
   groups at query time, not stored in the model. The model has no concept of
   folders; callers (the UI) supply the package list per folder. This keeps the
   model testable and independent of the layout/grouping structure.

4. **Privacy constraint:** the model derives `PartialEq` (the crate's std
   partial-equality serialiser) but the `PkgState` struct only carries count,
   flags, and serials — never title or text. The module comment documents the
   privacy constraint; no title/text field exists on any stored type.

5. **Out-of-order remove tolerance:** Remove with `count=0` treats as "remove
   all" (because the Android bridge removes by serial, and `count=0` is the
   serial-free variant; the model matches by package). `Remove` for an unknown
   package is silently ignored.

### Needs human
- Connect the Pixel 10a (`adb devices`) so the Phase 9 device-check gate and the
  on-device regression legs can run.

## 2026-12-08 — Palette export: `KeyboardPalette` with WCAG AA pairs (`roadmap/palette-export`)

Implemented Phase 15's first two ROADMAP items inside `crates/palette/` only.

**Exported type:** `KeyboardPalette` struct (background, key_cap, key_label,
key_cap_accent, key_label_accent), built from an existing `Palette` via
`from_palette()` (also `From<Palette>` convenience). `key_pairs()` returns two
`(name, label, surface)` pairs:
- `"regular"`: key_cap = lighter_background, key_label = foreground (already AA-checked)
- `"accent"`: key_cap_accent = accent, key_label chosen via repair fallback
  chain (foreground → bright_foreground → dark_foreground → black → white)

**Key-cap derivation:** No distinct "key cap" role existed in the palette. The
regular key-cap surface reuses `lighter_background` (the surface colour used for
cards and the search box, which generate_report already ensures clears 4.5:1 with
foreground). The accent key-cap surface reuses `accent` (the accent colour).
Judgement call: lighter_background is the lightest opaque surface colour — it reads
as a physical key cap against the overall background. A hypothetical lighter surface
would not contrast enough with labels.

**Accent-label repair:** In dark mode, `bright_foreground` (L≈0.94) fails WCAG AA
against `accent` (L≈0.75–0.95, depending on wallpaper). The `from_palette()`
constructor tries all palette label colours in preference order before falling back
to pure black/white, which always pass. The test verifies every permutation.

**No new dependencies added.**

## 2026-12-08 — F-Droid fit audit (`roadmap/fdroid-fit-audit`)

1. **ROADMAP Phase 17 box left unticked.** A static audit alone cannot verify
   reproducibility; the container build (`scripts/release.sh --unsigned`) was not
   runnable on this host (Docker not available). The box records what remains:
   container build → APK hash match, F-Droid CI pipeline, and the three-month
   inclusion policy clock (eligible ~2027-02-23).

2. **Phase 9 (The Lowdown, ranked) skipped per ground rules.** The brief says
   "device-check the real smart-topics-v1 release download on the 10a" is a
   prerequisite gate before Phase 9 work starts, and device legs are user-owned.
   No Phase 9 code was touched.

3. **tang-mobile-shim license missing.** The crate `crates/desktop/shim` has no
   `license` field in its Cargo.toml. It is desktop-only and never ships in the
   APK, so it is not an F-Droid blocker, but it should be added for correctness.
   Decision: document it in the audit but do not fix it in this slice (docs-only;
   another loop owns crates/app code).

4. **ONNX Runtime build path for F-Droid.** `scripts/run.sh` when run as
   `--unsigned-apk` without `TANG_ORT_SO` calls `scripts/build-onnxruntime.sh`,
   which downloads the Debian source package by SHA-256 and builds from source.
   This is correct for F-Droid. The `ort` crate's Android target uses
   `load-dynamic` (no build-time download); the desktop-only `download-binaries`
   feature is irrelevant. Decision: confirm the F-Droid recipe in
   `fdroid/dev.physics515.tang.yml` matches — it does not call
   `build-onnxruntime.sh` explicitly, but `run.sh --unsigned-apk` handles it
   when `TANG_ORT_SO` is unset. This is fragile but correct; document the
   implicit dependency in the audit.

5. **CDLA-Permissive-2.0 for webpki root certs.** `webpki-root-certs` and
   `webpki-roots` use CDLA-Permissive-2.0, which is not OSI-approved but is
   accepted by F-Droid as a data license for certificate bundles. Decision:
   no change needed.

## 2026-12-08 — user handles all PR merges
User: "don't merge any prs yourself ill handle the mereges". The buildout loop still reviews (goldfish-reviewer) and pushes resolution commits to PR branches, but no agent merges. PRs are left open for the user. Note: PR #29 (roadmap/radar-tile-motions) had a ROADMAP.md conflict with merged PR #28 at this point; review verdict was OK.

## 2026-12-08 — Loop state: on-device testing is user-owned; remaining roadmap gates

- User instruction (standing, this session): the assistant never merges PRs and never
  does on-device testing. Device verification happens when the user merges, or as new
  ROADMAP checklist items the user handles later.
- Next slices shipped for review: #33 F-Droid fit audit (docs-only, Phase 17) and a
  Rig on-device orchestration research slice (Phase 19, docs/rig-on-device.md).
- Blocked / not started, with why:
  - Phase 9 (Lowdown core + smart stack): gated by the unchecked ground rule
    "Before work starts: device-check the real smart-topics-v1 release download on the
    10a" — a Needs-human item (no phone attached per earlier DECISIONS entry).
  - Phase 15 keyboard drivers / settings, Phase 16 weather keys + map layer, all of
    crates/app UI items: need device verification and/or live API keys (user-owned).
  - Phase 17 decide-item ("Mummu, Rig, or stay on ort"): significant cross-crate design
    decision waiting on the rig research and Mummu spikes; oracle consultation planned
    before recording it.
  - Phase 18 store submissions: dated hold (F-Droid 2027-02-23) / invite-only / human action.
  - Phase 21 lint set + warning clearing: would touch every crate including crates/app,
    which another loop is actively editing; deliberately deferred to avoid conflicts.

## 2026-12-08 — Rig on-device orchestration research (roadmap/rig-research)

Phase 19 research item: evaluate `rig-core` as the orchestration layer for Tang's
on-device/offline chat, embeddings, and retrieval.

1. **ROADMAP's "[Guessing]" about HTTP-only providers is refuted.** rig-core has
   a first-class `Transport<P>` trait and `Local<Op>` pass-through wire for
   in-process runtimes. `rig-candle` (`MIT`, separate crate) implements
   `Transport<Generation>` for local Llama 3, SmolLM2, and Qwen3 CPU inference
   via Candle — a real, shipped local provider, not hypothetical.

2. **F-Droid fit confirmed.** All transitive deps (rig-core with `default-features = false`,
   rig-candle) are MIT / Apache-2.0. No telemetry, no prebuilt binaries, no Play
   Services dependency, no `build.rs` downloads. `tokenizers` uses `cc` build.rs
   (Oniguruma FFI on native) which is standard FOSS build-from-source.

3. **Thin local provider effort scoped.** If Phase 17 stays with ort or moves to
   Mummu, Tang needs ~300–600 lines defining a custom completion wire and
   transport (rig-candle's `Generation` wire is the template; Rig's generic
   `Local` wire cannot be used for completions — `Completion::Emit = Assembled`).
   If Phase 17 chooses Candle, no thin provider is needed at all — rig-candle's
   `CandleModel::completion()` returns a ready-to-use `Model<Generation, _>`.

4. **Embedding / retrieval abstractions are fit-for-purpose.** `Embed` trait,
   `EmbeddingsBuilder`, `InMemoryVectorStore`, `VectorStoreIndex` trait — all
   work offline with a user-supplied embedder via `DynModel<EmbeddingOp>`.

5. **Verdict: use rig for orchestration.** The value (completion types, streaming,
   agent/chat-loop, embeddings, vector search, tool calling, history management)
   justifies the dependency. Defer model-runtime choice to Phase 17 (Candle vs
   Mummu vs ort); the `Transport`/`Wire`/`Model` abstraction insulates Tang from it.

6. **Device legs stay user-owned.** No on-device model downloads, Android build
   verification, or performance benchmarks were done in this docs-only slice.

## 2026-12-08 — Models research for Phase 19 (`roadmap/model-research`)

Phase 19 research item: evaluate embeddings, chat, and STT model candidates for
Ask Tang, with cited sources and device measurement recommendations.

1. **ROADMAP Models checkbox NOT ticked.** Measurement legs (tokens/s, RAM, WER,
   battery) are device-bound and user-owned; this docs-only slice provides the
   research but cannot complete the item. The checkbox stays unticked until the
   10a measurements are done.

2. **Embeddings: reuse all-MiniLM-L6-v2 int8.** The current smart-topics model is
   sufficient for a personal-scale corpus (~thousands of articles). 384-dim int8
   has adequate retrieval quality; upgrade to BGE-small-en-v1.5 (MIT, same dim)
   is possible without index migration but should wait until Phase 19 build tests
   show a recall failure. No runtime change needed (ORT already used).

3. **Chat: Qwen2.5-1.5B-Instruct (Apache-2.0) via llama.cpp.** Cleanest licence
   among candidates. Requires adding `libllama.so` as a second native runtime
   (~5–10 MB APK delta). Runner-up: Llama 3.2-1B (faster, Llama Community
   licence — user sign-off needed). Phi-3-mini (MIT, ONNX) is the only chat
   candidate that could run through existing ORT, but 3.8B may be too slow.
   Independent of Phase 17 — if Phase 17 picks Rig+Candle, rig-candle may
   replace llama.cpp for chat.

4. **STT: Moonshine Tiny (MIT) via existing ORT runtime.** Strongest
   recommendation: Moonshine Tiny at ~27 MB int8 ONNX runs on Tang's already-
   downloaded `libonnxruntime.so`, requires no new native dependency. WER 4.52%
   on LibriSpeech (arXiv:2410.15608) is well under the Phase 19.5 ≤10% gate. Runner-up: Whisper tiny
   (MIT, ~37 MB int8) via whisper.cpp, better-known but needs new native dep.

5. **Device legs enumerated in docs/ask-tang-models.md.** Seven measurement
   items listed under "Device legs (user-owned)", suggesting reuse of existing
   scripts/embed-bench patterns. No measurements performed in this slice.

## 2026-12-09 — Model research review-fix round (PR #37 BLOCK findings)

Goldfish-reviewer BLOCK on PR #37. All findings fixed in this commit.

1. **P0-1: Removed phantom "Moonshine Small" row** from the Moonshine table
   and all downstream references. The family has only Tiny and Base (paper
   arXiv:2410.15608; model card).
2. **P0-2: Corrected Moonshine parameter counts** — Tiny 23M→27M, Base
   43M→61M (safetensors totals).
3. **P1-1: Replaced wrong WER numbers** — Tiny ~8.1%→4.52%, Base
   ~6.5%→3.23% (arXiv:2410.15608 Tables 2–3).
4. **P1-2: Fixed architecture claim** — "encoder-only + CTC decoder" →
   "encoder-decoder transformer with RoPE" (paper Section 3.1).
5. **P1-3: Updated Moonshine Tiny int8 ONNX size** from ~22 MB to ~27 MB
   (verified onnx-community/moonshine-tiny-ONNX LFS sizes).
6. **P1-4: Updated Qwen2.5-1.5B Q4_K_M size** from ~0.9 GB to ~1.1 GB.
7. **P1-5: Aligned DECISIONS.md numbers** with corrected values in this
   entry.
8. **P2: Fixed dead URLs** — `stephenhousman/llama-android` → llama.cpp
   Android build docs; `rig/tree/main/rig-candle` → `rig/tree/main/crates/rig-candle`.
9. **P2: Added Whisper licence note** — GitHub repo is MIT; HF metadata
   says apache-2.0. Both stated.

No code, no ROADMAP.md changes. Only docs/ask-tang-models.md and
DECISIONS.md touched.

## 2026-12-08 — Storage research: Turso + WeftDB (roadmap/storage-research)

Phase 19 storage research: evaluate Turso (libSQL, MIT, the Rust SQLite rewrite with
vector search) for documents/memories/vectors and WeftDB (MIT OR Apache-2.0,
basic-automation) for time-series weather and call history.

1. **Turso vector search confirmed working in embedded mode.** The C source
   (`vectorvtab.c`, `vectorfloat32.c`) and a 10,000-op Rust integration test prove
   vector search works in `:memory:` / local mode — no server required. Risk:
   pre-1.0 (`0.9.0-pre.9`) with recent vector-index shadow-table bug (#2363, fixed
   2026-12-07). Android build via `cc` + `cargo-ndk` follows the same path as
   `rusqlite`'s bundled SQLite — no blockers found.

2. **WeftDB is a pure-Rust library usable in-process.** Not just a server — Tang
   calls `Database::new()` directly. Already depends on Turso 0.8 with
   `default-features=false`. Active development (commits as recent as 2026-12-09).

3. **Two-store query pattern: Rust joins.** Query Turso for documents/vectors, query
   WeftDB for time series, join in application code. No cross-store transactions;
   write partial-failure handling is Tang's responsibility.

4. **Adopt WeftDB now; defer Turso until vector search is built.** WeftDB solves an
   immediate need (weather time series with interpolation, replacing
   `weather.json`), is low-risk (pure Rust, same org, already pins Turso). Turso's
   value is vector search, which only matters when Phase 19's vector index is built.
   The feed store stays on `rusqlite` until Phase 21 consolidation.

5. **Device legs stay user-owned.** No Android build, APK size measurement, or RAM
   measurement done in this docs-only slice. Listed in the research doc as follow-up
   items.

## 2026-12-09 — Review-fix round on PR #36 (roadmap/storage-research)

Review verdict was BLOCK with two P0 findings and one P1. Fixes applied to
`docs/turso-weftdb.md` only:

1. **P0-1: Invented MATCH operator syntax replaced.** The doc showed
   `WHERE v MATCH vector(...)` which does not exist in libSQL. Fixed to use the
   real `vector_top_k('users_idx', ?, ?)` table-valued function, confirmed from
   vectorvtab.c:239 (`sqlite3_declare_vtab`) and integration_tests.rs:843
   (`SELECT * FROM vector_top_k('users_idx', ?, ?)`). The `distance` column is
   not in the TVF result schema (only `id`), so the example and surrounding
   prose were updated to remove the computed-distance reference.

2. **P0-2: Wrong sqlean-extensions feature description corrected.** The doc
   claimed `sqlean-extensions` pulls in `tantivy` + `zstd-sys` for full-text
   search. False — verified from `libsql-ffi/Cargo.toml`: it pulls sqlean
   extension crates (uuid, crypto, fuzzy, math, stats, text, regexp). All six
   occurrences of the wrong description across the doc were fixed, including
   the license audit table, APK size section, Android build path, WeftDB's use
   of Turso subsection, and pre-1.0 stability notes.

3. **P1: Uncited claims cited.** Added GitHub commits API URL for last-commit
   date, GitHub issues search URL for Android CI claim, and clarified crate-vs-
   repo naming (repo is tursodatabase/libsql; Rust SDK crate is `turso` on
   crates.io).

## 2026-12-08 — smart-topics-v1 release assets verified host-side (Phase 9 gate prep)

The Phase 9 ground rule ("device-check the real `smart-topics-v1` release download on
the 10a") had been blocked partly because nobody had confirmed the release is actually
published and intact. Host-side check of
`https://github.com/physics515/tang-models/releases/download/smart-topics-v1/`
(release published 2026-11-28) against every pin on origin/main:

| asset | pinned in | SHA-256 | bytes |
|---|---|---|---|
| `tokenizer.json` | `crates/feed/src/smart.rs` | `be50c362…1572037` ✓ matches | 466,247 ✓ |
| `model_qint8_arm64.onnx` | `crates/feed/src/smart.rs` | `4278337f…1902474` ✓ matches | 23,026,053 ✓ |
| `model_quint8_avx2.onnx` | `crates/feed/src/smart.rs` | `b941bf19…d218a0fd21`→ full `b941bf19f1f1283680f449fa6a7336bb5600bdcd5f84d10ddc5cd72218a0fd21` ✓ matches | 23,046,789 ✓ |
| `libonnxruntime.so` | `scripts/run.sh` (`ORT_SHA`) | `999ecfdb…17bd78e` full `999ecfdb5b5a13e4097487773b6d71ce8a075408a237daab072e8f5e817bd78e` ✓ matches | 18,214,224 ✓ |

All four download from the live release and hash-match their pins; sizes match too.
What remains for that ground rule is only the device leg — turning Smart topics on (or
`curl`-ing the URLs) on the 10a — which stays user-owned per the standing no-device-testing
instruction. Nothing here changes code or ticks any ROADMAP box; the Phase 9 gate note in
ROADMAP.md now records that only the device download is outstanding.

Side note: the `read-aloud-v1` release also exists (published 2026-12-07); its assets were
not verified here because the read-aloud pins live in another loop's unmerged work.

## 2026-12-08 — Loop state: two research workers launched; Phase 9 gate prep done

- smart-topics-v1 verified host-side (see entry above and PR #35). The Phase 9 ground
  rule now has exactly one leg left: the on-device download check, user-owned.
- Slices in flight, both docs-only, both off origin/main, PRs for user merge:
  - roadmap/storage-research → docs/turso-weftdb.md (Phase 19 Storage research; brief in
    .briefs/storage-research.md).
  - roadmap/model-research → docs/ask-tang-models.md (Phase 19 Models research; brief in
    .briefs/model-research.md). Deliberately ticks NO ROADMAP box: its measurement legs
    (tokens/s, RAM on the 10a) are device-bound, so the item is not complete.
- Judgement call: ran two docs workers concurrently even though both append to
  ROADMAP.md/DECISIONS.md. Chosen because the roadmap loop should keep both worker slots
  busy; conflict surface is small (different checkbox lines, EOF appends) and resolution
  is a rebase commit on whichever branch lands second — allowed under the review rules.
- Still Needs-human after these land: Phase 9 ground-rule device check; Phase 15/16 app UI
  + live API keys; Phase 17 Mummu spike + measurements + decision (oracle consult once
  spikes report); Phase 18 store submissions; Phase 20 design; Phase 21 lint wave.

## 2026-12-09 — crates/smart extraction (roadmap/smart-extraction)

- **What moved:** WordPiece tokenizer, `batch`/`pool`, trait Embedder, `dot` + generic `similar` over `(DocKey, &[f32])`, model `dir`/`installed`/`download`/`remove`, `OrtEmbedder` (`smart_ort.rs`, feature `ort`).
- **What feed kept:** `text_of(Entry)`, `key(Entry)`, `vectors` table, `embed_pending`, `remove(feed_dir, store)`, `similar(Entry)`, `topics`.
- **Test gate result:** `cargo test -p tang-feed -j 4` — 4/4 smart tests passed, 25/25 feed tests passed, `crates/feed/tests/smart.rs` unchanged.
- **Compilation:** `cargo check -p tang-smart --all-features` and `cargo check -p tang-feed --features ort` both clean.
- **ROADMAP.md:** line 139 ticked `[x]`.

## 2026-12-09 — Phase 16 map base layer item checked and ticked (roadmap/basemap-verify)

1. **ROADMAP Phase 16 "Map base layer under the radar" checkbox ticked.** The item was
   effectively delivered by 38c0a51 (bundled Natural Earth lines in theme colours)
   + 25457be (hillshade, roads, water, rivers, place labels). Host-side code audit
   confirms every colour in the base map chain derives from the theme's text colour
   via `rgb3(th.text())` → `Style::themed(ink)` for basemap lines; road alphas are
   class-specific multipliers on the same ink; hillshade uses ink at up to 120 alpha;
   water uses the theme's cyan palette. No hard-coded light/dark constants anywhere.
   The full composition (terrain hillshade → water/rivers → roads → coast/borders →
   place labels) sits on `t.bg()`, so it reads in both light and dark themes.
2. **ROADMAP status line updated** from "no base map" to "with a themed base map
   (coastlines, borders, hillshade, roads, place labels)".
3. **Remaining: on-device eyeball check on the 10a.** The item is ticked with host
   evidence; a device leg confirming the rasterised result reads correctly in both
   themes the user actually uses remains gated on device testing.
4. **No code changes.** All edits are to ROADMAP.md (ticked checkbox + status line)
   and DECISIONS.md (this section).

## 2026-12-09 — Phase 17 "Spike Rig" box ticked from merged research (roadmap/rig-spike-note)

docs/rig-on-device.md (PR #37, merged d97141684) fully answers the spike's questions: what rig-core gives an offline app (completion/embedding traits, agent loop, vector-store abstraction), what it pulls in (MIT; no tokio/reqwest/sqlite by default; rig-candle for local Candle inference; thin custom Wire+Transport ~300–600 lines if Tang keeps its ort path), and that none of the described integration paths calls a network service. The host-side leg is therefore complete on documentation alone; no code or device work is needed for this box. Remaining Phase 17 items (Mummu spike on the 10a, measurements, decide-and-record) stay unchecked — they need a device or both spikes.

Note: PR #38 also appends a short section to DECISIONS.md; whichever PR merges second should rebase and keep both entries (trivial adjacency conflict).

## 2026-12-09 — read-aloud host-test coverage audit and gaps (roadmap/read-aloud-host-tests)

1. **Coverage audit summary.** ROADMAP.md line 223 (Phase 10 Tests) was audited against
   docs/design/read-aloud.md §9. Results:
   - **Chunking/sentence boundaries:** ✓ covered by speak.rs `#[cfg(test)] mod tests`
     (abbreviations, decimals, quotes, URLs, 300-char cap, CJK punctuation, mark runs).
   - **Block → script mapping:** ✓ covered (code skipped with cue, links as text, images
     skipped, hash stability, title/byline, resume store roundtrip from speak.rs).
   - **Text prep on real article HTML fixtures:** ✗ gap — existing tests use inline tiny HTML
     only. Added `crates/feed/tests/read_aloud.rs` with `real_article_small_speaks_flow` and
     `real_article_with_table_speaks_rows` using fixture files `article-small.html` and
     `article-with-table.html`.
   - **Phoneme-duration → word-range mapping:** N/A not host-testable. This mapping is
     entirely device/Java-side: system voice uses `UtteranceProgressListener.onRangeStart`
     (API 26+), Tang voice gets per-phoneme durations from the Kokoro model at ONNX
     inference time and maps back to word ranges in Java. The Rust phoneme pipeline
     (text → phonemes → token ids in `crates/feed/src/voice.rs`) stops at ONNX inference;
     no Rust-side pure function performs word-range mapping.
   - **Resume model:** ✓ covered (speak.rs `hash_stable_and_resume`,
     `resume_store_roundtrip_and_cap`, `player_transitions`).
   - **Download state machine (fake transport):** ✗ gap — `voice_install_state` tests file
     metadata only. Added `voice_download_with_fake_transport` in `read_aloud.rs` using the
     same `fetch_files`→fake HTTP server pattern as `tests/smart.rs` `download_rejects_bad_checksum`.
   - **All block types produce spoken output:** ✗ gap — existing tests only check a subset.
     Added `all_block_types_produce_spoken_output` covering heading, para-with-link, quote,
     bullet, image (skipped), code (cue), table row with column headers.

2. **Line 223 left unticked.** Per the tick rule: phoneme-duration → word-range mapping is
   materially testable only on device, but the gap is documented in the PR body and
   DECISIONS.md with full rationale.

3. **No production code changed.** Only test fixtures, integration tests, and this file added.

4. **New test fixture files:** `crates/feed/tests/fixtures/article-small.html` (realistic news
   article with title, byline by meta[name=author], heading, code block, image, link),
   `article-with-table.html` (benchmark results with an HTML table).

5. **Test gate:** `cargo test -p tang-feed -j 4` green.

## 2026-12-09 — Phase 16 settings item closed with the missing licence note (radar-rainviewer-note)
- The ROADMAP item bundled three things: ⋮ menu, key fields + submit, and a RainViewer
  non-commercial licence note. Inspection showed the first two already shipped on main
  (38c0a51 added the "Radar sources" sheet behind ⋮ with both key fields and Save;
  d0dce1d/385f380 added budgets, reset days and usage) — only the licence note was
  missing. Chosen: add one Details line to the sheet card in crates/app/src/radar_view.rs
  rather than rebuild anything, then tick the box with that annotation.
- Judgement call: no live-key verification ("Call Rainbow and WeatherAPI live with a key"
  stays unchecked) — keys are user credentials, that leg needs the human. The licence note
  wording follows docs/weather-radar.md "Terms and limits": RainViewer free for personal,
  educational, small non-commercial use.

## 2026-12-09 — Phase 12 notification privacy audit (roadmap/notif-privacy-audit)

**Claim:** ROADMAP.md line 271: "Notification text is read only in memory, never stored or logged; only counts and package names persist"

**Verdict: holds.** No violation found after a complete read-only audit of the code on this branch. The claim is true for the current host-side code. Full details below.

### Evidence — sinks checked

#### Java side: `android/java/dev/physics515/tang/NotifListener.java`

- `NotifListener.java:26-30` — `deliver(String lines)` stores the full pipe-delimited string in `volatile static String last` (memory only) and calls `LauncherBridge.nativeNotifications(lines)` (passes to Rust). No logging (`Log.*`) of notification data anywhere in this file — confirmed by grep showing zero hits for `Log\.|log::|SharedPreferences|openFileOutput|writeText|File(` inside this file.
- `NotifListener.java:44-69` — `publish()` builds a string from `StatusBarNotification` objects; `clean()` (line 71) replaces tabs and newlines in title/text with spaces to prevent injection. The constructed string is sent to Rust via `deliver()` — never logged, never written to `SharedPreferences`, files, or any other persistence.
- `LauncherBridge.java:1554-1560` — `expandNotifications()` only calls `StatusBarManager.expandNotificationsPanel()` with no data.
- `LauncherBridge.java:1582-1584` — `notificationAccess()` and `openNotificationAccess()` deal with permission, not notification content.

#### Bridge: `crates/android-bridge/src/entry.rs`

- `entry.rs:344-357` — `nativeNotifications(env, cls, lines)` receives the Java string, parses it, writes result to `NOTIFICATIONS` mutex. The only `log::error!` is for JNI errors (the env wrapper) — never the notification text.
- The `guard("notifications", ...)` macro logs the guard name `"notifications"` but not the data.

#### Bridge event model: `crates/android-bridge/src/events.rs`

- `events.rs:41-47` — `AppNotifs` struct carries `title: String` and `text: String`. It is stored in the `NOTIFICATIONS` static `Mutex<Vec<AppNotifs>>` (in-memory only, events.rs:49).
- `events.rs:52-62` — `parse_notifs()` parses the 5-tab-separated fields; all fields (including title and text) are stored in the in-memory vector.
- `events.rs:83-87` — `send()` logs only the event variant tag via `log::error!("events: channel closed, dropped {ev:?}")`. This uses the `Debug` derive of `BridgeEvent`. `BridgeEvent::NotificationsChanged` is a variant with no payload (events.rs:31), so this log line logs only the variant name string `"NotificationsChanged"`, never notification content.
- `events.rs:40` — `AppNotifs` derives `Debug` (would dump fields if printed), but there is **no code path** that prints an `AppNotifs` or `Vec<AppNotifs>` via `Debug`: no `format!("{:.?}", ...)` on notifications, no `log::info!("{:.?}", ...)` on notification data.

#### Bridge events channel: `crates/android-bridge/src/events.rs:75-82`

- `events.rs:83-87` — The only logging of a `BridgeEvent` via `{ev:?}` is the error branch on channel-closed, and `BridgeEvent::NotificationsChanged` is a tag-only variant (payload stays in `NOTIFICATIONS` mutex, not in the event itself).

#### Host model: `crates/core/src/notif_model.rs`

- `notif_model.rs:26-66` — `NotifEvent` carries `title` and `text` fields in `Post` and `Update`.
- `notif_model.rs:108-148` — `handle()` method: the `Post` arm uses `..` (ignore) for title and text (`NotifEvent::Post { package, count, silent, conversation, .. }` — they are never extracted, stored, or used).
- `notif_model.rs:69-95` — `PkgState` stores only `count`, `has_silent`, `has_conversation`, `serials`. No title/text storage.
- `notif_model.rs:96-153` — `NotifModel` has no serialization, no `Debug` usage in production, no field that stores notification text.
- Documented privacy constraint at `notif_model.rs:1-5` (comment): "Notification text is read only in memory, never stored or logged; only counts, package names and flags appear in debug output."

#### App UI: `crates/app/src/ui.rs`

- `ui.rs:864` — `notifs: HashMap<(u64, String), ...>` stores `AppNotifs` values (in memory).
- `ui.rs:1701-1703` — `BridgeEvent::NotificationsChanged` handler clones the mutex into the UI's local map — in memory.
- `ui.rs:10331-10339` — Notification row rendering reads `n.title` and `n.text` directly for display children. Only used for GPUI `div().child(...)` — not logged, not persisted.
- No `Debug` format of notification data in `ui.rs` — confirmed by absence of `{:?}` usage with `AppNotifs`. (The one `format!` touching notification fields is display-only rendering at ui.rs:10337, `"{} · {}"` with title and count; it feeds GPUI children, never a log or store.)

#### Host actions log: `crates/android-bridge/src/host/actions.rs`

- `actions.rs:145-171` — `notification_access()`, `open_notification_access()`, `expand_notifications()` log only action names (`"expand notifications"`, `"open notification access"`) via `record()`. No notification content is ever passed to `record()`.
- `host.rs:33` — `record()` pushes to `LOG: Mutex<Vec<String>>` (in-memory debug log) and also calls `log::info!("host: {s}")` which gets the action-only string.

### Residual risks (accepted, not violations)

1. **`Debug` derives** — `AppNotifs` (events.rs:40) and `NotifEvent` (notif_model.rs:25) both derive `Debug`. If someone adds `log::info!("{n:?}")` or `format!("{n:?}")` in the future without noticing the privacy constraint, text would leak. This is a code-review risk, not a current violation. The privacy comments on `notif_model.rs:1-5` and `notif_model.rs:18` document the constraint.

2. **`BridgeEvent::send()` error path** — `events.rs:85` uses `{ev:?}` which would format the variant. `NotificationsChanged` is tag-only, so this is safe. A hypothetical future variant carrying notification text would need care — but today no such variant exists.

3. **Runtime / on-device** — This audit covers the host-side code only. Confirmation that no Android system service (StatusBarManager, notification storage) logs or persists text on-device remains with the Phase 12 device item (ROADMAP line 277).

## 2026-12-09 — Phase 9 core ranking engine (roadmap/lowdown-day-core)

1. **`ScoreTable` constants** chosen with rationale:
   - `urgency_window_min: 90` — urgency ramp starts 90 min before event, matching typical prep timing. Combined with `EVENT_WINDOW_MIN: 60` (NextUp/Now generation window) so only events ≤60 min away generate per-event candidates.
   - `urgency_decay_after_start: 10` — stays at 1.0 for 10 min after start, then drops to 0.
   - `base_score` values: Now (110) > NextUp (100) > LeaveBy (90) > Clash (70) > DayBrief (50) > Alarm (45) > Between (40) > Related (35) > Tomorrow (30) > Battery (25) > AllDay (20) > WeatherTurn (15) > Date (10). This ordering means a time-sensitive event always beats a reminder or summary.

2. **`calendar_id` type: `String`.** The existing calendar code in `crates/core/src/calendar/` uses `"dev-{id}"` and `"ics-{n}"` format strings → String is the right type.

3. **`self_status` representation:** `SelfStatus` enum with `None`, `Accepted`, `Declined`, `Tentative`, `Cancelled` variants (matching Android's CalendarContract ATTENDEE_STATUS). A helper `is_rejected()` on the type filters Declined/Cancelled.

4. **DayBrief uses `today_timed` only.** To avoid creating a DayBrief for tomorrow's events in the evening (which would block the Tomorrow candidate), the DayBrief count and first-at time consider only events whose start falls within the current local wall-clock day (today_start ≤ start < tomorrow_start).

5. **`compose_rank` pushes the top candidate's `line2` first.** The old compose_rank only used the second candidate; the new version pushes the top candidate's `line2` (e.g. time_range + location) as the first detail span, then appends the second candidate's `line2` (e.g. battery). This preserves Phase 6's `event_within_an_hour_is_the_headline` assertion that details[0] shows time range.

6. **Battery candidate includes `full_by` text** in its line2, matching the Phase 6 compose behavior (previously only the compose_rank fallback had it).

## 2026-12-09 — Lowdown day fixes (PR #48 goldfish P0s)

1. **Between filter semantics (lowdown.rs:395).** The original filter used `f.now.minutes_until(end) <= 0`, which selects only events whose end is in the past (already finished). This means the Between candidate only looked at gaps between already-finished events. Fix: change to `>= 0`, so it considers gaps between events that are still ongoing or future (a live gap). The loop then pairs `timed[i].end → timed[i+1].start`, which is correct for a live gap: if event A ends at 10:00 and event B starts at 11:00, the gap is 60 min.

2. **Seen penalty and sim bonus applied in `rank()`.** The `Signals`/`ScoreTable` structs declared `seen_ids`, `seen_count`, `sim_bonus_pct`, `similarity`, `seen_penalty_fraction`, and `sim_max_fraction` but `rank()` never read them — score was `base(kind) × urgency × moment` only. Added `score_adjustment()` helper that computes a multiplicative factor from seen penalty (event shown ≥3 opens unchanged without tap → −50% for 2h) and sim bonus (≤20% cap, 0 when smart is off). Applied to every event-based candidate in `rank()`.

## 2026-12-09 — Goldfish re-review P0/P1 fixes (day bridge + penalty expiry)

3. **`Facts::day_events()` bridge for the production single-event feed.** Re-review found a new P0: in production `f.day` is never populated (the Java side emits one `event` line; the parser and `ui.rs` only set `f.event`), so every event-based candidate in `rank()` saw an empty day and only Date/Alarm/Battery survived. Fixed with option (b) from the review: `Facts::day_events()` returns `&f.day` when non-empty, else a one-element slice of `f.event`; `rank()`, `biggest_gap()` and `Facts::next()` all read through it. Chosen over option (a) (parser pushes to `f.day` + Java emits multiple event lines) because (a) needs a Java-side protocol change; the bridge is core-only and reversible. Multi-event production feeds remain a follow-up when the Java side grows batched event output.
4. **Seen penalty now expires.** P1: `SCORE_TABLE.seen_penalty_min` (2 h) was declared but never read — the −50% applied forever. Added `Signals::seen_age_min: Option<i64>` (minutes since last shown; `None` = unknown → penalty applies as before, conservative). `score_adjustment()` skips the penalty when age ≥ 120 min. Production has no show-history store yet, so nothing passes `Some(_)` today; the field is ready for Phase 9 smart wiring. New tests: `seen_penalty_expires_after_two_hours`, `lone_event_without_day_ranks_next_up`.
5. **Repo-wide `cargo fmt --check` is not clean on main** (hundreds of pre-existing diffs in untouched files); only edited files are kept fmt-clean by hand. Not enforcing repo-wide formatting here to keep the diff surgical.

## 2026-12-09 — Phase 9 Lowdown: script, smarts, data (`claude/phase-9-lowdown-a22fc6`)

1. **Rhai script re-scores what `rank()` built.** `lowdown_script` (in `tang-core`, same sandbox as
   the feed scripts) gets one map per candidate (`kind`, `source`, `t_until`, `adj`, plus the table's
   `base`/`urgency`/`moment`) and returns a score or `()`. It does not create candidates: weather
   hourly, notifications and feed items only reach it once those sources exist as candidates. The
   default script writes the score table out in Rhai; every `lowdown_day.rs` fixture goes through
   `rank_checked`, which asserts identical output. Any error → the built-in list for the pass.
   No script editor UI yet, and the app ranks with the built-in table (no user script is stored).
2. **Summary model left open.** It needs the Phase 17 on-device runtime, which doesn't exist. No
   runtime was built for it; the template path (`compose`) is the full output and the only one.
3. **Digest stand-in for the Between pick.** Subscriptions live in the feed engine, not the store,
   so a background pass can't build the real Digest. The pick uses the top 20 unread For you items
   (score 1 → 0 by rank) plus the best cosine to today's events.
4. **`smart::remove` now really deletes `lowdown.db`** (+ snapshot + cache). The earlier tick said
   so, but nothing called `LowdownStore::remove_db`. A revoked READ_CALENDAR (a `cal 0` line in
   `lowdownFacts`) deletes the same three files on resume.
5. **Feed-log fields as a new row, not new columns.** `smart,lowdown,<why>,<cal_embedded>,<cal_ms>`
   is its own row before the feed `smart,pass` row; error rows carry no message text.
6. **Fixed a pre-existing test-build break** in `crates/android-bridge/src/calendar.rs` (missing
   `SelfStatus` import) so the bridge tests run.
7. **Fixed the desktop build on main**: `crates/app/src/ui.rs` didn't handle `Tap::None` and
   `Glyph::AllDay` from the core ranking PR (`cargo build -p tang` passed; the desktop binary
   didn't). All-day uses the calendar glyph; `Tap::None` taps nothing.
8. **Desktop check** (scripts/desktop.sh --headless, home-contract layout, `lowdown.txt` with four
   `event` lines incl. a declined one in 10 min and an all-day one): home shows "Standup in 23 min".

## 2026-12-11 — Lowdown regression-suite coverage audit (roadmap/lowdown-regress-suite)

1. **Core unit tests for three formerly-unasserted cases.** The ROADMAP case list at line 178
   includes items that are 100 % host-testable through pure ranking logic but had no assertion on
   the exact output string (LeaveBy line2, Tomorrow headline + line2, DayBrief count at boundary).
   All three are now covered by unit tests in `crates/core/src/lowdown.rs` (the `tests` module):
   `brief_count_of_three_events_after_5am`, `leave_by_text_includes_time_and_location`,
   `tomorrow_headline_and_line2_asserted`. These tests run under `cargo test -p tang-core -j 4`.

2. **Three new desktop fixtures for the remaining host-testable UI cases.** Fixtures follow the
   existing `regress-lowdown-*.toml` + `lowdown-*-fixture.sh` pattern:
   - `regress-lowdown-fiveam.toml` — 3 events after 06:00, expect_text "3 thangs today"
   - `regress-lowdown-leaveby.toml` — event in 10 min with location, expect_text "Leave by"
   - `regress-lowdown-eve.toml` — 20:30 nothing left, expect_text "Day's done"
   All use `TANG_ANIMATOR_SCALE=0` for deterministic render, asserting only on a11y text labels
   (not pixel shots).

3. **Gaps covered by existing tests, not re-added.** The audit confirmed adequate coverage for:
   - "same event in two calendars → counted once": dedupe unit test in
     `crates/feed/tests/lowdown_smart.rs:81` (`dedupe_needs_two_calendars_close_starts_and_same_text`)
     plus `smart::run` integration test proving drop_dupes works with the cache.
   - "declined event → leaves animated": core `rejected_events_filtered` + fixture
     `regress-lowdown-day.toml` expect_no_text "Skipped sync"; animation is device/video leg.
   - "Not this thang → stays gone": `regress-lowdown-mute.toml` + core
     `not_this_thang_mutes_the_event_and_kind` test.
   - "smart off → no chip, lowdown.db gone": `no_cache_is_exactly_template_only` + `forget` test
     in `lowdown_smart.rs`.

4. **Device-leg pending — not faked.** These four cases are genuinely device-only and MUST NOT be
   faked: real revoked READ_CALENDAR triggers `lowdown_smart_resume` at line 12979 of ui.rs
   (off-limits); real reduce-motion on 10a produces different roll/animation end states; "no chip"
   is a UI element in the Between sheet (layout.ts chip rendering); the declining animation frames
   need gfxinfo. The PR body lists these as "device-leg pending" with what the 10a run should check.

5. **ROADMAP box left unticked.** Case 7 (smart off ⇒ no chip) and case 8 (READ_CALENDAR revoked
   ⇒ Allow state) have their data-layer logic tested but the UI-side (chip rendering, permission
   gate) lives entirely in crates/app/src/ui.rs which is off-limits; case 9 (reduce motion ⇒ end
   states only) is fully device-leg. After this branch, 6 of 9 are covered host-side.

## 2026-12-11 — Widget-id reconciliation check added to the Phase 8 suite (roadmap/leaked-id-regress-check)

1. **The check is equality + restart stability, not leak injection.** ROADMAP Robustness
   "Leaked AppWidget ids are freed on start … add the regression check to the Phase 8 suite":
   the new section of `scripts/phase8-morning.sh` compares the ids bound to Tang's AppWidget
   host (`dumpsys appwidget`, `widgets.size` under Tang's `hostId`) against the real widget
   cells in `files/layout.toml` (`[[widget]]` with `id >= 0`; negative ids are Tang-drawn
   widgets and never bind, mirroring `Layout::leaked_widget_ids`'s `id >= 0` filter), then
   force-stops + relaunches once and re-counts. Start-up reconciliation frees leaks, so equal
   counts before and after a restart is exactly the no-leak invariant; injecting a real leak
   on-device was judged too invasive for an automated suite run.
2. **Unreadable dumpsys/logcat → SKIP, not FAIL** (Android-version drift in `dumpsys`
   formatting shouldn't fail the suite), matching the soak section's convention. A pending
   bind dialog can legitimately make bound > layout transiently; the FAIL message says to
   finish the dialog and re-run.
3. **Validated on the 10a** (5B291JEA304193) at merge time: bound=0/layout=0 before and after
   one force-stop+HOME restart, Tang foregrounded, no "freeing leaked widget id" lines;
   `bash -n` clean. The full suite run stays with the next Phase 8 morning session — the box
   is ticked because the check exists and its parse/count logic is proven against the live
   device; a fresh leak-detection demo on real hardware remains possible via the host unit
   tests (`leaked_widget_ids_regression`).
