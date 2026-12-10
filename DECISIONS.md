# DECISIONS

Judgement calls for unattended work, per AGENTS.md: date, what was ambiguous,
what was chosen, and why.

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
