# Read this thang (read-aloud)

Status: design, branch `read-aloud`. Nothing built or run on device yet.

The user asked for "voice dictation". Dictation is speech-to-text; what they described (the article read *to* them) is text-to-speech. This doc designs TTS.

Confidence tags follow the house rule: [Certain] = checked in this repo, [Likely] = strong inference from public docs I know, [Guessing] = needs the spike in "Open questions" before code depends on it.

## 1. Goal and rules

- One tap in the reader, "Read this thang", starts reading the open article aloud.
- Everything on-device. No cloud TTS, no accounts, no telemetry.
- Two engines:
  - **System voice** (Android `TextToSpeech`): works at once, nothing to download, quality depends on the phone's installed engine.
  - **Tang voice** (neural, opt-in download): better quality, same download rules as Smart topics (unmetered only, progress, cancel, SHA-256 pinned, delete frees it all).
- Synthesis never runs on the UI thread (120 Hz rule). Every sheet, the mini player and the highlight animate in and out (nothing pops).
- Reader edits stay small: a play control in the header plus a highlight/scroll hook. The reader is also being changed on `feed-reading` (themes/fonts), `feed-author` (byline) and `feed-images`.
- Settings live in Feed settings only (one home per setting, `docs/audits/settings-menus.md`). The mini player changes speed and voice *for the session* and writes the same pref, so there is still one stored value with one settings row.

## 2. Engine choice

### Candidates

| Option | Licence | Download (arm64) | Quality | Notes |
|---|---|---|---|---|
| Android `TextToSpeech` | platform | 0 | ok to good (Google TTS) | Instant fallback, word-range callbacks |
| sherpa-onnx + **Kokoro-82M** int8 | sherpa Apache-2.0 [Likely]; Kokoro weights Apache-2.0 [Likely] | model ~90-130 MB [Guessing] + sherpa lib ~5-10 MB [Guessing] | best open model at this size [Likely] | 24 kHz, many English voices in one file |
| sherpa-onnx + **Piper** (VITS) medium | voice licences vary per voice, some non-commercial [Likely] | ~60 MB per voice [Likely] | good, more robotic than Kokoro | very fast; one file per voice |
| sherpa-onnx + **Kitten TTS** nano | Apache-2.0 [Likely] | ~25 MB [Guessing] | fair | smallest; quality below Kokoro |
| Hand-rolled Kokoro on our `ort` | as Kokoro | model only | as Kokoro | we'd write the phonemizer + tokenizer + voice-style loading ourselves |

### Pick

**Tang voice = Kokoro-82M (int8, English) run through sherpa-onnx's C API, called from Rust.** Fallback and default = system `TextToSpeech`.

Why:
- [Likely] Kokoro is the best-sounding Apache-licensed model small enough for a phone, and one model file carries many speakers, so the voice picker costs no extra download.
- [Likely] sherpa-onnx already solves the hard parts we would otherwise write: text normalisation, phonemizing (espeak-ng data + lexicon), voice style vectors, and sentence callbacks. It has a plain C API (`c-api.h`), so a thin `extern "C"` FFI from Rust works the way `ort`'s `load-dynamic` does today.
- [Likely] Speed: Kokoro int8 on 4 big/mid cores of a Tensor-class CPU should land at a real-time factor near 0.2-0.5 (a 4 s sentence in 1-2 s). That is fast enough to stay one or two sentences ahead; the first sentence of an article waits about one sentence's synthesis time (target under 1.5 s). The spike must measure this on the 10a; if RTF > 0.7 we ship Piper medium (or Kitten) as the Tang voice instead, with the same plumbing.
- Piper stays a named fallback rather than the pick because of per-voice licences and lower quality.

### Rust vs Java integration

- **Rust side (`crates/feed/src/speak.rs`, new; runtime in `crates/app/src/feed_speak.rs`, new):** text prep, sentence queue, worker thread that calls sherpa-onnx through FFI and produces f32 PCM per sentence. Testable on desktop with the desktop sherpa build.
- **Java side (`android/java/.../ReadAloud.java`, new):** audio output (`AudioTrack`), `MediaSession`, notification, audio focus, noisy receiver, and the system `TextToSpeech` engine. Android owns these APIs, and the media notification must keep working while GPUI is not drawing (screen off).
- Bridge calls (in `LauncherBridge`): `speakStart(engine, voice, rate)`, `speakPcm(seq, float[] samples, sampleRate)`, `speakText(seq, text)` (system engine), `speakPause/Resume/Stop`, plus callbacks into Rust: `onSentenceStart(seq)`, `onSentenceDone(seq)`, `onWordRange(seq, start, end)` (system engine only), `onTransport(action)` (from notification/headset/focus).
- One playback path for both engines: Rust always owns the sentence list and the current index; Java only plays what it is handed and reports progress. That keeps highlight, resume and skip logic in one tested place.

### APK size: bundle or download

- [Certain] Smart topics already downloads `libonnxruntime.so` (ORT 1.22, ~18 MB) instead of bundling it (`crates/feed/src/smart.rs`).
- Do the same: **bundle nothing.** The Tang voice download = `libsherpa-onnx-c-api.so` + model + `voices.bin` + tokens/lexicon/espeak-ng-data, all from `tang-models` release `read-aloud-v1`, each SHA-256 pinned in a `FILES` table like Smart topics. APK growth = the Java class and Rust code only (well under 1 MB) [Likely].
- **ORT clash risk** [Guessing, top spike item]: one process cannot safely load two different `libonnxruntime.so` builds under the same soname. Options in order of preference:
  1. Build sherpa-onnx against the same ORT 1.22 that Smart topics downloads, host that build on `tang-models`, and share one `libonnxruntime.so` file between features (download once, refcounted delete: Delete in one feature keeps the lib while the other is installed).
  2. If sherpa needs a different ORT version, move Smart topics to that version in the same release (Smart topics is ours to pin).
  3. Last resort: drop sherpa and write Kokoro's front end on our `ort` (row 5 above). More work, smallest download.
- espeak-ng is GPL-3.0 [Likely] and sherpa-onnx links it for phonemizing. Tang has no LICENSE file [Certain]. Downloading a GPL library at runtime is still distribution by us via `tang-models`; the owner must pick the project licence before `read-aloud-v1` is published. If GPL is unacceptable, option 3 with a lexicon-only phonemizer (Kokoro's misaki-style lexicon + simple rules for unknown words) avoids espeak.

## 3. System TextToSpeech fallback

- Engine used when: Tang voice not installed, Tang voice failed to load, or the user picks "Phone voice".
- `ReadAloud.java` holds one `TextToSpeech` instance created lazily on first play (init is async, ~100-500 ms [Guessing]); released 60 s after Stop to free the engine.
- Each sentence goes in as its own `speak(text, QUEUE_ADD, params, utteranceId=seq)`; `UtteranceProgressListener.onStart/onDone` drive sentence highlight, `onRangeStart` gives word ranges (API 26+) for an optional word highlight.
- Speed maps to `setSpeechRate`; voice list from `getVoices()` filtered to installed, offline (`!isNetworkConnectionRequired()`) voices for the article's language. Network voices are never chosen (on-device rule).
- If no offline voice exists for the language, the play button sheet says so and offers the Tang voice download.

## 4. Text prep

Input is the reader's extracted `Article` (`crates/feed/src/reader.rs`: `title`, `blocks`) plus the feed item's title and, once `feed-author` lands, its byline.

- Order: title, "by <byline>" if present (one short pause), then blocks.
- `Heading` → read, with a longer pause after. `Para`, `Quote`, `Bullet` → read (`Inline::Link` reads its text only, never the URL).
- `Code` → skipped, replaced by a short spoken "code block, skipping" cue (copy: "Code here, skip that thang") so the listener knows something was left out. `Image` → skipped; alt text not read (captions are already dropped by the extractor, `figcaption` in `DROP` [Certain]).
- Normalise: collapse whitespace, strip emoji and footnote markers like `[3]`, expand nothing ourselves (sherpa/system engines normalise numbers and dates).
- **Sentence chunking** (pure Rust, unit-tested): split on `. ! ? …` followed by space + capital/quote/digit, but not after common abbreviations (Mr, Dr, e.g, i.e, vs, U.S, etc.) or inside decimals/URLs. Hard cap 300 chars per chunk (split at `;`, `,`, then space) so one synthesis call stays short. Each chunk keeps `(block_index, byte_start, byte_end)` into the block's plain text so the reader can highlight it.
- Output: `Script { chunks: Vec<Chunk>, hash }`, where `hash` (of the plain text) protects resume positions when the article changes.

## 5. Playback model

- Lives in the launcher process. No separate app, no separate process.
- **Background / screen off:** yes. Reading continues with the screen off and outside the reader. Android needs a foreground service for that: a small `ReadAloudService` with `foregroundServiceType="mediaPlayback"` and the `FOREGROUND_SERVICE_MEDIA_PLAYBACK` permission (Android 14+) [Likely]. It starts on Play and stops on Stop / end of article / 10 min paused.
- **Synthesis pipeline (Tang voice):** one Rust worker thread (below-normal priority, 2-4 sherpa threads, never the UI thread) keeps 2 sentences synthesised ahead of the one playing. PCM goes to Java in one call per sentence; Java writes it to an `AudioTrack` (`USAGE_MEDIA`, `CONTENT_TYPE_SPEECH`). Speed change: sherpa's `speed` param for sentences not yet synthesised; queued ones are re-synthesised (cheap, at most 2).
- **Screen off with the Tang voice:** the worker keeps running because the foreground service keeps the process alive; a partial wake lock is not needed while `AudioTrack` plays [Likely], but take one held only between sentences if the spike shows gaps.
- **MediaSession** (framework `android.media.session`, no AndroidX): title = article title, artist = feed name, art = feed icon. Actions: play/pause, skip ±1 sentence (mapped to next/previous), seek ±15 s (fast-forward/rewind), stop. Lock screen and headset buttons work through it.
- **Notification:** `Notification.MediaStyle` on a low-importance "Read aloud" channel. Colours from the wallpaper theme where the system allows.
- **Audio focus:** request `AUDIOFOCUS_GAIN` on play. Transient loss (call, nav prompt) → pause, resume on regain. Permanent loss (another media app) → pause, no auto-resume. Duck → lower volume (system does it on API 26+).
- **Headphones unplugged / BT disconnect:** `ACTION_AUDIO_BECOMING_NOISY` receiver → pause.
- **One article at a time.** Starting another article replaces the current one (its position is saved first).

## 6. UI

All copy follows the -ang voice. All motion animates in and out.

- **Reader header:** a "Read this thang" play icon button next to the existing header actions. While reading, it becomes the pause/stop state of the same button (cross-fade, no swap). This is the only header change.
- **First tap with no Tang voice installed:** reads straight away with the phone voice, and the mini player shows a one-time chip "Want a slicker twang? Get the Tang voice" which opens the Feed settings row (does not download from the reader).
- **Mini player:** slides up from the bottom of the reader (and appears as a pill on the feed page while reading continues there). Controls: previous sentence, play/pause, next sentence, speed chip (0.75, 1, 1.25, 1.5, 1.75, 2x; cycles on tap, long-press opens a slider), voice chip (opens the voice sheet), close (stop). ±sentence beats ±15 s for text, so the player uses sentences and the notification offers both.
- **Voice sheet:** lists Tang voices (if installed) and offline phone voices, each with a 2-second preview line ("Hear the Tang twang"). The pick writes the same pref that Feed settings shows.
- **Highlight + auto-scroll (the reader hook):** the reader exposes one hook, `reader_highlight(block, range)`, that draws a tinted background (theme accent at low alpha, fading between sentences over ~150 ms) behind the current chunk. Auto-scroll keeps the current sentence in the upper third with an eased scroll; if the user scrolls by hand, auto-scroll pauses and a "Back to the bang" chip scrolls back.
- **Resume:** per article, store `(script hash, chunk index)` when paused/stopped. Reopening the article shows "Pick up where you left the thang" on the play button; a changed hash restarts from the top. Finished articles clear their position.

## 7. Settings (Feed settings only)

New "Read aloud" group in Feed settings (per the audit, Feed settings will move to Feed ⋮; the group moves with it):

- **Voice:** current voice; tap opens the same voice sheet as the mini player.
- **Speed:** default speed (the mini player changes this same value).
- **Tang voice:** "Get the Tang voice (~N MB, Wi-Fi only)" → progress bar with Cancel while downloading → "Installed, N MB" with "Delete" (undo toast, since it can be downloaded again). Same rules as Smart topics: refuses on metered networks, resumes on unmetered, pinned SHA-256, partial files deleted on cancel/failure.
- **Read code blocks:** off by default (skip with a cue).

No settings in the reader or mini player beyond session controls that write these same prefs.

## 8. Storage and cleanup

- Files under `files/feed/voice/` (sibling of Smart topics' `files/feed/model/`), manifest of installed files + versions.
- Shared `libonnxruntime.so` (if option 1 in §2 works) lives in a shared dir with a refcount of installed features.
- Resume positions in the feed store, one row per article key; deleted with the article and on Feed reset "Start over".
- No audio is cached: PCM lives in memory for at most 3 sentences.
- Delete Tang voice removes its files, falls back to the phone voice, and keeps the voice pref pointing at a valid voice.

## 9. Tests

- **Unit (crates/feed):** sentence splitter (abbreviations, decimals, quotes, URLs, 300-char cap, CJK punctuation passes through); block → script mapping (code skipped with cue, links read as text, image skipped); script hash stability; resume with matching and changed hash; download manifest/SHA check reusing the Smart topics test helpers.
- **Runtime (crates/app):** queue state machine with a fake engine: play, pause, next/prev at edges, speed change re-queues only unsynthesised chunks, engine failure falls back to the system voice, stop saves position.
- **Desktop smoke:** Kokoro through sherpa on desktop writes a WAV for a fixture article (ignored test, needs the model).
- **Checks:** `cargo test -p tang-feed -p launcher` (touched crates), `bash scripts/check-pops.sh`, `cargo ndk -t arm64-v8a -P 31 check -p launcher`.
- **Device (add to ROADMAP Phase 8 regression suite when collapsed):** first-sentence latency, RTF, frame drops while scrolling the reader during synthesis (must stay ~0 at device rate), screen-off playback for 10 min, call interruption, BT disconnect pause, lock-screen controls, download on metered refused, cancel mid-download leaves no files.

## 10. Build order

1. Spike (no UI): sherpa-onnx Android arm64 against ORT 1.22, Kokoro int8 on the 10a: RTF, first-sentence latency, memory, lib sizes. Decides §2 options and the download size in the copy.
2. Text prep + chunker + tests (pure Rust).
3. `ReadAloud.java` with system TTS, MediaSession, focus, noisy, foreground service. Reader play button + mini player + highlight hook. Ship this alone: it is useful without the download.
4. Tang voice download + settings rows + FFI engine.
5. Voice sheet with previews, resume, polish, device suite.

## 11. Open questions

- [Guessing] Exact Kokoro int8 + sherpa download size and 10a RTF (spike step 1).
- [Guessing] Whether sherpa-onnx builds cleanly against our ORT 1.22 (§2 clash).
- Project licence vs espeak-ng GPL-3.0 (owner decision before publishing `read-aloud-v1`).
- Languages beyond English: Kokoro covers a few more; non-English articles use the phone voice in v1.
