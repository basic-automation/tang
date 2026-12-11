# Device legs — 2026-12-09 (Pixel 10a)

Measured on the 10a over adb with standalone binaries in `/data/local/tmp` (Tang stayed on
main d971416; nothing installed for the benches). Battery 28.5 °C at start, 36.0 °C after
the llama runs, so later numbers carry some thermal throttling. Bench sources live outside
the repo (`~/Projects/tang-bench`); the storage probe is on branch `bench/storage-probe`
(not for merge).

## Phase 9 gate: smart-topics-v1 download — PASS

- Main APK installed, existing `files/feed/model` moved aside, Smart topics → "Download 23 MB".
- Both files arrived in < 6 s over Wi-Fi; on-device `sha256sum` matches the code pins
  (`model_qint8_arm64.onnx` 4278337f…, `tokenizer.json` be50c362…).
- `feed-log.csv`: `smart,installed`, then `smart,pass,refresh,4,0,62` — the model loads and
  embeddings run (4 new articles in 62 ms).

## Chat: Qwen2.5-1.5B-Instruct Q4_K_M via llama.cpp (279ba5e, arm64, armv9.2-a+dotprod+i8mm)

| threads | prefill pp256 (tok/s) | generate tg128 (tok/s) |
|--:|--:|--:|
| 4 | 76.9 ± 5.8 | **20.4 ± 0.3** |
| 6 | 71.0 ± 2.0 | 15.1 ± 0.9 |
| 8 | 46.9 ± 0.8 | 0.8 ± 0.1 |

- Target ≥ 10 tok/s: **met at 4 threads**. 8 threads lands on efficiency cores and collapses;
  pin to 4.
- Longer context (pp512 + tg512, 4 threads, warm phone): 56.8 prefill / 12.8 generate tok/s.
- RAM while generating (ctx 1024): **peak RSS 1.99 GB, PSS 1.93 GB** — at the ≤ 2 GB target
  with no headroom; a longer context or a 30-turn chat will exceed it unless KV cache is
  quantised or context capped. Not yet measured: a real 30-turn conversation.

## STT: Moonshine Tiny via ONNX Runtime (Tang's libonnxruntime.so, CPU EP, ort 2.0.0-rc.10)

Greedy decode with KV cache (`encoder_model`, `decoder_model`, `decoder_with_past_model` from
onnx-community/moonshine-tiny-ONNX). Audio: 30 utterance-aligned chunks (≤ 20 s, 481 s total,
1,150 words) from the LibriSpeech dummy validation set.

| variant | threads | RTFx (audio s / wall s) | WER |
|---|--:|--:|--:|
| fp32 | 2 | 13.2× | **7.1 %** |
| int8 (`_quantized`) | 2 | 13.1× | 9.7 % |
| int8 | 4 | 15.7× | 9.7 % |

- Target ≥ 0.3× real time: met by ~40×. Load 1.7 s.
- int8 buys no speed here and costs 2.6 WER points → prefer fp32.
- Moonshine decodes ≤ ~30 s per pass; long calls must be chunked (VAD/utterance) before it.
- **WER gate (≤ 10 %, Phase 19.5) is still open:** LibriSpeech read speech is a proxy; the gate
  needs 2–3 real call recordings with reference transcripts.
- Bench process aborts at exit (`FORTIFY: pthread_mutex_lock called on a destroyed mutex`,
  ORT teardown with load-dynamic) after all output — harmless for the bench, worth avoiding in
  Tang (keep the session alive or drop it before the runtime unloads).

## Storage: Turso 0.9.0-pre.9 + WeftDB 0.4.3

Built `libtang.so` with the crates plus an exported probe, loaded it with a dlopen loader.

| build | APK | libtang.so | Δ libtang |
|---|--:|--:|--:|
| main | 60.8 MB | 37.9 MB | — |
| + Turso 0.9-pre | 76.6 MB | 53.7 MB | **+15.8 MB** |
| + Turso 0.9-pre + WeftDB 0.4.3 | 96.6 MB | 73.7 MB | **+35.8 MB** |

- The research estimate (+1.5–3 MB) is off by an order of magnitude. WeftDB 0.4.3 depends on
  Turso **0.8**, so that build carries two Turso copies plus tokio `full`, rayon and sysinfo.
  WeftDB 1.0.0-beta.3 (in progress, moves to Turso 0.9.0-pre.9) should remove one Turso copy —
  re-measure then.
- `cargo ndk -t arm64-v8a` builds both crates cleanly.
- Cold start: dlopen of libtang.so ~130–210 ms with or without the crates (warm page cache;
  no root to drop it), RSS after load +~0.7 MB — no measurable difference.
- Turso vectors (384-d f32, brute-force `vector_distance_cos … LIMIT 5`):
  500 rows: insert 107 ms, query 0.8–1.8 ms, RSS +21 MB.
  5,000 rows: insert 914 ms, query 5.6–6.0 ms (24 ms first), RSS +40 MB.
  Brute force is fast enough for Tang's corpus; an ANN index is not needed yet.
- WeftDB: open 179 ms (+25 MB RSS); **1,000 single `capture_measurement` calls took 79.6 s
  (~80 ms each)**, RSS +37 MB total; `analyze_point` 25 ms. Per-call capture is far too slow
  for bulk import — use the batch API or one transaction; re-measure on beta.3.
