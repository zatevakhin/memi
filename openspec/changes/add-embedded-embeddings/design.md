# Embedded embeddings: one provider at a time

## What the user installs

```sh
cargo install memi --locked                       # existing build: off or HTTP
cargo install memi --locked --features fastembed  # CPU
cargo install memi --locked --features cuda       # Linux x86_64, NVIDIA plus CPU
cargo install memi --locked --features metal      # Apple Silicon, Metal plus CPU
```

`cuda` and `metal` each include `fastembed`. They are platform-specific build choices, not flags required for the existing Nix package or Linux amd64/arm64 Docker release. Keep the existing default UI feature and headless builds independent. No weights in the crate, build, image or database. No client needs local inference support to use a capable remote memi server.

## What the user configures

No embedding settings: keyword and structured search, no acquisition. Local inference needs only this:

```toml
[embedding]
provider = "fastembed"
```

That selects `google/embeddinggemma-2`, `device = "auto"`, `auto_download = true` and `idle_timeout = "10m"`. For quantized Qwen, name the exact file; no quantization flag or repository naming heuristics:

```toml
[embedding]
provider = "fastembed"
model = "Qwen/Qwen3-Embedding-4B-GGUF"
file = "Qwen3-Embedding-4B-Q4_K_M.gguf"
tokenizer = "Qwen/Qwen3-Embedding-4B"
```

`tokenizer` is a repository ID, not a local path. It defaults to `model`; the example needs it because the GGUF repository does not include `tokenizer.json`. `file` is a repository-relative GGUF filename, not a URL. Without `file`, load the checkpoint's safetensors. No guessing a different file or silently switching precisions to another artifact.

Existing HTTP inference (still the choice for any remote, custom or already-running service):

```toml
[embedding]
provider = "http"
url = "http://127.0.0.1:8091/v1"
model = "embeddinggemma-2"
```

A supplied HTTP URL implies HTTP when `provider` is omitted. Keep endpoint auth, dimensions, template overrides and existing retry settings. An HTTP model without a URL is not an implicit download request. In local mode reject HTTP URL and key settings, including inherited environment overrides. Continue environment precedence and document `MEMI_EMBEDDING_PROVIDER` alongside `MEMI_EMBEDDING_MODEL`. Presence of a token in the environment alone must not enable anything.

**Migration:** replace `--preset` with `--model`, remove `[embedding] preset` and use `MEMI_EMBEDDING_MODEL` instead of `MEMI_EMBEDDING_PRESET`. Old config with only a preset and URL uses that old preset name as `model`. With a custom alias, keep the actual HTTP model name and spell out any non-default prompts, dimensions and chunk sizing previously supplied by the preset. Conversely, an HTTP alias now recognized by name that previously used plain input can set both templates to `{text}`. Fail explicitly on old selectors instead of silently changing the meaning of an index. Document this before release.

## Model and device choices

Use `fastembed` with default features disabled and the Candle text loaders (`bert-text`, `embeddinggemma-2`, `qwen3-text`, appropriate Hub TLS and tokenizer support). Exclude ONNX and its runtime downloads everywhere. Keep image support out of default, CPU and CUDA builds. Metal requires `fastembed/metal` for Qwen3 kernels; its transitive vision dependencies are the sole exception (DEV-13). Inference remains text-only. Check the actual feature graph: `fastembed` 8.1.2 declares Rust 1.88 but default ONNX pins `ort` rc.15 requiring 1.92. Verify the locked graph and Cargo install at the declared MSRV; raising it is acceptable if needed. Keep CI, setup docs and published manifests aligned. GPU support still relies on native platform tooling. Verify CUDA library loading on each documented target: a missing library that prevents process startup cannot be handled by a Rust fallback. Ship a separate CPU install and document prerequisites; do not claim universal binary portability.

| Initial verification target | Loader and native output | Why |
| --- | --- | --- |
| `BAAI/bge-small-en-v1.5` | BERT, CLS, 384 | Small English checkpoint with a short input limit |
| `google/embeddinggemma-2` | EmbeddingGemma 2, mean, 768 | Default multilingual model, same prompts as the existing HTTP example |
| `Qwen/Qwen3-Embedding-0.6B` | Qwen3 text, last token, 1024 | Larger multilingual text encoder |
| `Qwen/Qwen3-Embedding-4B-GGUF` with the file and tokenizer above | Qwen3 quantized, last token, probe output size | Exercise reduced weight memory without changing vector storage |

These are candidates for hardware verification, not claims of measured support or an allowlist. Resolve the loader, pooling and safe input cap from compatible checkpoint metadata, GGUF architecture and internal model knowledge. Reject incompatible or ambiguous layouts instead of guessing that any BERT checkpoint uses CLS. Support equivalent custom repositories and explicit prompt overrides. Model weights and tokenizer licensing are distinct from the Rust crate. Document repository, license and approximate download size for tested examples; do not promise access to gated models or bundle their files.

The only device preferences are `auto` (default) and `cpu`. `cpu` never initializes a GPU. `auto` prefers working CUDA on Linux or Metal on Apple Silicon; CPU on a CPU-only build is normal and does not warn. Probe the actual device with this model before claiming it. When an accelerator build cannot use its accelerator, or on a recoverable accelerator failure, release any failed resources and attempt CPU once, warn in logs and show the reason. Do not retry an identical GPU failure for every chunk. Distinguish missing assets and incompatible weights from GPU failure. If neither device works, expose `failed` without sending any input elsewhere. No promise of recovery from process termination or an unrecoverable driver fault.

## Cache, lifecycle and resource limits

- Prepare the selected model asynchronously after startup, not in the CLI or under a SQLite lock. Cache in the server's data directory (`$MEMI_HOME/models` for an isolated home). On a miss obtain the latest available files, keep one consistent snapshot, stage partial downloads and publish only complete sets. Reuse the cache without a network check. No user-facing revision setting, periodic refresh or automatic eviction. No automatic download of a different model.
- `auto_download = false` means no model-host access at all, including probes, shard detection and optional prompt files. Support copying a prepared cache. FastEmbed's Gemma `from_hf` uses Hub lookup, including optional files. Verify missing-file behavior first; use a cache-only loader or a small upstream adaptation if necessary. Do not simulate offline mode with a bad URL. Keep Hub and HTTP credentials separate, reject paths escaping the cache, do not log raw loader errors containing secrets and never send memory text for asset acquisition.
- Use one shared model per server. Distinguish `downloading`, `loading`, `ready`, `unloaded` and `failed` from queue state. `idle_timeout = 0` keeps it warm. Observe idle time only after the last in-flight or queued inference. Drop model/device allocations, not files or vectors. Coalesce concurrent cold loads, including reloads. Reads that can use the current vector cache or stored vectors, UI polling and diagnostics do not keep the model resident.
- Run blocking inference outside request executors. Bound local concurrency, default to conservative CPU parallelism, permit a positive `cpu_threads` limit and use small adaptive batches within the existing ceiling. Honor explicit `batch_size`. Prioritize waiting queries between background batches; do not starve indexing. Drop abandoned queued work. Native calls may not be interruptible: keep them counted against the limit, discard their late query results and respect the existing shutdown deadline. Don't start a second worker per timeout. Avoid converting one download failure into thousands of permanent record failures.

## One semantic space

Keep shared rendering, generation checks, queue, normalizer, query budget and sqlite-vec. Render memi templates once and call unprompted `embed`, not `embed_with_prompt`. Preserve the configured character limit, overlap and number of chunks. For local models count actual tokens after formatting, including prefix, title and special tokens, with `max_tokens` bounded by model capacity. Split again rather than relying on FastEmbed's built-in truncation. Preserve the final chunk boundaries or equivalent deterministic inputs for fingerprinting and import. A query that cannot fit degrades explicitly, not by using just its first tokens.

On server restart compute the semantic identity from provider, model, selected file and tokenizer, resolved local asset identity, pooling and input rules, dimensions, templates and normalization. Use cached content identifiers or digests, not absolute paths, credentials, timestamps or a user-maintained revision. A different quantized file is a different space. Do not equate HTTP GGUF and Candle by label or length. Preserve unchanged legacy HTTP indexes only where the previous identity is provably equivalent. For an invisible HTTP model replacement keep `memi embeddings reindex` as the explicit recovery. A runtime device or batch change alone is not a new space for verified equivalent paths. Otherwise use a distinct identity and rebuild safely.

1. Keep the previous index on disk while the replacement is unresolved. Exclude it from reads, import reuse and export as the new model. Continue normal writes; invalidate changed record inputs. Do not serve the old provider or retain two resident models.
2. Load and probe before an incompatible reset, including a change back to HTTP. Validate finite, nonzero output, effective dimension and normalization. On failure report degraded readiness and preserve the previous generation. Restarting with the old configuration should only need to catch up on changed inputs. No invented provider fallback.
3. On success rotate the generation once, invalidate cached queries, derived pairs and old vectors together, and queue current live records. Use the existing small-batch path. During rebuild show progress and compare only completed new vectors; other records remain available to keyword and structured search. A worker result for an old generation or stale input cannot become current. Ordinary manual reindex remains separate from a configuration switch.

## Where it fits

Adapt memi's `src/config.rs:72`, `src/embed.rs:31` and `src/embed.rs:244` to separate shared formatting from the HTTP client. Both `src/embed/worker.rs:178` and `src/retrieval/semantic.rs:51` need the same provider. Move destructive configuration activation behind the probe at `src/embed/worker.rs:452`. Keep `src/ops/transfer.rs:72` and import checks consistent. Extend `src/ops/embeddings.rs:94`, health, doctor and the UI rather than introducing a second control surface. No new code is carried over from the upstream agent knowledge layer. No dependency on Lua or cluster work. With Lua enabled, ad hoc reads and saved computed views share the same retrieval provider, budget and degradation as direct reads. Mutations, including nested views, cannot use inference.

## Prototype acceptance and follow-ups

Use isolated provisional builds and the same cached inputs on Linux x86_64 (CPU, NVIDIA CUDA) and Apple Silicon macOS (CPU, Metal). For each candidate record actual device and fallback, asset identity, cold and warm latency, peak RAM/VRAM, idle release, indexing throughput and whether representative paraphrases and end-of-chunk matches are found during indexing. Compare normalized vectors and ranked results for the same checkpoint across devices before declaring compatibility. Check the published install path and prerequisites, not just development builds. Report unsupported combinations explicitly; a fallback is not a GPU pass. Keep real downloads and hardware runs opt-in and separate from repeatable offline checks.

Deferred: prebuilt binary releases, ARM64 Linux acceleration, Intel Macs, AMD GPU backends, manual model-management commands, automatic updates and an extra compile-time switch for removing vector support. No network service, model zoo or benchmark framework.
