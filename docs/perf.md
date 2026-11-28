# Performance measurements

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

### Still to measure on the 10a
- Per-article time and total for 500 with ort int8 (arm64 model) and candle fp32/f16.
- APK size delta for aarch64 for each (ort's Android `.so`, candle's code).
- Battery per embedding pass (batterystats before/after, charging rules aside).
