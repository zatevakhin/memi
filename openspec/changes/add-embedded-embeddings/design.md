# Embedded embeddings: one provider at a time

## What the user installs

```sh
# Linux x86_64, from the repository root
RUSTFLAGS='-C target-cpu=x86-64-v3' cargo install --path . --locked --features llama
RUSTFLAGS='-C target-cpu=x86-64-v3' cargo install --path . --locked --features vulkan
# Linux ARM: substitute target-cpu=native for a machine-specific binary
# Apple Silicon: cargo install --path . --locked --features llama
nix build .#full
```

`llama` adds the in-process engine: CPU on Linux, Metal plus CPU on Apple Silicon. `vulkan` includes `llama` and adds Vulkan on Linux. Nix `.#full` adds Lua and the platform accelerator, with x86-64-v3 on x86_64. The default and Lua-only Nix packages and default Docker features are unchanged; UI support is independent. No weights in the package, image or database. Clients need no local engine. The source pin works from a complete checkout; registry local features need the supported `llama-cpp-2` 0.1.162 release and a memi release using it. See [installation prerequisites](../../../docs/reference/embeddings.md#local-inference).

## What the user configures

No embedding settings: keyword and structured search, no acquisition. Local inference needs only this:

```toml
[embedding]
provider = "local"
```

That selects `ggml-org/embeddinggemma-2-GGUF` with `embeddinggemma-2-Q8_0.gguf`, `device = "auto"`, `auto_download = true` and `idle_timeout = "10m"`. For quantized Qwen, name the exact file; no quantization flag or repository naming heuristics:

```toml
[embedding]
provider = "local"
model = "Qwen/Qwen3-Embedding-4B-GGUF"
file = "Qwen3-Embedding-4B-Q4_K_M.gguf"
```

`file` is an exact repository-relative GGUF filename, not a URL. GGUF contains the tokenizer, weights and pooling metadata. No separate tokenizer setting, safetensors support or automatic substitution.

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

Use the pinned `llama-cpp-2` bindings (DEV-20) with default features disabled. Keep inference text-only. Use native build tools for the target; a missing Vulkan loader that prevents startup cannot be recovered by fallback. The NixOS system service sets `XDG_CACHE_HOME=/var/cache/memi` and `CacheDirectory=memi` so the driver can persist shaders as the service user. No new memi setting is needed.

The acceptance set is BGE Small F16, EmbeddingGemma 2 Q8_0 and BF16, Qwen3 0.6B Q8_0 and Qwen3 4B Q4_K_M. See [artifact identities and test results](llama-verification.md). This is not an allowlist. Use supported GGUF architecture, tokenizer and pooling metadata and reject unsupported or ambiguous layouts. Support compatible custom repositories and formatting overrides. Model licensing is separate from the Rust crate; do not bundle assets.

The only device preferences are `auto` (default) and `cpu`. `cpu` never initializes a GPU. `auto` prefers one discrete GPU then one integrated GPU with Linux Vulkan or Apple Silicon Metal; CPU on a CPU-only build is normal and does not warn. Probe the actual device with this model before claiming it. When an accelerator build cannot use its accelerator, or on a recoverable accelerator failure, release any failed resources and attempt CPU once, warn in logs and show the reason. Do not retry an identical GPU failure for every chunk. Distinguish missing assets and incompatible weights from GPU failure. If neither device works, expose `failed` without sending any input elsewhere. No promise of recovery from process termination or an unrecoverable driver fault.

## Cache, lifecycle and resource limits

- Prepare the selected model asynchronously after startup, not in the CLI or under a SQLite lock. Cache in the server's data directory (`$MEMI_HOME/models` for an isolated home). On a miss fetch the selected GGUF, stage partial downloads and publish only a complete file. Reuse it without a network check. No user-facing revision setting, periodic refresh or automatic eviction. No automatic download of a different model.
- `auto_download = false` means no model-host access, including metadata checks. Support copying a prepared cache. Keep Hub and HTTP credentials separate, reject paths escaping the cache, do not log raw loader errors containing secrets and never send memory text for asset acquisition.
- Use one shared model per server. Distinguish `downloading`, `loading`, `ready`, `unloaded` and `failed` from queue state. `idle_timeout = "0"` keeps it warm. Observe idle time only after the last in-flight or queued inference. Drop model/device allocations, not files or vectors. Coalesce concurrent cold loads, including reloads. Reads that can use the current vector cache or stored vectors, UI polling and diagnostics do not keep the model resident.
- Run blocking inference outside request executors. Bound local concurrency, default to conservative CPU parallelism, permit a positive `cpu_threads` limit and use small adaptive batches within the existing ceiling. Honor explicit `batch_size`. Prioritize waiting queries between background batches; do not starve indexing. Drop abandoned queued work. Native calls may not be interruptible: keep them counted against the limit, discard their late query results and respect the existing shutdown deadline. Don't start a second worker per timeout. Avoid converting one download failure into thousands of permanent record failures.

## One semantic space

Keep shared rendering, generation checks, queue, normalizer, query budget and sqlite-vec. Render memi templates once before tokenizing and embedding. Preserve the configured character limit, overlap and number of chunks. For local models count actual tokens after formatting, including prefix, title and special tokens, with `max_tokens` bounded by model capacity. Split again instead of truncating at the engine limit. Preserve the final chunk boundaries or equivalent deterministic inputs for fingerprinting and import. A query that cannot fit degrades explicitly, not by using just its first tokens.

On server restart compute the semantic identity from provider, model, selected file and tokenizer, resolved local asset identity, pooling and input rules, dimensions, templates and normalization. Use cached content identifiers or digests, not absolute paths, credentials, timestamps or a user-maintained revision. A different quantized file is a different space. Do not equate HTTP and local GGUF by label or length. Preserve unchanged legacy HTTP indexes only where the previous identity is provably equivalent. For an invisible HTTP model replacement keep `memi embeddings reindex` as the explicit recovery. A batch change alone is not a new space. Store the reported device name separately from embedding identity. When backend or name changes, compare a sample of stored inputs including the longest; keep the index only if all normalized dots are at least 0.999 and comparison succeeds. Otherwise rebuild safely after probing. Never compare across a changed GGUF digest. Device names do not affect transfer fingerprints or JSONL shape.

1. Keep the previous index on disk while the replacement is unresolved. Exclude it from reads, import reuse and export as the new model. Continue normal writes; invalidate changed record inputs. Do not serve the old provider or retain two resident models.
2. Load and probe before an incompatible reset, including a change back to HTTP. Validate finite, nonzero output, effective dimension and normalization. On failure report degraded readiness and preserve the previous generation. Restarting with the old configuration should only need to catch up on changed inputs. No invented provider fallback.
3. On success rotate the generation once, invalidate cached queries, derived pairs and old vectors together, and queue current live records. Use the existing small-batch path. Persist the provider and, for local inference, the repository and file with the index in the activation transaction (including verified reuse). Missing selection metadata is not evidence of a local index. While a local model downloads or loads, count retained rows only when the stored selection names the same local repository and file, regardless of device; otherwise count all live records as pending. The selection only projects coverage: it does not change compatibility checks or make retained rows usable. A failed local switch continues to report retained coverage without making that index usable. Show loading independently and set `reembedding` only for an actual rebuild. During a rebuild compare only completed new vectors; other records remain available to keyword and structured search. A worker result for an old generation or stale input cannot become current. Ordinary manual reindex remains separate from a configuration switch.

## Where it fits

Adapt memi's `src/config.rs:72`, `src/embed.rs:31` and `src/embed.rs:244` to separate shared formatting from the HTTP client. Both `src/embed/worker.rs:178` and `src/retrieval/semantic.rs:51` need the same provider. Move destructive configuration activation behind the probe at `src/embed/worker.rs:452`. Keep `src/ops/transfer.rs:72` and import checks consistent. Extend `src/ops/embeddings.rs:94`, health, doctor and the UI rather than introducing a second control surface. No new code is carried over from the upstream agent knowledge layer. No dependency on Lua or cluster work. With Lua enabled, ad hoc reads and saved computed views share the same retrieval provider, budget and degradation as direct reads. Mutations, including nested views, cannot use inference.

## Verification and limits

Use isolated stores and identical staged GGUF files on Radeon 840M and RTX 3090 Linux x86_64, Jetson AGX Orin Linux aarch64 and Apple Silicon. Record actual device, warm and cold recall, indexing rate, restart/shutdown and switch decisions. Hardware runs are opt-in and separate from reproducible offline tests. A fallback is not a GPU pass. Record timed-out cases and package smoke tests separately; see [verification](llama-verification.md). No prebuilt release, registry engine install, Intel Mac, manual model manager or automatic model update is part of this change.
