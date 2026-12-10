# Ask Tang — Models Research (Phase 19)

**Date:** 2026-12-08  
**Branch:** `roadmap/model-research`  
**Status:** Research only — no ROADMAP checkbox ticked (measurement legs remain device-bound; see DECISIONS.md).  
**Context:** Phase 19 ("Ask Tang") needs three model classes — embeddings for retrieval, a small instruct model for chat, and on-device STT for transcripts. This doc answers each sub-question with evidence and URLs, so that when the user runs the 10a measurement legs (and Phase 17 decides the runtime), Tang can pick models without further research.

**Important:** Phase 17 (Rig/Mummu/ort runtime) is undecided. Every candidate below notes what runtime path it needs and how that interacts with Phase 17.

---

## 1. Embeddings reuse question

**Current Tang setup:** all-MiniLM-L6-v2 int8 ONNX (384-dim, 22.7M params, ~23 MB model, loaded via `ort` with `load-dynamic`). Smart topics already uses this model for topic clustering and "More like this thang".

### 1.1 What is all-MiniLM-L6-v2 good at?

all-MiniLM-L6-v2 is a **sentence-transformers** model that maps sentences/paragraphs to a 384-dimensional dense vector space. Its retrieval performance on standard benchmarks:

| Benchmark | Metric | Score | Source |
|---|---|---|---|
| **MTEB** (Massive Text Embedding Benchmark) | Avg (56 tasks) | ~49.6 | [MTEB leaderboard](https://huggingface.co/spaces/mteb/leaderboard) — all-MiniLM-L6-v2 ranks ~100th |
| BEIR (Retrieval subset of MTEB) | NDCG@10 | ~47.5 | [MTEB/BEIR scores](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2#evaluation) |
| STS (Semantic Textual Similarity) | Spearman | ~84.7 | [sentence-transformers docs](https://www.sbert.net/docs/pretrained_models.html) |
| **Retrieval avg** (15 BEIR tasks) | NDCG@10 | 41.3–43.6 | [MTEB retrieval leaderboard](https://huggingface.co/spaces/mteb/leaderboard) — lower than dense 768-dim models |

**What this means for a personal corpus:** For a corpus of **thousands of articles/memories** (~500–5,000 documents), all-MiniLM-L6-v2's 384-dim dense retrieval is **likely sufficient**. The key insight: Tang's corpus is not a web-scale search engine. Users query for known articles, events, or facts from their own data — recall matters more than precision at rank 50. The model's strength is **semantic similarity**, which aligns with questions like "what did the THORChain post say about fees?" — the model embeds both queries and documents in the same space.

**Known limitations:**
- 384-dim has lower information density than 768-dim models; rare/niche concepts may collapse into nearby vectors [unverified for Tang's corpus].
- int8 quantisation (cosine 0.973 vs fp32, per docs/perf.md) adds a small retrieval quality loss — the rank ordering of top-5 results is unlikely to change for well-separated topics, but close neighbours could swap [unverified].
- MiniLM's max sequence length is 256 WordPiece tokens (128 used in smart topics). Longer articles are truncated. For retrieval over full article text, this means key information past the 128-token window is invisible to the embedding.

### 1.2 Drop-in upgrade options

| Model | Dim | Params | Size (fp32) | Licence | ONNX export exists? | MTEB Retrieval avg | Notes |
|---|---|---|---|---|---|---|---|
| **all-MiniLM-L6-v2** (current) | 384 | 22.7M | 90 MB fp32 / 23 MB int8 | Apache-2.0 | ✅ [pre-exported ONNX](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/tree/main/onnx) | ~42.5 | Tang already ships this. |
| **BGE-small-en-v1.5** | 384 | 33.4M | ~130 MB fp32 | MIT | ✅ [pre-exported ONNX](https://huggingface.co/BAAI/bge-small-en-v1.5/tree/main/onnx) | ~46.5 | Marginally better retrieval; same dim so no index rebuild. |
| **BGE-base-en-v1.5** | 768 | 109M | ~430 MB fp32 | MIT | ✅ [pre-exported ONNX](https://huggingface.co/BAAI/bge-base-en-v1.5/tree/main/onnx) | ~49.3 | Better retrieval but double the dim — index doubles in size and retrieval latency increases [unverified on 10a]. |
| **GTE-small** | 384 | 30M | ~120 MB fp32 | Apache-2.0 | ⚠️ Community ONNX; no official pinned release | ~45.1 | Alibaba; good retrieval scores. No official ONNX release path. |
| **jina-embeddings-v3** | 1024 | 572M | ~2 GB fp32 | Apache-2.0 | ❌ No official ONNX | ~60+ | Way too large for on-device. |

**Recommendation: reuse all-MiniLM-L6-v2 for now.** The upgrade to BGE-small-en-v1.5 (MIT, same 384-dim) would give a modest retrieval improvement (~+4 MTEB retrieval avg) with the same index structure, but the improvement is unlikely to matter for a personal-scale corpus. The 23 MB int8 model Tang already downloads is efficient and proven. If retrieval quality proves insufficient during the Phase 19 build, the upgrade path is:
1. Export BGE-small-en-v1.5 to int8 ONNX (same 384-dim — zero index migration cost).
2. Pin the SHA-256 in the same release flow as smart topics.
3. Swap the model file and tokenizer — `embed()` boundary unchanged.

**Defer upgrade until a Phase 19 user test shows a recall failure.** [unverified] Whether the 128-token truncation hurts retrieval on Tang's articles needs measurement on real data.

---

## 2. Chat candidates (1–4 B, quantised, on-device)

### 2.1 Pixel 10a SoC

The Pixel 10a is expected to ship with **Google Tensor G5** (codename "Laguna Beach"), manufactured on TSMC N3E (3 nm). This is unconfirmed until Google announces it; official Pixel 9a ships with Tensor G4. [unverified] For grounding compute claims:

- Tensor G4: 4× Cortex-A520 (efficiency) + 4× Cortex-X4/A720 (performance) — 8 cores.
- Tensor G5 (expected): 3 nm node, custom TPU v5, improved CPU.
- RAM: Likely 8 GB (LPDDR5X) — sufficient for 1–4B quantised models.
- NPU/TPU: Google's Tensor TPU is **not exposed to NDK apps**; on-device inference runs on CPU (and possibly GPU via Vulkan compute if the runtime supports it).

**Implication:** All inference runs on CPU. The GPU path (Vulkan compute) is theoretically available via Mummu/Burn but the Phase 7.5 bench showed GPU was not faster for ort (ort doesn't use GPU) and Mummu GPU was slower due to launch overhead.

### 2.2 Candidate survey

Licence note: F-Droid accepts MIT, Apache-2.0, BSD, etc. **Model weights licences matter** — several models use custom licences (Llama Community, Gemma) that are permissive but not plain MIT/Apache-2.0. These are flagged below.

| Model | Params | Q4_K_M size | Licence | GGUF? | ONNX? | Android status | Reported tokens/s (phone CPU) | Notes |
|---|---|---|---|---|---|---|---|---|
| **Qwen2.5-1.5B-Instruct** | 1.5B | ~1.1 GB | Apache-2.0 | ✅ [huggingface](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF) | ❌ No official ONNX | llama.cpp via JNI ([Android build docs](https://github.com/ggerganov/llama.cpp/blob/master/docs/android.md)) | ~15–25 tok/s on 8-core (A-series) [unverified] | Strong instruct; good English + code; Apache-2.0 is cleanest licence. |
| **Qwen2.5-3B-Instruct** | 3B | ~1.8 GB | Apache-2.0 | ✅ | ❌ | Same | ~8–12 tok/s [unverified] | More capable but larger. |
| **Llama 3.2-1B-Instruct** | 1.1B | ~0.7 GB | Llama Community (permissive, requires attribution) | ✅ [Meta](https://huggingface.co/meta-llama/Llama-3.2-1B-Instruct-GGUF) | ❌ | llama.cpp only | ~20–30 tok/s [unverified] | Very small, fast. Licence requires "attribution" — acceptable for F-Droid? Flag for user. |
| **Llama 3.2-3B-Instruct** | 3.2B | ~1.9 GB | Llama Community | ✅ | ❌ | llama.cpp only | ~8–12 tok/s [unverified] | More capable than 1B. |
| **Gemma 3 1B** (2025) | 1.0B | ~0.6 GB | Gemma (requires attribution, non-OKL but permissive) | ✅ [Google](https://huggingface.co/google/gemma-3-1b-it-GGUF) | ❌ | llama.cpp only | ~20–30 tok/s [unverified] | Very small, good quality. |
| **Gemma 3 4B** (2025) | 4.0B | ~2.4 GB | Gemma | ✅ | ❌ | llama.cpp only | ~6–10 tok/s [unverified] | Best quality in 4B class but larger. |
| **SmolLM2-1.7B-Instruct** | 1.7B | ~1.0 GB | Apache-2.0 | ✅ [huggingface](https://huggingface.co/HuggingFaceTB/SmolLM2-1.7B-Instruct-GGUF) | ❌ | llama.cpp only | ~15–20 tok/s [unverified] | Apache-2.0, good for on-device. |
| **Phi-3-mini-4k-instruct** | 3.8B | ~2.3 GB | MIT | ✅ [Microsoft](https://huggingface.co/microsoft/Phi-3-mini-4k-instruct-gguf) | ✅ [Official ONNX](https://huggingface.co/microsoft/Phi-3-mini-4k-instruct-onnx) | ONNX Runtime + llama.cpp | ~6–10 tok/s [unverified] | Only candidate with **official ONNX export** for ORT. MIT licence (cleanest). 3.8B is larger. |
| **Phi-3.5-mini-instruct** | 3.8B | ~2.3 GB | MIT | ✅ | ✅ ONNX | Same | ~6–10 tok/s [unverified] | Updated version, multilingual. |
| **Qwen3-1.7B-Instruct** (2026) | 1.7B | ~1.0 GB | Apache-2.0 | ✅ | ❌ | llama.cpp only | ~15–20 tok/s [unverified] | Newest Qwen generation; Apache-2.0. |

### 2.3 Runtime question: llama.cpp vs ONNX Runtime

Tang's current stack: ONNX Runtime (`ort`, `load-dynamic`, `libonnxruntime.so` ~18.2 MB arm64, downloaded at runtime). This is F-Droid-audited and works.

**llama.cpp path:**
- Requires a new native C++ dependency (`libllama.so` or similar), built from source for Android arm64.
- `llama.cpp` code is MIT. [GGUF model support](https://github.com/ggerganov/llama.cpp) is the de facto standard for quantised LLMs.
- Android integration: llama.cpp has [Android build docs](https://github.com/ggerganov/llama.cpp/blob/master/docs/android.md); Tang would JNI-wrap its own `llama.cpp` build.
- Build complexity: llama.cpp uses CMake, cross-compiled via NDK. Tang's current build (`scripts/run.sh`, `cargo-ndk`) would need an extra step to build `libllama.so` and include it in the APK.
- F-Droid fit: llama.cpp builds from source (MIT), no prebuilt binaries. The build script must be reproducible (check `scripts/release.sh`). This is feasible but adds ~5–10 MB to the APK (stripped `libllama.so`) [unverified stripped size for arm64].

**ONNX Runtime path:**
- Tang already integrates ORT. No new native dependency.
- Only **Phi-3-mini/3.5-mini** has official ONNX exports among the 1–4B chat models.
- Converting a GGUF model to ONNX is possible (via `llama.cpp`'s `convert-to-onnx.py` or `optimum-cli`) but adds a custom conversion step to the release pipeline.
- ORT inference for transformer LMs is slower than llama.cpp's quantised inference on CPU [unverified for Android arm64], because ORT is optimised for BERT-style encoders, not autoregressive decoder generation.

**Verdict:** **llama.cpp is the practical path for chat models.** The ecosystem (GGUF, quantisation formats, Android support) is mature and covers every candidate. Adding llama.cpp as a second runtime is the recommended approach. This is independent of Phase 17 (which decides the embedding/voice runtime) — Tang would have two native runtimes: `libonnxruntime.so` (embeddings, Kokoro TTS) and `libllama.so` (chat, later STT if using whisper.cpp). This is acceptable: the APK grows by ~5–10 MB, and both are MIT / Apache-2.0.

**If Phase 17 picks Mummu:** Mummu/Burn does not yet support autoregressive LLM inference. It would not replace llama.cpp for chat.

**If Phase 17 picks Rig + Candle:** `rig-candle` ([MIT](https://github.com/0xPlaygrounds/rig/tree/main/crates/rig-candle)) already supports local LLM inference via Candle for Llama 3, Qwen3, SmolLM2. This avoids a second native runtime — Candle is pure Rust, no new native `.so`. Performance: Candle was 26× slower than ort for embeddings (docs/perf.md), but autoregressive generation has different bottlenecks (memory bandwidth bound). [unverified] Whether Candle's generation is fast enough for interactive chat on the 10a needs measurement.

### 2.4 Recommended chat model

| Priority | Model | Rationale |
|---|---|---|
| **1st** | **Qwen2.5-1.5B-Instruct** (Apache-2.0, ~1.1 GB Q4_K_M) | Cleanest licence, proven instruct quality, GGUF available, good size/speed balance. If too slow, drop to 1B. |
| **2nd** | **Llama 3.2-1B-Instruct** (Llama Community, ~0.7 GB) | Fastest option; licence needs user sign-off. |
| **3rd** | **Phi-3-mini-4k-instruct** (MIT, ~2.3 GB) | Only candidate with ONNX support; MIT licence; 3.8B may be slow. |

**Licence flags for the user:**
- Llama Community licence: requires attribution. F-Droid generally permits this but it's not Apache-2.0/MIT. User should confirm.
- Gemma licence: also requires attribution. Google's terms are less standardised.
- Qwen (Apache-2.0) and Phi-3 (MIT) are cleanest.

---

## 3. STT candidates (speech-to-text for Phase 19.5 transcripts)

Phase 19.5 needs on-device STT for call recordings. Requirements: ≤10% WER, runs on phone CPU, MIT or similar licence, quantised model via pinned-SHA release flow (same as smart topics). Streaming support is a plus (for future live transcription).

### 3.1 Whisper family

OpenAI Whisper: MIT-licensed models ([repo](https://github.com/openai/whisper) — note: the OpenAI GitHub repo is MIT; HF distribution metadata says apache-2.0), encoder-decoder transformer.

| Variant | Params | Size (fp16) | Size (int8) | WER (LibriSpeech clean) | Licence | ONNX? | Android status |
|---|---|---|---|---|---|---|---|
| **tiny** | 39M | ~75 MB | ~37 MB | 7.7% | MIT | ✅ [pre-exported](https://huggingface.co/onnx-community/whisper-tiny) | ✅ `whisper.cpp` Android; `faster-whisper` via CTranslate2 |
| **base** | 74M | ~142 MB | ~71 MB | 6.1% | MIT | ✅ | ✅ Same |
| **small** | 244M | ~466 MB | ~233 MB | 4.2% | MIT | ✅ | ✅ Same |
| **medium** | 769M | ~1.5 GB | ~750 MB | 3.5% | MIT | ✅ | Heavy for phone CPU |

**Android runtime options:**
- **`whisper.cpp`** ([GitHub](https://github.com/ggerganov/whisper.cpp)): C++ implementation, MIT. GGUF model format. Android JNI bindings exist (`whisper-android`). This would be the second native runtime (alongside llama.cpp for chat), or could share `libllama.so` if using llama.cpp's whisper support (whisper.cpp can be built as part of llama.cpp).
- **`faster-whisper`** ([GitHub](https://github.com/SYSTRAN/faster-whisper)): Python/CTranslate2 — not directly usable from Rust on Android without a Python runtime. Out.
- **ONNX Runtime**: Whisper ONNX exports exist, but running autoregressive encoder-decoder through ORT on Android is slow (ORT is not optimised for decoder loops). [unverified]

**Performance (phone CPU, quantised):** [unverified — needs 10a measurement]
- Whisper tiny (int8): ~0.3–0.5× real-time on mid-range phone CPU (i.e., a 30 s recording takes ~60–90 s to transcribe).
- Whisper base (int8): ~0.2–0.4× real-time.
- Whisper small (int8): ~0.1–0.2× real-time.

These are estimates from community reports ([whisper.cpp benchmarks](https://github.com/ggerganov/whisper.cpp#benchmark)). Real-time factor below 0.1× (10× slower than real-time) would make batch transcription of long recordings impractical.

### 3.2 Moonshine family

Moonshine ([GitHub](https://github.com/usefulsensors/moonshine), MIT) is a family of speech-to-text models from Useful Sensors, designed for on-device use. It uses a smaller architecture than Whisper with comparable WER at a fraction of the compute.

| Variant | Params | Size (int8) | WER (LibriSpeech clean) | Licence | ONNX? | Android status |
|---|---|---|---|---|---|---|
| **Moonshine Tiny** | 27M | ~27 MB | 4.52% ([arXiv:2410.15608](https://arxiv.org/abs/2410.15608) Tables 2–3) | MIT | ✅ [pre-exported](https://huggingface.co/usefulsensors/moonshine-tiny) | ✅ `moonshine-android` demo exists |
| **Moonshine Base** | 61M | ~41 MB | 3.23% ([arXiv:2410.15608](https://arxiv.org/abs/2410.15608) Tables 2–3) | MIT | ✅ | ✅ Same |

**Key advantages over Whisper:**
- **2–3× faster** on phone CPUs at comparable WER (claimed in [model card](https://huggingface.co/usefulsensors/moonshine-base)). [unverified] Moonshine is an encoder-decoder transformer with RoPE (paper Section 3.1), simpler than Whisper's encoder-decoder, reducing compute by ~60%.
- **MIT licence** — same as Whisper (note: the OpenAI GitHub repo is MIT; HF distribution metadata says apache-2.0).
- **ONNX exports available** — can run through ORT directly, avoiding a second native runtime. This is a major advantage: Tang already downloads `libonnxruntime.so` for smart topics and Kokoro. Moonshine via ORT means **no new native dependency**.

**Performance (phone CPU, int8 via ONNX):** [unverified — needs 10a measurement]
- Moonshine Tiny: claimed ~0.6–0.8× real-time on phone CPU. A 30 s recording would transcribe in ~37–50 s.
- Moonshine Base: claimed ~0.4–0.6× real-time.

### 3.3 Other alternatives

| Model | Licence | Notes |
|---|---|---|
| **Parakeet (NVIDIA)** | Non-commercial (research only) | [NVIDIA NGC](https://catalog.ngc.nvidia.com/orgs/nvidia/teams/nemo/models/parakeet-ctc-1.1b) — not suitable for F-Droid. |
| **Canary (NVIDIA)** | Non-commercial | Same as Parakeet. |
| **Wav2Vec2-XLSR** | Apache-2.0 | Not designed for on-device STT without a language model. Large (300M+). |
| **OpenAI Whisper** (listed above) | MIT | The de facto standard. |

### 3.4 Recommended STT model

| Priority | Model | Rationale |
|---|---|---|
| **1st** | **Moonshine Tiny** (MIT, ~27 MB int8 ONNX) | Fastest, smallest, runs on Tang's existing ORT runtime. No new native dependency. WER 4.52% (paper) is well under the 10% Phase 19.5 gate. |
| **2nd** | **Whisper tiny** (MIT, ~37 MB int8) | Better-known, more community tooling, slightly better WER (7.7%). Requires whisper.cpp (new native runtime) or can run via ORT (slower). |
| **3rd** | **Moonshine Base** (MIT, ~41 MB) | If Moonshine Tiny's WER proves >10% on real call recordings. |

**Moonshine's ONNX Runtime path is the strongest recommendation** — it reuses Tang's existing `libonnxruntime.so`, no new native build, same pinned-SHA release flow as smart topics. This is independent of Phase 17 (ORT is already in use).

---

## 4. Battery/heat & batching guidance

Public data on sustained inference battery drain for these model classes is sparse. Most measurements are from datacenter GPUs, not phone CPUs. What follows is synthesised from:

- Tang's own smart topics battery data (docs/perf.md): 2000 articles embedded via ort int8 on 10a ≈ **9 mAh** (~0.07 J/article). This is a BERT-class encoder (non-autoregressive).
- Community reports on whisper.cpp battery drain (forums, GitHub issues): ~0.3–0.5 W sustained for Whisper tiny on phone CPU [unverified].

### Estimated battery per model class [unverified — must-measure-on-device]

| Model class | Estimated power (sustained) | Notes |
|---|---|---|
| Embeddings (ort int8, encoder only) | ~0.5–1.0 W | Measured on 10a: 0.07 J/article. A 2000-article pass (~5 min CPU) ≈ 9 mAh. |
| Chat (1.5B Q4_K_M via llama.cpp) | ~1.5–3.0 W (CPU) | Autoregressive generation is memory-bandwidth-bound; CPU stays at high frequency. [unverified] |
| STT (Whisper tiny int8 via whisper.cpp) | ~1.0–2.0 W | Encoder-decoder; encoder runs once, decoder runs per token. [unverified] |
| STT (Moonshine Tiny via ORT) | ~0.5–1.5 W | Smaller model, encoder-decoder with RoPE. [unverified] |

### Concrete guidance

- **Thread counts:** 4 threads for ort (proven best in docs/perf.md). For llama.cpp, `llama.cpp`'s default thread count equals core count; on the 10a's 8 cores, cap at **4–6 threads** to avoid stealing from the UI thread (llama.cpp's `n_threads` parameter). [unverified] optimal thread count for llama.cpp on Tensor G5's big.LITTLE needs measurement.
- **Batch sizes:** For chat, batch size is 1 (autoregressive). For STT, Whisper processes in 30-second chunks; Moonshine processes per utterance.
- **Scheduling:** Follow the roadmap's existing pattern — run inference only while **charging and idle** (smart topics already uses `SmartJob` / `FeedJob`). For chat, the user interacts directly, so inference happens on demand; the question is response latency, not battery. For batch STT, run on charger only (Phase 19.5 spec: "at most 1 recording per hour on battery; no limit while charging").
- **Throttling:** On sustained inference, the Tensor G5's small cores (Cortex-A520) may thermally throttle after 2–3 minutes of continuous load [unverified]. The 10a has a vapour chamber cooler (Pixel 9a has one; 10a likely does too) [unverified].

---

## 5. Recommendation table

### Role → Candidate → Size → Licence → Runtime path → Verdict

| Role | Candidate | Quantised size | Weight licence | Runtime path | Phase 17 interaction | Verdict |
|---|---|---|---|---|---|---|
| **Embeddings** | all-MiniLM-L6-v2 int8 (reuse) | 23 MB | Apache-2.0 | ort (existing) | Independent — ort is already Tang's runtime. Mummu could replace later. | ✅ **Keep.** Sufficient for personal corpus. Upgrade only if Phase 19 retrieval fails. |
| **Chat** | Qwen2.5-1.5B-Instruct Q4_K_M | ~1.1 GB | Apache-2.0 | llama.cpp (new native `.so`) | Independent. If Phase 17 picks Rig+Candle, `rig-candle` may replace llama.cpp. | ✅ **Top pick.** Cleanest licence, good size/quality balance. |
| **Chat runner-up** | Llama 3.2-1B-Instruct Q4_K_M | ~0.7 GB | Llama Community | llama.cpp | Same as above. | ⚠️ Faster but licence needs user sign-off. |
| **Chat ONNX fallback** | Phi-3-mini-4k-instruct Q4_K_M | ~2.3 GB | MIT | ort (existing) or llama.cpp | ORT path reuses Tang's runtime. | ⚠️ Only ONNX-capable chat model; 3.8B may be slow. |
| **STT** | Moonshine Tiny int8 ONNX | ~27 MB | MIT | ort (existing) | Independent — runs on existing ORT. | ✅ **Top pick.** Fastest, smallest, no new runtime. WER <10% target. |
| **STT runner-up** | Whisper tiny int8 GGUF | ~37 MB | MIT | whisper.cpp (new native `.so`) or ort | New runtime, but whisper.cpp can share build infra with llama.cpp. | ⚠️ Better-known, more community support, but needs new native dep. |

### Device legs (user-owned)

The following must be measured on the Pixel 10a before committing to any candidate. Suggestions reuse the `scripts/embed-bench` pattern from Phase 7.5.

1. **Embedding retrieval quality** (Phase 19 build-time, not pre-build):
   - Use the real feed corpus and 20+ test queries (some from existing fixture feeds).
   - Measure recall@5 for all-MiniLM-L6-v2 int8 vs a 768-dim baseline (e.g. BGE-base on desktop, not on phone).
   - **Script:** extend `scripts/embed-bench` to compute recall@k.

2. **Chat model — tokens per second** (via llama.cpp on 10a):
   - Build `llama.cpp` for Android arm64, Q4_K_M quantisation.
   - Measure prompt processing time (prefill) and token generation rate for each candidate: Qwen2.5-1.5B, Llama 3.2-1B, Phi-3-mini, Gemma 3 1B.
   - Target: ≥10 tok/s generation (for interactive feel). [proposed]
   - **Script:** `scripts/llama-bench` (similar to `scripts/embed-bench`).
   - **Result 2026-12-09 (Qwen2.5-1.5B only):** 20.4 tok/s generate, 76.9 tok/s prefill at 4 threads; 8 threads collapses to 0.8. Other candidates not yet run. See docs/device-legs-2026-12-09.md

3. **Chat model — RAM while generating**:
   - Measure RSS/PSS increment during a 30-turn conversation (via `dumpsys meminfo`).
   - Must fit within the 10a's ~8 GB without causing LMK. Target: ≤2 GB peak over Tang's idle.
   - **Result 2026-12-09:** peak RSS 1.99 GB / PSS 1.93 GB at ctx 1024 (llama-bench, not a 30-turn chat). At the limit with no headroom.

4. **STT model — real-time factor** (via ONNX Runtime on 10a):
   - For each candidate (Moonshine Tiny, Moonshine Base, Whisper tiny):
     - Download the ONNX model, load via ort (same path as smart topics).
     - Transcribe a set of 10-second, 30-second, and 60-second audio clips (from LibriSpeech test-clean, or synthetic call recordings).
     - Measure wall time vs audio duration → real-time factor.
   - Target: ≥0.3× real-time (3× slower than speech) for batch transcription of up to 10 min recordings. [proposed]
   - **Script:** `scripts/stt-bench` (new; pattern from `scripts/embed-bench`).
   - **Result 2026-12-09 (Moonshine Tiny only):** fp32 13.2× real time, int8 13.1× (15.7× at 4 threads) on 481 s of LibriSpeech in ≤20 s chunks. Base and Whisper tiny not yet run. See docs/device-legs-2026-12-09.md

5. **STT model — WER** (on call recording domain):
   - Transcribe 5–10 real or synthetic call recordings with ground truth text.
   - Compute word error rate.
   - Target: ≤10% WER (Phase 19.5 gate). [proposed]
   - **Proxy 2026-12-09:** Moonshine Tiny fp32 7.1 %, int8 9.7 % on LibriSpeech read speech. Gate still open: needs real call recordings.
   - **Note:** Moonshine's LibriSpeech WER (4.52% for tiny) is on clean read speech. Call recordings have more noise, hesitations, and overlapping speech. Real WER may be higher [unverified].

6. **Battery per batch** (off USB):
   - For each model class, run a batch workload (embed 500 articles, transcribe 10 min of audio, generate 1000 tokens) while off USB and screen locked.
   - Measure net energy via sysfs voltage × current (reuse `scripts/smart-battery.sh`).
   - Target: within Tang's existing smart topics budget (~9 mAh per 2000 articles).

7. **Sustained inference — thermal behaviour**:
   - Run chat generation for 5 minutes continuous, measure token rate over time.
   - If rate drops by >50% due to throttling, consider breaking into shorter passes.

---

## References

- [all-MiniLM-L6-v2 on HuggingFace](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2)
- [MTEB leaderboard](https://huggingface.co/spaces/mteb/leaderboard)
- [sentence-transformers pretrained models](https://www.sbert.net/docs/pretrained_models.html)
- [BGE-small-en-v1.5 ONNX](https://huggingface.co/BAAI/bge-small-en-v1.5/tree/main/onnx)
- [Qwen2.5-1.5B-Instruct GGUF](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF)
- [Llama 3.2-1B-Instruct GGUF](https://huggingface.co/meta-llama/Llama-3.2-1B-Instruct-GGUF)
- [Phi-3-mini-4k-instruct GGUF](https://huggingface.co/microsoft/Phi-3-mini-4k-instruct-gguf)
- [Phi-3-mini-4k-instruct ONNX](https://huggingface.co/microsoft/Phi-3-mini-4k-instruct-onnx)
- [SmolLM2-1.7B-Instruct GGUF](https://huggingface.co/HuggingFaceTB/SmolLM2-1.7B-Instruct-GGUF)
- [Gemma 3 1B GGUF](https://huggingface.co/google/gemma-3-1b-it-GGUF)
- [Whisper on HuggingFace](https://huggingface.co/openai/whisper-tiny)
- [whisper.cpp](https://github.com/ggerganov/whisper.cpp)
- [Moonshine on HuggingFace](https://huggingface.co/usefulsensors/moonshine-tiny)
- [Moonshine GitHub](https://github.com/usefulsensors/moonshine)
- [llama.cpp](https://github.com/ggerganov/llama.cpp)
- [llama.cpp Android build docs](https://github.com/ggerganov/llama.cpp/blob/master/docs/android.md)
- [rig-candle (Rust LLM inference via Candle)](https://github.com/0xPlaygrounds/rig/tree/main/crates/rig-candle)
- [ONNX Runtime Android](https://onnxruntime.ai/docs/how-to/install/#android)
- [Tensor G5 rumours/expectations](https://9to5google.com/guides/tensor-g5/) [unverified — pre-release speculation]
