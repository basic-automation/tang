# Rig on-device orchestration research (Phase 19)

Date: 2026-12-08
Author: autonomous research agent
Goal: Evaluate `rig-core` (0xPlaygrounds/rig) as the orchestration layer for
Tang's Phase 19 on-device/offline chat, embeddings and retrieval pipeline.

---

## 1. What is rig / rig-core

| Property | Value | Source |
|---|---|---|
| Repository | `github.com/0xPlaygrounds/rig` | [`Cargo.toml`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/Cargo.toml) |
| License | **MIT** | `license = "MIT"` in [`Cargo.toml`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/Cargo.toml#L7) |
| Latest version | **0.47.2** | workspace version in [`Cargo.toml`](https://github.com/0xPlaygrounds/rig/blob/main/Cargo.toml) |
| Stars / activity | ~9413 stars, actively maintained (pushed 2026-12-09) | [GitHub](https://github.com/0xPlaygrounds/rig) |
| Release cadence | Frequent, with CHANGELOG entries per version | [`CHANGELOG.md`](https://github.com/0xPlaygrounds/rig/blob/main/CHANGELOG.md) |

**Dependency footprint (rig-core, no opt-in features):**

- Required: `async-stream`, `base64`, `bytes`, `futures`, `http`, `indexmap` (with serde),
  `mime_guess`, `ordered-float`, `schemars`, `serde`, `serde_json` (with raw_value),
  `serde_path_to_error`, `sha2`, `thiserror`, `tracing`, `url`, `web-time`, `uuid` (v4+serde),
  `httpdate`, `fastrand`, `mime`, `rig-http` (the transport contract crate).
- `rig-derive` (`derive` feature, default-on) — lightweight derive macro crate.
- Optional heavy deps gated behind features: `reqwest` (HTTP client), `rig-tungstenite` (WebSocket),
  `lopdf` (PDF), `epub`+`quick-xml` (EPUB). None are required.
- **No tokio in rig-core itself** (tokio is dev-dependency only).
- Default features: `derive`, `rustls`. No tokio, no sqlite, no reqwest by default.
- The `rig` facade crate adds `reqwest`, `agent`, `cli` to its default features — but Tang
  would depend on `rig-core` and `rig-candle` directly, skipping the facade.

## 2. Provider model — HTTP-only? **REFUTED**

**The ROADMAP's "[Guessing]" about HTTP-only providers is incorrect for current rig-core.**

### Evidence: 30+ built-in providers, all HTTP-based

`crates/rig-core/src/providers/mod.rs` lists 30+ provider modules: `anthropic`, `azure`,
`chatgpt`, `cohere`, `copilot`, `deepseek`, `gemini`, `groq`, `huggingface`, `hyperbolic`,
`llamacpp`, `minimax`, `mira`, `mistral`, `moonshot`, `ollama`, `openai`, `opencode`, `openrouter`,
`perplexity`, `together`, `venice`, `voyageai`, `xai`, etc. Every one of these sends HTTP requests
(via `reqwest` or a caller-supplied `DynHttpClient`). Even `ollama` and `llamacpp` communicate
via localhost HTTP (Ollama daemon at `127.0.0.1:11434`, llama.cpp server at `127.0.0.1:8080`).
Source: [`crates/rig-core/src/providers/mod.rs`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/providers/mod.rs).

### But rig-core has a first-class in-process/local transport model

**Architecture: `Wire` + `Transport` separation**

- A [`Transport<P: Protocol>`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/driver.rs) trait defines how payloads travel:
  ```rust
  pub trait Transport<P: Protocol>: Clone + Send + Sync + 'static {
      fn send(&self, dial: P::Dial, exchange: Exchange) -> Opening<P::Down, P::Up, P::Lane, P::Mode>;
  }
  ```
- A [`Wire`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/wire.rs) defines
  what to send and how to read the reply.
- A [`Model<W, T>`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/driver.rs#L64)
  pairs a wire with a transport. The HTTP transport is the default (`DynHttpClient`), but
  **any type implementing `Transport<P>` works**.

**The `Local<Op>` wire for in-process use:**

`crates/rig-core/src/driver/local.rs` defines `Local<Op>` — a pass-through wire where the
request is the payload and each frame is one step of the reply:
```rust
/// A wire whose payload is the request and whose frames are the reply's
/// steps, for an operation whose events the runtime builds itself.
pub struct Local<Op> { ... }
```
The comment says _"The transport is the runtime: it implements `Transport<Local<Op>>`"_.

**rig-candle: a real local inference crate under the `candle` feature flag:**

The [`rig-candle`](https://github.com/0xPlaygrounds/rig/tree/main/crates/rig-candle) crate
(MIT license, separate crate in the workspace) provides full local CPU inference via the
[Candle](https://github.com/huggingface/candle) ML framework. It:

- Supports **Llama 3**, **SmolLM2-360M-Instruct**, **Qwen3-4B** model profiles via
  GGUF and safetensors.
- Implements `Transport<Generation>` for its `CandleModel` type
  ([`model.rs`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-candle/src/model.rs)):
  ```rust
  impl Transport<Generation> for CandleModel {
      fn send(&self, request: CandleRequest, exchange: Exchange) -> Opening<CandleFrame> { ... }
  }
  ```
- `CandleModel::completion()` returns a `Model<Generation, Self>` — a fully local, in-process
  model. It does **not** use Rig's generic `Local` wire: completion events come from the
  writer's part handles (`Completion::Emit = Assembled`), so rig-candle defines its own
  `Generation` wire type implementing `Wire` directly and implements `Transport<Generation>`.
- Dependencies (all FOSS): `candle-core`, `candle-nn`, `candle-transformers` (MIT),
  `safetensors` (Apache-2.0), `tokenizers` (Apache-2.0), `rig-core` with `default-features = false`.
- Native inference runs on `spawn_blocking` workers, WASM runs synchronously.
- Has its own `GenerationConfig` (max_tokens, temperature, top_k, top_p, seed, repeat_penalty,
  repeat_last_n).
- Streaming supported natively: `Mode::Unary` and `Mode::Streaming` both implemented.

**What a "thin local provider" would need if not using rig-candle:**

If Tang wants to use its own `ort`/ONNX runtime instead of Candle, it needs to implement:

1. A **custom wire type implementing `Wire`**. Rig's generic `Local<Op>` pass-through wire
   cannot be used for completions: it is constrained to `Op: Operation<Emit = Free>`, but
   `Completion::Emit = Assembled` (rig-core `driver/local.rs` documents this with a
   `compile_fail` test — "there is no local completion wire"). Follow rig-candle's pattern:
   define a `Generation`-style wire struct implementing `Wire` directly.
   - Wire trait requires: `encode()`, `decoder()`, `describe()`, types for `Payload`, `Frame`, `Event`, `Decoder`, `Reassembler`.
2. A **transport** implementing `Transport<YourWire>` (exactly what rig-candle does with
   `impl Transport<Generation> for CandleModel`):
   - `fn send(&self, dial: P::Dial, exchange: Exchange) -> Opening<P::Down, P::Up, P::Lane, P::Mode>`
3. Optionally, an **embedding transport** implementing `Transport<Local<Embedding>>`:
   - Even simpler here — unlike completion, `Embedding::Emit = Free`, so Rig's built-in
     `Local<Embedding>` wire works as-is; it just needs a transport.

**Difficulty estimate: moderate (~300–600 lines)**
- A custom chat wire + transport that takes a completion request → runs inference via ort →
  yields the wire's frame events is essentially one module of glue code.
- The Rig team has done most of the hard work: the `Wire`/`Transport` traits, driver,
  decoder plumbing all exist, and rig-candle's `Generation` wire + `Transport<Generation>`
  implementation is a working template to copy.
- Tang's actual work is wiring ort's outputs into Rig's completion response types.

## 3. Retrieval / embedding support

rig-core provides a **fully offline vector store and embedding pipeline**.
No network calls required.

### Embedding abstractions

- [`Embed` trait](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/embeddings/embed.rs):
  extracts text fragments from any Rust value for embedding.
  ```rust
  pub trait Embed {
      fn embed(&self, embedder: &mut TextEmbedder) -> Result<(), EmbedError>;
  }
  ```
- [`EmbeddingsBuilder`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/embeddings/builder.rs):
  batches text fragments and sends them to any embedder via `DynModel<EmbeddingOp>`.
- Works with any `DynModel<EmbeddingOp>` — user-supplied or rig's own.

### Vector store abstractions

- [`VectorStoreIndex` trait](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/vector_store/mod.rs):
  ```rust
  pub trait VectorStoreIndex: Send + Sync {
      type Filter: SearchFilter + Send + Sync;
      fn top_n<T: DeserializeOwned + Send>(&self, req: VectorSearchRequest<Self::Filter>)
          -> impl Future<Output = Result<Vec<VectorSearchResult<T>>, VectorStoreError>> + Send;
      fn top_n_ids(&self, req: VectorSearchRequest<Self::Filter>)
          -> impl Future<Output = Result<Vec<VectorSearchIdResult>, VectorStoreError>> + Send;
  }
  ```
- [`InMemoryVectorStore<D>`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/vector_store/in_memory_store.rs):
  fully offline, RAM-based vector store with cosine similarity scoring.
  - Supports both exhaustive (`BruteForce`) and approximate (`LSH`) search strategies.
  - `InsertDocuments` trait for adding documents with embeddings.
  - No network, no external service needed.
- Filter support via `VectorSearchRequest` with `SearchFilter` trait.
- `distance` module: `dot`, `magnitude`, and cosine distance functions.

### Tang integration path

Tang's `ort` int8 embeddings can plug in via:

1. Implement `Transport<Local<Embedding>>` — a thin type wrapping the ort model,
   converting its outputs to `Vec<f64>` embeddings.
2. Build a model with `Model::new(wire, transport)` and erase it to a
   `DynModel<Embedding>` (rig-core's `embeddings/builder.rs` uses the alias
   `EmbeddingOp` for `Embedding`) to get an embedder.
3. Feed it to `EmbeddingsBuilder` for batch embedding.
4. Store results in `InMemoryVectorStore` (or Turso, if Turso implements `VectorStoreIndex`).

This is exactly the same "thin local provider" pattern: minimal glue between ort's output and
Rig's embedding response types.

## 4. Chat loop / streaming

rig-core provides complete, production-grade abstractions for streamed chat:

### Types

- [`CompletionRequest`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/completion/request.rs):
  messages, system prompt, generation options, tool definitions, output schema.
- [`CompletionResponse`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/completion/mod.rs):
  choice (text/assistant content), usage statistics, raw response.
- [`Model::call()`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/driver.rs):
  sends a request, waits for the full response. Returns `CompletionResponse`.
- [`Model::stream()`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/driver.rs):
  sends a request, returns a `Streamed` of events — zero overhead beyond what the wire emits.
- [`StreamEvent`](https://github.com/0xPlaygrounds/rig/blob/main/crates/rig-core/src/streaming.rs):
  typed events from a streamed response.
- `Agent` (rig-agent crate): conversational agent with tool calling, preamble, chat history,
  streaming responses. Runs on any `Model<Completion, _>`.

### Utility for Tang

- The `Model<Generation, CandleModel>` from `CandleModel::completion()` supports both
  `call()` and `stream()` out of the box.
- Native streaming: events arrive as `Step::Event(GenerationEvent)` with token deltas.
- Agent builder (`AgentBuilder::new(model.completion()).preamble("…").build()`) gives a
  conversational agent with history management for free.
- **No chat-loop boilerplate needed** — Rig's agent handles turn management, message history,
  tool dispatch, and streaming response delivery.
- The overhead is minimal: a few hundred lines of Rig's own plumbing compiles away to
  essentially zero runtime cost beyond the model's own inference.

### Conclusion on value

Very useful. For Tang's Phase 19 chat feature, `rig-core` + `rig-candle` (or a thin ort transport)
provides:
- Turn management (agent builder)
- Streaming response delivery
- Tool calling (tool schemas → JSON → dispatch)
- Chat history management
- All offline, all in-process

This is the core value Rig brings — without it, Tang would need to build all of these from scratch.

## 5. F-Droid fit

**All transitive deps are FOSS. No proprietary, telemetry, or non-buildable-from-source dependencies found.**

### rig-core transitive deps (checked via Cargo.toml)

| Dependency | License(s) | Notes |
|---|---|---|
| `rig-core` itself | MIT | |
| `serde`, `serde_json` | MIT / Apache-2.0 | |
| `serde_path_to_error` | MIT / Apache-2.0 | |
| `base64` | MIT / Apache-2.0 | |
| `bytes` | MIT | |
| `http` | MIT / Apache-2.0 | |
| `indexmap` (with serde) | MIT / Apache-2.0 | |
| `uuid` (v4, serde) | MIT / Apache-2.0 | |
| `schemars` | MIT | |
| `sha2` | MIT / Apache-2.0 | |
| `tracing` | MIT | |
| `thiserror` | MIT / Apache-2.0 | |
| `url` | MIT / Apache-2.0 | |
| `web-time` | MIT / Apache-2.0 | |
| `mime_guess` | MIT | |
| `ordered-float` | MIT | |
| `mime` | MIT / Apache-2.0 | |
| `httpdate` | MIT / Apache-2.0 | |
| `fastrand` | MIT / Apache-2.0 | |
| `futures` | MIT / Apache-2.0 | |
| `async-stream` | MIT | |
| `rig-http` (contract crate) | MIT | |
| `rig-derive` (derive crate) | MIT | |
| `lopdf` (optional, `pdf` feature) | MIT / Apache-2.0 | Not needed for Tang |
| `epub` + `quick-xml` (optional, `epub` feature) | MIT / Apache-2.0 | Not needed for Tang |
| `rig-reqwest` (optional, `reqwest` feature) | MIT | Not needed for Tang (no HTTP) |
| `rig-tungstenite` (optional, `tungstenite` feature) | MIT / Apache-2.0 | Not needed for Tang |

### rig-candle transitive deps

| Dependency | License | Notes |
|---|---|---|
| `candle-core` | MIT | |
| `candle-nn` | MIT | |
| `candle-transformers` | MIT | |
| `safetensors` | Apache-2.0 | |
| `tokenizers` | Apache-2.0 | Native: with `onig`; WASM: `default-features=false` |
| `serde`, `serde_json` | MIT / Apache-2.0 | |
| `thiserror` | MIT / Apache-2.0 | |
| `web-time` | MIT / Apache-2.0 | |
| `futures` | MIT / Apache-2.0 | |
| `tokio` (native only) | MIT | Optional, for blocking worker pool |

### F-Droid assessment

- **No telemetry**: `tracing` is a logging facade, not telemetry. No opt-in/out telemetry features.
- **No non-free dependencies**: All transitive crate dependencies are FOSS (MIT, Apache-2.0,
  or MIT/Apache-2.0 dual-licensed).
- **No prebuilt binaries**: Everything builds from Rust source via `cargo`. Candle is pure Rust.
- **No `build.rs` downloads**: rig-candle validates artifacts you supply as byte buffers; it
  does not download models itself.
- **Android build**: rig-core compiles on any target Rust supports. Android NDK builds are
  standard Rust cross-compilation. The `tokenizers` crate has a C extension (oniguruma via
  Oniguruma FFI) on native targets — this uses `cc` build script but is FOSS and builds
  from source. WASM path uses `unstable_wasm` feature with `default-features=false`.
- **No Play Services dependency** at any level.

**Verdict: F-Droid compatible** — no blockers found.

### "Heavy" optional deps to exclude for an on-device build

When depending on `rig-core` for Tang, use `default-features = false` and explicitly enable
only what's needed. An on-device build should NOT enable: `reqwest`, `tungstenite`, `pdf`,
`epub`, `rustls`/`native-tls` (the `Local<Op>` wire does not use HTTP).

```toml
# Tang's Cargo.toml dependency (if using rig-core + its own ort transport):
rig-core = { version = "0.47.2", default-features = false, features = ["derive"] }
```

```toml
# If using rig-candle for local inference:
rig-candle = { version = "0.47.2", default-features = false }
rig-core = { version = "0.47.2", default-features = false, features = ["derive"] }
```

## 6. Verdict

### Recommendation: **Use rig for orchestration over a thin local provider**

Rig-core is the right orchestration layer for Tang's Phase 19 chat feature.
The value it provides (completion types, streaming, agent/chat-loop management,
embedding pipeline, vector store abstraction, tool calling, history management)
would require thousands of lines of custom code to replicate.

### Concrete "thin local provider" cost in Tang terms

For the **chat model** (Phase 19's instruct model, 1–4 B quantised):

| Approach | Effort estimate | Notes |
|---|---|---|
| **Use rig-candle** (Candle-based) | ~1 hour integration | `CandleModel::from_gguf(data).completion()` → immediately usable `Model<Generation, CandleModel>`. Tang just needs to supply the GGUF/safetensors bytes. No glue code. |
| **Write ort transport** (if Phase 17 moves to Mummu) | ~300–600 lines | Define a custom completion wire implementing `Wire` (`Local<Completion>` does not exist — see above), then `Transport<YourWire>` wrapping ort inference. rig-candle's `Generation` is the template. Single-module effort. |
| **Write Mummu transport** (Phase 17's model runtime) | Similar to ort | Same pattern: custom completion wire + `Transport<YourWire>` for Mummu's model type. |

For **embeddings** (Phase 19's smart-topics ONNX model or whichever embedder):

| Approach | Effort estimate | Notes |
|---|---|---|
| **Use rig-candle** (if embedding model is Candle-compatible) | ~1 hour | Same `Local<Embedding>` path |
| **Write ort embedding transport** | ~150–300 lines | Implement `Transport<Local<Embedding>>` — rig's built-in `Local` wire works for embeddings (`Embedding::Emit = Free`). Even simpler than chat because embeddings are stateless unary operations. |

### The key design decision

**If Phase 17 chooses Candle as the model runtime → no "thin local provider" needed at all.**
rig-candle is already the integrated local inference layer. Tang would:
1. Depend on `rig-candle` + `rig-core` (both `default-features = false`).
2. Load the model: `CandleModel::from_gguf(data)`.
3. Get a Rig model: `model.completion()` → `Model<Generation, CandleModel>`.
4. Build an agent: `AgentBuilder::new(model).build()`.
5. Chat loop ready: `agent.prompt("hello").stream()`.

**If Phase 17 stays with ort or moves to Mummu → a thin provider is needed.**
The effort is moderate (300–600 lines for chat, 150–300 lines for embeddings).
The `Wire` + `Transport` traits make this straightforward: for chat you define a custom
completion wire (rig-candle's `Generation` is the template — Rig's generic `Local` wire is
not usable for completions) and implement `Transport<YourWire>` by running the ort/Mummu
model and emitting its frames; for embeddings Rig's built-in `Local<Embedding>` wire works
as-is.

### Other risks

| Risk | Mitigation |
|---|---|
| `tokenizers` crate has a C extension (Oniguruma) on native Android | Verifiable — it uses `cc` build script, which is standard for Rust crates and builds from FOSS source. WASM path avoids this entirely. |
| Candle's KV cache memory on 4B model (2.33 GiB GGUF + ~1 GiB cache) | This is a model-size issue, not a Rig issue. Phase 19's "1–4 B quantised" research will determine the actual memory budget. |
| No prompt caching / prefix caching (Candle doesn't support it yet) | Acceptable for a chat feature — memory grows with conversation length. Tang can manage history truncation itself at the agent level. |
| WASM target for rig-candle has synchronous inference only | Tang is native Android (not WASM), so this doesn't apply. |

### Final verdict

> **Use rig-core + rig-candle for orchestration.** The codebase provides completion types,
> streaming, agent/chat-loop management, embedding pipeline, in-memory vector store,
> tool calling, and chat history — all offline, all in-process. No thin local provider
> is needed if using rig-candle; a 300–600 line ort/Mummu transport wrapper suffices
> otherwise. F-Droid constraints are satisfied. Defer the final model-runtime decision
> to Phase 17 (Candle vs Mummu vs ort), but commit to the Rig orchestration abstraction
> regardless — the `Transport` + `Wire` + `Model` interface isolates Tang from the
> model-runtime choice.