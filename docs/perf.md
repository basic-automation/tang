# Performance measurements

## Phase 10 — read-aloud on the 10a (2026-12-10, main @ 8b9cf0a)

**Tang voice speed (Kokoro-82M int8, ORT from the APK, `kokoro_bench` run as the app user, af_heart, 4 sentences = 34.0 s of audio at 1×):**

| threads | XNNPACK | spin | load | first sentence | RTF (synth s / audio s) |
|---|---|---|---|---|---|
| 2 | no | no | 1.25 s | 11.90 s | 1.28 |
| 4 | no | no | 1.20 s | 10.74 s | 1.17 |
| 4 | yes | no | 1.30 s | 10.64 s | 1.19 |
| 4 | no | yes | 1.21 s | 9.66 s | **1.08** (best) |
| 6 | no | yes | 1.22 s | 10.29 s | 1.15 |
| 8 | no | yes | 1.23 s | 10.58 s | 1.19 |

Targets: RTF ≤ 0.33 (≥ 3× faster than speech) and first audio < 700 ms. **Kokoro misses both by 3× and more than 10×.** The first sentence of the bench text is long (~8 s of audio); the in-app tap → first `AudioTrack` start measured **~7.0 s** (09:24:53.6 tap, 09:25:00.6 playback, am_eric at 1.75×). During screen-off playback the sentence index stalled once (33 → 34 over 20 s): synthesis can't stay ahead. The benchmark process aborts in ORT's `__cxa_finalize` at exit, after printing; that's teardown only.

**GrapheneOS:** the dynamic `libonnxruntime.so` load and audio output both work with default exploit protection (the app played the Tang voice; the bench ran as the app uid).

**Playback (Tang voice, Schneier article, 52 chunks at 1.75×):** MediaSession, audio focus (`USAGE_MEDIA`/`CONTENT_TYPE_SPEECH`, GAIN) and the `ReadAloudService` foreground service are all up 1.6 s after the tap. `cmd media_session dispatch pause / play / play-pause` (the headset, Bluetooth and lock-screen path) → PAUSED / PLAYING / PAUSED. `input keyevent MEDIA_PAUSE` with Tang in the foreground did **not** pause: the activity takes the key before the session does. Screen off (`KEYCODE_SLEEP`, Dozing): playback continued for 3 min to the last chunk, then released focus and ended the session cleanly, with the process still alive. 10 min wasn't reached because the article ended.

**Highlight (09:31, user unlocked the phone; DEV article, 28 chunks, Tang voice 1.75×):** the sentence band highlights the spoken sentence; the mini player shows "Readin' the thang · 3 of 28", 1.75x, the follow crosshair, close, and prev/play-pause/next. There's **no word-level highlight** on the Tang voice (Kokoro durations aren't wired to `word_times` yet). Frames weren't measured: `gfxinfo` doesn't see Tang's renderer (2 frames total), and the app logs no frame stats during reading.

**Not measured:** RAM while speaking, battery per 10 min off USB (needs the phone unplugged), Piper (see DECISIONS 2026-12-10), the System voice end to end (the user's voice pref is the Tang voice; not changed), call interruption, headphones unplugged, word-highlight drift and frames at 1× and 2× (the phone was on the fingerprint lock screen after the screen-off test), TalkBack.

## Phase 7.5 — smart topics: embedding runtime bench on the 10a (2026-11-28)

Same model, same 500-article corpus (`scripts/embed-bench/corpus.txt`, dumped from the fixture feeds), run as a standalone binary from `/data/local/tmp` over adb (no Tang install), Pixel 10a, 8 cores, on USB power (so battery drain can't be read directly; CPU time is given instead). Each row is a separate run with only that runtime.

| Runtime | Threads | Model | Load | 500 articles | per article | CPU time (user + sys) | min cosine vs ort fp32 |
|---|---|---|---|---|---|---|---|
| **ort 1.22 (Microsoft `onnxruntime-android`)** | 4 | **int8 ONNX (arm64)** | 220 ms | **5.0 s** | 10.0 ms | ~17 s † | 0.973 |
| ort | 4 | fp32 ONNX | 513 ms | 9.8 s | 19.6 ms | ~36 s † | reference |
| ort | 8 | int8 / fp32 | | 7.5 s / 14.1 s | | 137 s (both) | |
| candle 0.9 | 4 (rayon) | fp32 safetensors | 168 ms | 131.9 s | 264 ms | 236 s | 1.000 |
| mummu 0.6.1 CPU (burn-flex) | 4 (rayon) | fp32 safetensors | 175 ms | 165.2 s | 330 ms | 278 s | 1.000 |
| mummu 0.6.1 GPU (wgpu / Vulkan) | — | fp32 safetensors | 1.5 s | 160.3 s | 321 ms | (mixed run) | 1.000 |

† ort fp32 + int8 ran in one process: 53.6 s CPU together, split here by their wall-time ratio.

### Battery per pass, measured off USB (2026-11-28)
**Measured 2026-11-30** (10a, off USB, screen locked, ort int8): round 1 embedded 253 articles in 11 s → 52.95 J window, 1.73 W baseline, **34 J ≈ 2.2 mAh net** (14.8 s CPU); rounds 2–3 (nothing to embed) ~3.5 J ≈ 0.2 mAh each.

`scripts/smart-battery.sh`: sysfs voltage x current at 5 Hz, screen locked, minus a 30 s idle baseline; SmartJob forced with `cmd jobscheduler run -f`.

| Round | Embedded | Wall | CPU | Net energy | Net charge |
|---|---|---|---|---|---|
| 1 (after re-download) | 2000 | 28 s | 70 s | 143 J | **~9 mAh** (~0.2% of the 10a's battery) |
| 2 | 2000 (again; see note) | 171 s | 442 s | not usable | baseline overlapped work |
| 3 (nothing new) | 0 | 8 s | 0 s | ~0 | ~0 |

- **A full 2000-article pass costs about 9 mAh, ~0.07 J per article.** A typical hourly pass (tens of new articles) is well under 1 mAh; an empty pass costs nothing measurable.
- Round 2 is unexplained: it embedded 2000 again and ran 6x longer, and its baseline window (1.76 W) overlapped activity, so its net is invalid. [Guessing] The off/on toggle landed after round 1 and cleared the vectors, so round 2 re-embedded them alongside the download/UI work. Needs a re-run to confirm.

### Decision (user, 2026-11-28)
**Use ort int8 for now; improve mummu and switch to it later.** ort (`load-dynamic` + Microsoft's onnxruntime-android, 4 threads, `model_qint8_arm64.onnx`) ships for smart topics. The runtime sits behind one `embed(texts) -> Vec<[f32; 384]>` boundary so mummu can replace it without touching the store or the UI. The switch criteria are in ROADMAP Phase 7.5.

### Decision input
- **ort int8 is the only candidate that's practical on the phone**: 5 s and ~17 CPU-seconds per 500 articles. A charging-only pass over a typical day's new articles (tens, not hundreds) costs well under a second of CPU. Cost: an **18.2 MB** `libonnxruntime.so` (arm64, uncompressed; from the 28.5 MB AAR) plus the 23 MB model download, and a third-party native library in the APK.
- **candle and mummu are 26–33× slower on the 10a's ARM cores** than ort int8, although on the desktop mummu CPU (6.7 s) beat candle (9–10 s). [Guessing] Both lack tuned NEON/int8 matmul paths here, and their high system time (61–70 s) suggests thread contention. Neither has an int8 MiniLM path today.
- **8 threads is worse than 4** for ort (the extra threads land on the slow cores). Use 4.
- **The "< 1 s for 500" exit is not reachable for embedding** with any runtime here (best: 5.0 s). Embeddings are computed while charging and stored, so the exit should time ranking over stored vectors, plus a battery-per-pass gate for embedding. This changes the exit criteria; it's the user's call.

### mummu notes (for the mummu repo)
- Parity: once the tokenizer's fixed padding to 128 is masked, mummu's MiniLM matches ort fp32 at cosine 1.0000 on all 500 articles, and its own `real_minilm` Candle parity test passes on this checkpoint (max |Δ| 1.4e-7).
- **It didn't build for aarch64**: `flex/kernels.rs` called the x86-only `row_dot_vnni` / `row_dot_vnni_mr` without a `cfg(target_arch = "x86_64")` guard. A 16-line guard (uncommitted in the mummu checkout) fixes it; the scalar fallback was already there.
- **It can't share a binary with Tang yet**: cubecl pulls `rusqlite` 0.40 while `tang-feed` uses 0.32, and both link sqlite3. Using mummu in Tang would need a rusqlite bump.
- The desktop GPU run hit an out-of-memory error at first, because another process already held 14 of 16 GB. It isn't counted against mummu.
- One string per call (no batching), so the GPU path pays launch overhead for every article.

## Phase 7.5 — smart topics: embedding runtime bench (desktop, 2026-11-27)

**Desktop only.** These numbers rank the runtimes against each other. They are not the 10a figures the roadmap asks for; those still need a run on the phone (speed, battery per pass, APK delta for aarch64).

- Model: `sentence-transformers/all-MiniLM-L6-v2` (384-d), from huggingface.co. Files: `model.onnx` 90.4 MB (fp32), `model_quint8_avx2.onnx` 23.0 MB, `model_qint8_arm64.onnx` 23.0 MB, `model.safetensors` 90.9 MB, `tokenizer.json` 0.47 MB.
- Corpus: 500 articles (title + summary, truncated to 128 tokens) from the 21 real-world fixture feeds in `crates/feed/tests/fixtures` (385 unique, repeated up to 500). Batches of 16, dynamic padding, mean pooling + L2 normalisation.
- Machine: Ryzen 9 7950X3D, 16 cores. ort was set to 4 intra-op threads; candle used its default (all cores); tract runs on one thread.
- Bench source: `scripts/embed-bench/` (run: `cargo run --release --manifest-path scripts/embed-bench/Cargo.toml -- <model dir> crates/feed/tests/fixtures`).

| Runtime | Model | Load | 500 articles | per article | min cosine vs ort fp32 | Native size added (x86-64, stripped) |
|---|---|---|---|---|---|---|
| ort 2.0.0-rc.10 (ONNX Runtime, static) | fp32 ONNX | 101 ms | 2.02 s | 4.0 ms | reference | +21.3 MB |
| ort | int8 ONNX (avx2) | 44 ms | 1.07 s | 2.1 ms | 0.978 | same |
| candle 0.9 (pure Rust) | fp32 safetensors | 26 ms | 10.3 s | 20.5 ms | 1.000 | +2.5 MB |
| tract 0.21 (pure Rust) | fp32 ONNX | 94 ms | 17.3 s | 34.6 ms | 1.000 | not measured |
| tract | int8 ONNX (avx2) | 230 ms | 43.6 s | 87.3 ms | 0.977 | — |
| tract | int8 ONNX (arm64) | — | panics in tract-core einsum kernel selection | — | — | — |

Size: the "none" baseline (tokenizers only) is 3.75 MB stripped; the deltas are a binary that loads each runtime minus that baseline.

### What this says
- **tract is out**: slowest, int8 makes it slower, and the arm64 int8 model crashes it.
- **ort** is ~5–10× faster than candle and is the only runtime here that benefits from the 23 MB int8 model. The cost is a third-party native library: about +21 MB on desktop. For Android, `ort`'s `download-binaries` doesn't ship aarch64-android builds, so the library would have to come from Microsoft's `onnxruntime-android` package or be built from source. Its Android size is not measured yet.
- **candle** adds only ~2.5 MB, has no native dependency and gives results identical to ort fp32. But it has no int8 BERT path here: the download would be the 91 MB fp32 safetensors, or ~45 MB if converted to f16 (not tested).
- **The "< 1 s for 500 articles" exit target can't be met by embedding** on the 10a with any of these: even ort int8 takes 1.07 s on a 16-core desktop. Embeddings are meant to be computed while charging and stored, though, so a pass only covers new articles, and ranking/"more like this" over stored vectors is a dot product (microseconds for 500). The exit should probably time ranking with stored vectors, plus a separate battery-per-pass gate for embedding.

### Still to measure
- Battery per embedding pass, measured off USB (the 10a runs above were on USB power).
- APK delta for candle/mummu code on aarch64 (moot unless they get much faster).

## Phase 8 launch and memory (10a, 2026-11-30, main @ 6df89a2 + a11y tile clip)

Release build, `dev.physics515.tang`, default home, fresh layout, retro-stripe
system wallpaper, Smooth Display on.

### Cold start: fails the < 300 ms gate

`am start -W` reports 0 ms for a home app (the system relaunches home the
moment it is force-stopped, so the intent lands on a running instance).
Measured instead: `am force-stop`, then ActivityTaskManager's
`Displayed dev.physics515.tang/.LauncherActivity +N ms` for the relaunch.

| Run | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---|---|---|---|---|---|---|---|---|---|
| ms | 905 | 869 | 876 | 848 | 865 | 870 | 864 | 857 | 874 | 879 |

**Median 869.5 ms.** Breakdown of one run: process start → client surface
690 ms (zygote fork, loading the 34.6 MB `libtang.so`, activity create),
then Tang's view is ready 75 ms after Rust starts. Most of the budget goes
before Tang's own code runs: the next steps are shrinking/splitting
`libtang.so` (LTO, `opt-level = "s"` for cold code, stripping) and measuring
relocation time, then deferring work that runs before the first frame.

### Memory: fails the idle < 120 MB gate

`dumpsys meminfo dev.physics515.tang`, idle home, 3 samples: TOTAL PSS
348.1–349.3 MB (RSS 480 MB).

| Category | PSS |
|---|---|
| Graphics (GPU buffers: swapchain, icon atlases, wallpaper texture) | 164.6 MB |
| Private Other (native allocations) | 107.8 MB |
| Java heap | 27.6 MB |
| Code | 23.8 MB |
| System | 22.7 MB |

Not measured yet: feed-open PSS and growth over 1 h of workspace / −1
switching.

### Reproducible build: passes

Two clean builds in separate target dirs (`scripts/run.sh --no-install`)
give byte-identical `libtang.so` (f05e8bb4780f…), `libonnxruntime.so`
(999ecfdb5b5a…, the pinned upstream file) and `classes.dex`.

### After the first perf pass (2026-11-30, d4429e1 + diagnostics)

Patches to the vendored GPUI: system fonts mmapped instead of read into the
heap, persistent Vulkan pipeline cache (`cache/gpui-pipelines.bin`), path
textures allocated only for frames with paths, Vulkan-only instance on
Android.

| | Before | After |
|---|---|---|
| Adapter pick → first window | ~273 ms | ~65 ms (pipeline cache hit) |
| Process start → Tang view ready (real content), median of 8 | ~1200 ms | **848 ms** |
| `Displayed` (system's first-window draw) | 870 ms | ~880 ms (unchanged: GrapheneOS process start) |
| Idle PSS | 348 MB | **279–281 MB** |
| of which fonts | ~45 MB heap | 0.3 MB (`.ttf mmap`) |

**Why 300 ms / 120 MB are out of reach as written.** GrapheneOS spawns
apps without a shared preloaded zygote: ~360 ms of system work plus
~290 ms of runtime boot pass before `onCreate`, for any app. Graphics alone
is ~159 MB: 73.5 MB of window buffers (≈7 full-screen 10.5 MB gralloc
buffers: the GPUI SurfaceView's swapchain and BLAST queue, plus the
activity window that hosts app widgets) and ~85 MB of Vulkan memory, of
which ~52 MB are GPUI's full-screen path intermediate + 4x MSAA textures.
Tang's glyphs are vector paths, so those textures are live on home.

**Measured option, rejected (user, 2026-11-30: keep 4x, smooth glyphs):** Mali offers no 2x MSAA
for the surface format; 1x drops Vulkan memory 85 → 44 MB and idle PSS to
~234 MB, but diagonal / curved glyph strokes alias visibly (zoomed). Better
long-term fix: rasterize glyphs once into the atlas as images so no path
textures are needed.

Remaining native ("Unknown") ~55 MB is unprofiled; heapprofd on a
debuggable build is the next step.

### Glyphs as cached sprites (2026-11-30)

Tang's stroke glyphs (`tang_ui::glyph`, `rec_row`), the gear, the swipe-up
chevron, the popup notch and plain discs are rasterized once on the CPU
(tiny-skia, `tang_ui::pen`) into cached premultiplied BGRA sprites, keyed by
drawing, pixel size and colour, and painted through GPUI's image atlas. Only
brief animations (glyph moments, ripples) still draw GPU paths, and GPUI now
releases its path intermediate + 4x MSAA textures on the second frame without
paths (an idle UI stops drawing, so a longer countdown never finished).

| 10a, idle home after opening the home menu and an app popup | Before | After |
|---|---|---|
| GL mtrack (Vulkan memory) | 85.5 MB | 27.2 MB |
| TOTAL PSS (settled) | 281 MB | **219 MB** |
| Process start → view ready, median of 6 | 848 ms | 862 ms (noise: 838–940) |

Glyph edges stay antialiased (4x decision kept; the sprites are
antialiased by tiny-skia).


### Native heap (heapprofd, symbolized, 2026-11-30)

`scripts/perfetto/heap-startup.pbtxt`, dev build with symbols. Live sampled
native heap ~28 MB after the wgpu-hal command-buffer patch (was 57 MB with
35 MB in Mali's `vkAllocateCommandBuffers`). What remains: GPUI surface and
renderer setup ~8 MB, drawing ~5.5 MB (command buffers 4.7 MB), window
creation ~4 MB, Android `Resources` built per app while reading labels
~6.6 MB (a GC hint after listing frees part of it). Tang's own logic does not
show up. The rest of meminfo's ~47 MB "Unknown" is not malloc (anonymous
mappings, hardened_malloc metadata). Idle PSS across runs: 215–233 MB, the
swing mostly in shared "System" pages.

## Tang-only KPIs (user, 2026-11-30)

The start and memory KPIs measure Tang itself, not the OS around it.

**Cold start** = `TangStart first render at uptime` − `TangStart class at uptime`
(both CLOCK_MONOTONIC ms, logged by `LauncherActivity` and the first
`LauncherView::render`). It includes loading `libtang.so`, Java onCreate,
native init and the first layout; it excludes zygote fork and activity
launch. 10 force-stop runs on the 10a: 259, 270, 277, 294, 254, 250, 255,
257, 277, 252 ms → **median 258 ms (target < 300 ms: pass)**.

**Memory** = `dumpsys meminfo` TOTAL PSS − System − EGL mtrack (window
buffers, sized by the screen and owned by SurfaceFlinger's queue) − .art /
.jar / .oat mmap (framework boot image and code). Fresh start: **≈143 MB**;
idle home after visiting the Feed: **≈178 MB**; Feed article open: **≈177 MB**.

2026-12-03 (`phase8-morning.sh`, then heapprofd): idle 132 MB, Feed 143 MB.
A heapprofd profile of startup showed ≈47 MB still allocated under
`FeedJob.nativeRefresh` → the smart-topics ONNX session (weights + arena),
loaded by the post-refresh pass and kept for the life of the process.
`smart_run` now drops it after each pass (c764d2d). Two fresh starts after:
native heap alloc 106 → 38 MB, **idle 105–111 MB (target < 120 MB: pass)**;
Feed was already **143 MB (target < 160 MB: pass)**.

What is left at idle (≈108 MB): native heap ≈58 MB resident (UI state, icon
and glyph caches, feed data); GL textures ≈27 MB (glyph atlas, icons, path
textures during animations); APK-mapped code ≈20 MB (libtang.so ≈10 MB,
libonnxruntime.so ≈6 MB once a pass has run; clean, reclaimable pages).
No single further cut is large: the next step would be a symbolized
heapprofd run to rank the caches.

Profile recipe: heapprofd config with `process_cmdline: "dev.physics515.tang"`,
start perfetto, force-stop and relaunch Tang, then
`trace_processor` over `heap_profile_allocation` grouped by callsite.

**1 h growth**: in-app soak (`crates/app/src/mem_soak.rs`) starts each
time the Feed is entered and stops on leave; a full hour on the Feed writes
`files/mem-soak/<start>.csv` ending in `# anon growth 5..60 min: N kB`.

## Drawer and drawer filter frames (10a, 2026-12-03 → 12-04)

Gate: `scripts/frame-check.sh drawer search`, janky < 1.0 % at 120 Hz.

| | drawer | search (filter "tang") |
|---|---|---|
| start (2026-12-03) | 12.9 % | 4.5–8.2 % |
| fewer layout nodes per tile (f67de8e…eb6a273) | 0.0 % | 0.6–1.5 % |
| main before 325f3c7, scenario fixed (below) | — | 1.6 % (fail) |
| 325f3c7 + 81a5e7f | **0.0 %** | **0.5–0.8 % (pass)** |

The search scenario now taps the filter before typing: the drawer no longer
focuses it on open, so from then until 325f3c7 the check typed into nothing
and its passes measured only the drawer opening.

**Per tile, every node counts.** An open drawer lays out ~70 tiles every
frame. Each wrapper div per tile (section band, padding box, shadow box,
probe canvas, appear wrapper) cost ~70 layout nodes a frame; folding them into
the tile's own box took the drawer from 12.9 % to 0 %.

**Keystroke timing** (`scripts/keytrace.sh`, `TANG_KEYTRACE=1` builds only):
logs `KT` points for each key: Java key → JNI → query → render → prepaint →
paint, plus SurfaceFlinger present times. `PERF=1` also records perfetto
`linux.perf` stacks (2 kHz, 2048 ring pages; 4 kHz lost most samples) so
the slow frames' windows can be profiled against `clock_snapshot`
(BOOTTIME − MONOTONIC). `IDLE=` sets the pause before the first key.

What it found, render → prepaint (build + layout) per frame:

| | first key "t" | "ta" | later keys | idle drawer frame |
|---|---|---|---|---|
| main @ d0d3379 | 15.2 ms (max 21) | 9.4 | 4.0–4.4 | 5.6 |
| + skip home search while the drawer is open (325f3c7) | 9.4 (max 12) | 4.1 | 2.9 | 5.0 |
| + stable per-app tile ids, no per-icon Debug strings (81a5e7f) | 8.3–8.8 (max 11) | 4.3 | 2.6 | 4.4 |

- The command bar's search over everything ran every frame while the filter
  had text, though its results sit under the drawer (~5 ms on the first key).
- Per icon per frame: the shape SVG key and both spring ids were
  `format!("{:?}")` strings (~300 formats a frame).
- Drawer tiles were keyed by slot, so a filter key gave every tile new
  springs and hit state.

**Still open: the first key, ≈ 8.5 ms against the 8.3 ms budget.**
- ~2 ms is the CPU dropping clocks while the drawer idles: the same key after
  0.5 s idle takes 7.7 ms; after 1.5 s, 9.4–10 ms. Pinning the render thread
  to the prime core did not change it. An ADPF hint session (target = refresh
  interval or half, `notifyWorkloadIncrease` on key / IME events) was created
  and changed nothing measurable, so it was not kept.
- ~3.5 ms is work only that frame does: it is the first filtered frame, so 33
  fading-out tiles are new elements with fresh text layouts (the same count of
  live tiles costs 4.4 ms when nothing is new). Next step: draw the fading
  cells as one lighter layer instead of 33 tiles.
- Profile of that frame vs an idle one: everything ~2× (request_layout,
  taffy, prepaint, render); allocation is the top leaf (~22 %).

### Fading cells painted (2026-12-04 afternoon)

The first filter key's fading cells (~33) are now one box plus one canvas each: icon shadow, icon image, notification dot and label are painted straight from the canvas (`leaving_painted`, `tang_ui::paint_icon_fill`), not laid out. A cell whose icon is still a letter face or fading in keeps the element tile. 10a keytrace (8 reps): first key render → prepaint median **6.7 ms** (was ~8.5), under the 8.33 ms budget. Slowed-animator screenshots: fading cells match the live tiles.

## Phase 9 — Lowdown summary models on the 10a (Mummu 0.9.0, 2026-12-25 → 26)

`compete <gguf> cpu`, Mummu v0.9.0 Android build, `taskset f0` (big cores), Q4_K_M. One uncounted tuning run, then 3 counted runs; median (spread). Unplugged until ~21:30 on 12-25, then charging. Quality = the 8-day `summary_eval` check on the PC (Mummu 0.8.0 for the first four, 0.9.0 for Gemma).

| Model | File | tg128 tok/s | ttft128 | pp512 tok/s | Peak RSS | Check passed |
|---|---|---|---|---|---|---|
| Gemma 3 270M | 253 MB | 44.7 (44.1–45.9) | 0.8 s | 154 | 809 MiB | 8/8 (mostly copies the template) |
| Qwen2.5-0.5B | 491 MB | 9.5 (9.2–17.4) | 2.0 s | 66 | 1008 MiB | 6/8 (mostly restates) |
| Gemma 3 1B | 806 MB | 12.8 (10.7–13.4) | 5.7 s | 28 | 1700 MiB | 6/8 (Tang voice, invents details) |
| Qwen3.5-0.8B | 533 MB | 11.7 (11.3–18.8) | 4.9 s | 56 | 852 MiB | 5/8 |
| LFM2.5-350M | 229 MB | n/a (stops after 1 token; forward 55.9) | 5.1 s | 98 | 620 MiB | 3/8 |
| LFM2.5-1.2B | 731 MB | 14.7 (5.5–16.2) | 2.4 s | 67 | 1033 MiB | 1/8 |

Battery: 83 % → 35 % unplugged over ~8 h of back-to-back runs (not per model). Single slow runs (forward 3–6 tok/s) recur across models with nothing else on the phone; Mummu suspects threads pushed off cores (up to 547k involuntary switches per run), not proven. Raw outputs and the per-day answers: `docs/lowdown-summary-eval/`.
