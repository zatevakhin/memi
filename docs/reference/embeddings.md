# Embedding backends

```toml
[embedding]
url = "http://localhost:8091/v1"
model = "embeddinggemma-2"
dims = 768
```

An embedding is a list of numbers that stands for the meaning of a text. The server uses one provider for indexing and search: FastEmbed in the memi process, or an OpenAI-compatible HTTP service as shown above. For HTTP, memi adds `/embeddings` to the base `url`, usually ending in `/v1`. Without embedding configuration, keyword and structured search still work. [Search by meaning](../guides/search-by-meaning.md) shows the whole way, and [Settings](settings.md#embeddings) lists all keys.

## Local inference

| Install the server with Cargo | What the build includes |
| --- | --- |
| `cargo install memi --locked` | No local runtime. Use HTTP or leave embeddings off. This is also the default for the Nix package and Docker image. |
| `cargo install memi --locked --features fastembed` | CPU inference with FastEmbed and Candle, no GPU runtime required. |
| `cargo install memi --locked --features cuda` | NVIDIA CUDA plus CPU on Linux x86_64. |
| `cargo install memi --locked --features metal` | Metal plus CPU on Apple Silicon. BGE Small, EmbeddingGemma 2 and Qwen3 0.6B passed the full CPU and Metal checks on an M2 Pro, keeping their indexes across device switches and an unchanged Metal restart. Qwen3 4B GGUF ran on Metal without fallback but was not tested on Apple CPU. |

Install requirements include Rust 1.89.0 or newer and a native C toolchain. The CUDA build needs the CUDA toolkit (`nvcc`, `CUDA_PATH`, a supported host compiler and a compute capability for the GPU) and needs the matching CUDA libraries and a compatible NVIDIA driver at runtime. The Linux x86_64 checks used CUDA 12.9 with GCC 14.4; make the libraries visible to the dynamic loader if your installation does not do so. The `metal` build needs the native Xcode/Metal tooling. If an accelerator binary cannot start or the driver terminates the process, it cannot fall back; install the separate `fastembed` CPU build instead. The feature choice is independent of the UI, and applies to the server, not to clients connecting to it.

Enable local inference explicitly in `config.toml`:

```toml
[embedding]
provider = "local"
```

This selects `embeddinggemma-2-Q8_0.gguf` from `ggml-org/embeddinggemma-2-GGUF`, `device = "auto"`, `auto_download = true` and `idle_timeout = "10m"`. Do not set `url` or `api_key_env` for the local provider, including via environment overrides. A repository name by itself does not select local inference.

### Checkpoints and resource limits

These are examples, not an allowlist or a hardware guarantee. The sizes are approximate downloads of the assets used in the Linux checks (decimal units), not runtime RAM or VRAM. Check the repository license and access terms separately from memi's license. Compatible checkpoints need a supported architecture, compatible weights and tokenizer, and an unambiguous pooling rule.

| Repository | Download | Asset license |
| --- | ---: | --- |
| `BAAI/bge-small-en-v1.5` | 134 MB | MIT |
| `google/embeddinggemma-2` | 1.52 GB | Apache-2.0 |
| `Qwen/Qwen3-Embedding-0.6B` | 1.20 GB | Apache-2.0 |
| `Qwen/Qwen3-Embedding-4B-GGUF` with `Qwen3-Embedding-4B-Q4_K_M.gguf` | 2.51 GB | Apache-2.0 (both repositories) |

To select weights explicitly, give the exact repository-relative GGUF filename, not a URL or quantization alias. The tokenizer is read from the GGUF. Here is the default written out explicitly:

```toml
[embedding]
provider = "local"
model = "ggml-org/embeddinggemma-2-GGUF"
file = "embeddinggemma-2-Q8_0.gguf"
```

**The measured Qwen3 4B GGUF is too slow for interactive CPU search at the default budget:** warm uncached CPU recall averaged 7.4–7.5 s on Linux with two CPU threads and a 64-token limit, versus the 3 s default. The indexing-overlap check used 12 records, `batch_size = 1` and a 50 s budget, not the default. For CPU search choose a smaller checkpoint, such as BGE Small for English, or use a suitable GPU or HTTP service. Cold preparation and background indexing can take longer. Quantized weights do not make stored vectors quantized.

For local inference, `cpu_threads` sets a positive CPU thread limit, `batch_size` sets an input ceiling from 1 to 16 (automatic by default), and interactive queries have priority between indexing batches. `max_tokens` sets an optional positive ceiling within the model's capacity, including rendered instructions, title and special tokens. memi splits long documents again within the chunk cap; an oversized query fails instead of being silently shortened.

### Prepare the cache and check status

1. Start the server with the chosen local model and `auto_download = true`. No install command includes weights. When assets are missing, the server fetches them from Hugging Face without sending records, queries or the HTTP provider's key. `config init` and `config show` do not download or load a model.
2. Check `memi embeddings status` until the model is `ready`. The complete cache is in the server's data directory under `models` (`$MEMI_HOME/models` for an isolated home). To prepare another server offline, copy the complete `models` directory, including its layout, into that server's data directory with the same model, file and tokenizer settings.
3. Set `auto_download = false` and restart to forbid all model-host requests, including metadata checks. Complete cached assets are reused without checking for updates; a required missing asset reports `failed`. There is no automatic cache eviction. The cache is separate from SQLite and not part of a JSONL export.

`device` accepts `auto` (the default) or `cpu`. `auto` prefers one discrete GPU, then one integrated GPU, and uses CPU without a warning in a CPU-only build. If the accelerator is unavailable or fails recoverably, memi releases its resources and tries the same model on CPU once, logs a warning and reports the reason. `device = "cpu"` bypasses GPU discovery and initialization. If neither device works, keyword search and writes still work; memi does not switch models or providers.

When only the backend changes, memi re-embeds a small sample of stored inputs, including the longest, on the new backend. It reuses the index only if it can compare the sample and every normalized vector pair has a dot product of at least `0.999`. A different GGUF digest always triggers a rebuild without comparing vectors across files.

`memi embeddings status` and `memi server status` report the provider (`disabled`, `http` or `fastembed`) and indexing progress separately from the local `model_state` (`downloading`, `loading`, `ready`, `unloaded` or `failed`). Check `requested_device`, `device`, `backend` and `fallback_reason` for local execution. HTTP does not report remote hardware. After ten idle minutes by default, memi releases the model, not its files or vectors. The next uncached inference request reloads it. `idle_timeout = "0"` keeps it warm. Status reads and `memi doctor` do not wake it.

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
- Set `model` to the name the service expects for HTTP, or to the checkpoint repository for FastEmbed.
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

On upgrade from 0.4.1 or earlier, existing HTTP vectors are re-embedded, even if you keep the same alias, URL, dimensions and templates. The old fingerprint did not record the endpoint or chunk size, so memi cannot verify the old vectors belong to the migrated configuration. The old index stays on disk until the configured endpoint passes a probe; records and history are retained. If the preset used to shorten a service's vectors for an unrecognized alias, configure the service to return the chosen `dims`, or expose a recognized model name that supports that dimension.

## Changing the model

After an incompatible setting changes, the restarted server hides the previous vectors until it verifies the replacement. If the probe fails, the previous index stays on disk and keyword search still works. If it succeeds, the server rebuilds the vector index in the background. If only the local backend changes, activation compares a sample of stored inputs, including the longest, on the new backend. It retains the index only if it can compare and the minimum dot product is at least 0.99999 and the largest component difference at most 0.001. Otherwise it uses a separate identity and rebuilds after probing. Same label or dimensions alone never prove compatibility between HTTP and FastEmbed. If the HTTP service changed the model under the old name, run `memi embeddings reindex`. See [Degradation and re-embedding](retrieval.md#degradation-and-re-embedding).
