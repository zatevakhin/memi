# Embedding backends

```toml
[embedding]
url = "http://localhost:8091/v1"
model = "embeddinggemma-2"
dims = 768
```

An embedding is a list of numbers that stands for the meaning of a text. The server uses one provider for indexing and search: llama.cpp in the memi process, or an OpenAI-compatible HTTP service as shown above. For HTTP, memi adds `/embeddings` to the base `url`, usually ending in `/v1`. Without embedding configuration, keyword and structured search still work. [Search by meaning](../guides/search-by-meaning.md) shows the whole way, and [Settings](settings.md#embeddings) lists all keys.

## Local inference

Build from a complete checkout of this repository, at its root. The local Cargo features are not installable from crates.io until the required `llama-cpp-2` 0.1.162 is published and memi is published against it. Even the engine-free default **source** build resolves the pinned Git dependency: allow roughly 660 MB for the first download with an empty Cargo cache. This is source, not model weights or installed size. The default Nix and Docker packages keep local inference out.

| Host | Build from the checkout | Result |
| --- | --- | --- |
| Linux x86_64 | `RUSTFLAGS='-C target-cpu=x86-64-v3' cargo install --path . --locked --features llama` | CPU; requires an x86-64-v3 host |
| Linux x86_64 | `RUSTFLAGS='-C target-cpu=x86-64-v3' cargo install --path . --locked --features vulkan` | Vulkan plus CPU; requires an x86-64-v3 host |
| Linux aarch64 | `RUSTFLAGS='-C target-cpu=native' cargo install --path . --locked --features llama` | CPU on the build machine or a compatible one |
| Linux aarch64 | `RUSTFLAGS='-C target-cpu=native' cargo install --path . --locked --features vulkan` | Vulkan plus CPU; tested on Jetson AGX Orin with native flags |
| Apple Silicon macOS | `cargo install --path . --locked --features llama` | Metal plus CPU |

Plain x86_64 builds can be many times slower. For a build just for your own machine, use `RUSTFLAGS='-C target-cpu=native'` instead of `x86-64-v3`; do not assume that binary runs elsewhere. The Jetson measurements do not imply the same speed on a generic ARM build.

Use Rust 1.89.0 or newer, a native C/C++ toolchain, CMake and libclang (set `LIBCLANG_PATH` if needed). Vulkan also needs Vulkan and SPIR-V headers, the Vulkan loader and `glslc` from shaderc at build time, and the loader plus a compatible GPU driver at runtime. For Linux the repository's `nix develop .#local` provides the build tools. On Apple Silicon install Xcode's command-line tools for the native SDK and Metal build. The feature choice applies to the server and is independent of `ui`.

With Nix, `nix build .#full` builds Lua plus Vulkan on Linux (x86_64 and aarch64) or Lua plus Metal on Apple Silicon. The x86_64 package targets x86-64-v3. Use `./result/bin/memi` or install `.#full` into your profile; `.#default` and `.#lua` do not contain the local engine.

Enable local inference explicitly in `config.toml`:

```toml
[embedding]
provider = "local"
```

This selects `embeddinggemma-2-Q8_0.gguf` from `ggml-org/embeddinggemma-2-GGUF`, `device = "auto"`, `auto_download = true` and `idle_timeout = "10m"`. Do not set `url` or `api_key_env` for the local provider, including via environment overrides. A repository name by itself does not select local inference.

### Checkpoints and resource limits

These are tested files, not an allowlist or a hardware guarantee. Sizes are decimal download sizes, not RAM or VRAM. Model licenses and access terms are separate from memi's. Compatible text checkpoints must contain supported weights, tokenizer and pooling metadata in the GGUF.

| Hugging Face repository | GGUF file | Download | Model license |
| --- | --- | ---: | --- |
| `CompendiumLabs/bge-small-en-v1.5-gguf` | `bge-small-en-v1.5-f16.gguf` | 67 MB | MIT |
| `ggml-org/embeddinggemma-2-GGUF` | `embeddinggemma-2-Q8_0.gguf` (default) | 310 MB | Apache-2.0 |
| `ggml-org/embeddinggemma-2-GGUF` | `embeddinggemma-2-BF16.gguf` | 558 MB | Apache-2.0 |
| `Qwen/Qwen3-Embedding-0.6B-GGUF` | `Qwen3-Embedding-0.6B-Q8_0.gguf` | 639 MB | Apache-2.0 |
| `Qwen/Qwen3-Embedding-4B-GGUF` | `Qwen3-Embedding-4B-Q4_K_M.gguf` | 2.5 GB | Apache-2.0 |

To override the defaults, name the exact repository and repository-relative GGUF file, not a URL or quantization alias. The tokenizer comes from the GGUF; there is no separate tokenizer setting. This example keeps the default file but forces CPU and forbids model-host requests. Prepare the cache before starting with these options:

<!-- tested: local-cpu-offline -->
```toml
[embedding]
provider = "local"
model = "ggml-org/embeddinggemma-2-GGUF"
file = "embeddinggemma-2-Q8_0.gguf"
device = "cpu"
auto_download = false
```

#### Measured performance

For the default Q8_0 file, these are warm indexing rates for 260 short texts and median end-to-end times from five distinct recall commands after startup. CPU runs used two threads. Each pair is GPU / CPU; times and rates are examples, not guarantees.

| Machine | Records/s | Warm recall (ms) | First recall after idle (s) | Second start to ready (s) |
| --- | ---: | ---: | ---: | ---: |
| Radeon 840M integrated (Vulkan) | 138 / 30 | 20 / 33 | 0.4 / 0.3 | 1 / 0.8 |
| RTX 3090 (Vulkan) | 362 / 28 | 35 / 37 | 1 / 0.3 | 11.1 / 0.8 |
| Jetson AGX Orin (Vulkan) | 106 / 8 | 50 / 105 | 1 / 1.1 | 3.3 / 3.2 |
| M2 Pro (Metal) | 208 / 14 | 20 / 62 | 0.3 / 0.5 | 1.5 / 1.6 |

To compare files, a separate 260-record live run (two CPU threads, 64-token cap) gives the following **warm recall in ms / indexing records per second**. Use the table above for the default's warm rates. The NVIDIA file runs can include shader compilation, so they are not used in this comparison.

| File | Radeon 840M GPU | Radeon 840M CPU | M2 Pro GPU | M2 Pro CPU |
| --- | ---: | ---: | ---: | ---: |
| BGE Small F16 | 20 / 364 | 20 / 223 | 29 / 613 | 29 / 90 |
| EmbeddingGemma 2 BF16 | 41 / 70 | 56 / 26 | 36 / 190 | Unusable |
| Qwen3 0.6B Q8_0 | 32 / 89 | 129 / 16 | 38 / 156 | 75 / 29 |
| Qwen3 4B Q4_K_M | 215 / 4.9 | 789 / 1.9 | 107 / 16 | 555 / 2.8 |

For CPU search or frequent indexing, start with the default or try BGE Small for English. The BF16 file needed a GPU on both tested ARM machines; the 4B file was also unusable on the Jetson CPU (these runs made less than one record per second and timed out at 300 seconds). Quantized weights do not make stored vectors quantized.

For local inference, `cpu_threads` sets a positive CPU thread limit, `batch_size` sets an input ceiling from 1 to 16 (automatic by default), and interactive queries have priority between indexing batches. `max_tokens` sets an optional positive ceiling within the model's capacity, including rendered instructions, title and special tokens. memi splits long documents again within the chunk cap; an oversized query fails instead of being silently shortened.

### Prepare the cache and check status

1. Start the server with the chosen local model and `auto_download = true`. No install command includes weights. When assets are missing, the server fetches them from Hugging Face without sending records, queries or the HTTP provider's key. `config init` and `config show` do not download or load a model.
2. Check `memi embeddings status` until the model is `ready`. The complete cache is in the server's data directory under `models` (`$MEMI_HOME/models` for an isolated home). To prepare another server offline, copy the complete `models` directory, including its layout, into that server's data directory with the same model and file settings.
3. Set `auto_download = false` and restart to forbid all model-host requests, including metadata checks. Complete cached assets are reused without checking for updates; a required missing asset reports `failed`. There is no automatic cache eviction. The cache is separate from SQLite and not part of a JSONL export.

`device` accepts `auto` (the default) or `cpu`. `auto` prefers one discrete GPU, then one integrated GPU, and uses CPU without a warning in a CPU-only build. If the accelerator is unavailable or fails recoverably, memi releases its resources and tries the same model on CPU once, logs a warning and reports the reason. `device = "cpu"` bypasses GPU discovery and initialization. If neither device works, keyword search and writes still work; memi does not switch models or providers.

On NVIDIA, the first one or two starts can spend 10–20 seconds compiling shaders; keyword search and writes still work while the model loads. A writable, persistent [driver cache](server.md#gpu-driver-cache) can shorten later starts. On Apple Silicon, the very first start of the local engine adds about 5 seconds before memi can answer, even for keyword search. Later starts do not have this delay. A recoverable failure can fall back to CPU, but a missing loader that prevents startup or a driver crash in the memi process cannot. Use a CPU build or put inference behind a separate HTTP service if you need that failure isolated from memi.

`memi embeddings status` and `memi server status` report the provider (`disabled`, `http` or `local`) and coverage separately from `model_state` (`downloading`, `loading`, `ready`, `unloaded` or `failed`). Under `embedding` in `server status` (top-level in `embeddings status`), look for `engine = "llama.cpp"`, `requested_device`, the actual `device`, `backend`, `device_name` when reported, and `fallback_reason`. While a local model downloads or loads, counts include retained vectors only if memi might keep the index: it was built by the local provider for the same repository and GGUF file, even if the device changes. Otherwise, including when switching from HTTP or selecting a different file, all live records count as pending and none as embedded. Retained counts do not imply semantic readiness. `reembedding` means an index rebuild is actually in progress. HTTP does not report remote hardware.

<!-- tested: local-status -->
```sh
memi embeddings status
memi server status
```

After ten idle minutes by default, memi releases the model, not its files or vectors. The next uncached inference request reloads it. `idle_timeout = "0"` keeps it warm. Status reads and `memi doctor` do not wake it.

## llama.cpp and EmbeddingGemma 2

Start [llama-server](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md):

```sh
llama-server --embedding -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --no-mmproj \
  --alias embeddinggemma-2 --port 8091 -c 8192 -b 8192 -ub 8192
```

`--no-mmproj` leaves out the part for pictures, a download of 554 MB that memi does not need.

Then write the section above into `config.toml`, or let memi do it:

```sh
memi config init --model embeddinggemma-2 --url http://localhost:8091/v1
```

It writes `url` and `model`. A URL selects the HTTP provider unless you set `provider` explicitly. The known model name supplies its templates and default dimension.

## Ollama

Start `ollama serve` if it is not running, then `ollama pull nomic-embed-text`. Use Ollama's [OpenAI-compatible API](https://docs.ollama.com/openai), not `/api/embed`.

```toml
[embedding]
url = "http://localhost:11434/v1"
model = "nomic-embed-text"
dims = 768
```

## Hosted and other services

Use the base address and the model name of the service. This example is for [OpenAI](https://platform.openai.com/docs/guides/embeddings). `OPENAI_API_KEY` must be in the environment of the memi server; the file holds only the name of the variable.

```toml
[embedding]
url = "https://api.openai.com/v1"
model = "text-embedding-3-small"
dims = 1536
api_key_env = "OPENAI_API_KEY"
```

The service then receives the text of every record and every question. A distant service also answers later, and hybrid search waits for it only as long as `semantic_budget_ms` allows.

## Model defaults

Known models supply default query and document templates. Unknown model names use plain text unless you set templates.

| Model | Length of a vector | Can be shortened to |
| --- | --- | --- |
| `embeddinggemma-2`, `embeddinggemma`, `google/embeddinggemma-2` | 768 | 512, 256, 128 |
| `nomic-embed-text` | 768 | 512, 256, 128, 64 |
| `qwen3-embedding` | What the service returns | |
| `BAAI/bge-small-en-v1.5` | 384 | |
| Other model names | What the model returns | |

- You can leave out `dims`. If you set it, it must be what the model returns, or one of the shorter lengths above.
- Set `model` to the name the service expects for HTTP, or to the Hugging Face GGUF repository for local inference.
- To override the defaults, set `query_template` and `document_template`. Both must contain `{text}`.

## Migrating from presets

Use `--model` instead of `--preset`, remove `[embedding] preset`, and use `MEMI_EMBEDDING_MODEL` instead of `MEMI_EMBEDDING_PRESET`. If an old configuration had only a preset and a URL, use the preset's name as `model`. If it already used a custom HTTP alias, keep that alias and explicitly set any templates, dimensions and chunk sizing inherited from the old preset. For a known model name that previously used plain input, set both templates to `{text}`. The retired selectors are errors, not ignored settings.

For example, an HTTP service that expects `my-embedder` and previously used the EmbeddingGemma 2 preset can keep its wire name and formatting:

<!-- tested: migrated-http-alias -->
```toml
[embedding]
url = "http://localhost:8091/v1"
model = "my-embedder"
dims = 768
chunk_chars = 1500
query_template = "task: search result | query: {text}"
document_template = "title: {title} | text: {text}"
```

On upgrade from 0.5.0 or earlier, existing HTTP vectors are re-embedded, even if you keep the same alias, URL, dimensions and templates. The old fingerprint did not record the endpoint or chunk size, so memi cannot verify the old vectors belong to the migrated configuration. The old index stays on disk until the configured endpoint passes a probe; records and history are retained. If the preset used to shorten a service's vectors for an unrecognized alias, configure the service to return the chosen `dims`, or expose a recognized model name that supports that dimension.

## Changing the model

Switching from HTTP to local (or back), or changing the selected GGUF file, re-embeds records even if the labels and dimensions match. After an incompatible change, the restarted server hides the old vectors until the replacement passes a probe. A failed probe leaves the old index on disk and keyword search available. A successful probe starts the background rebuild.

If only the backend or reported device name changes, memi re-embeds a small sample of stored inputs, including the longest. It keeps the index only if it can compare the sample and every normalized pair has a dot product of at least `0.999`; otherwise it rebuilds after probing. Device name is stored separately from embedding identity and does not change the export format or prevent compatible imports from another machine. A different GGUF digest triggers a rebuild without comparing across files. If an HTTP service changes the model under the same name, run `memi embeddings reindex`. See [Degradation and re-embedding](retrieval.md#degradation-and-re-embedding).
