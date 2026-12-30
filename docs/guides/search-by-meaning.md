# Search by meaning

At the end, a search for "automobile" finds "The car is parked in the garage."

At first, memi finds memories by their words. To find them by meaning, choose an embedding model, which turns text into numbers. The memi server can run it locally with llama.cpp, or ask a separate HTTP service. Neither is on by default.

## 1. Choose how to run the model

### Local inference

Build from a complete checkout. On Linux x86_64 with Vulkan and an x86-64-v3 CPU, use `RUSTFLAGS='-C target-cpu=x86-64-v3' cargo install --path . --locked --features vulkan` from the repository root. See the [build table](../reference/embeddings.md#local-inference) for Linux CPU-only, Linux ARM, Apple Silicon, and Nix `.#full`. The local features are not yet installable from crates.io.

With the local-capable binary installed, write a starter configuration:

<!-- tested: local-init -->
```sh
memi config init --provider local
```

If you already have `config.toml`, keep it and set `provider = "local"` in its `[embedding]` section instead. When switching from HTTP to the local defaults, replace the contents of `[embedding]` with just that line. Remove HTTP embedding environment overrides too: an old `MEMI_EMBEDDING_MODEL` alias would be treated as a repository name. Expect a background re-embed when you switch providers or change the GGUF file. The default is `embeddinggemma-2-Q8_0.gguf` from `ggml-org/embeddinggemma-2-GGUF` (about 310 MB). The server downloads missing files when it starts; there is no separate inference process and no memory text goes to the model host. See [local installation and cache setup](../reference/embeddings.md#local-inference) for hardware prerequisites, smaller models and offline setup.

### HTTP inference

With [llama.cpp](https://github.com/ggml-org/llama.cpp) installed, this downloads a small model the first time and then keeps running:

```sh
llama-server --embedding -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --no-mmproj \
  --alias embeddinggemma-2 --port 8091 -c 8192 -b 8192 -ub 8192
```

`--no-mmproj` leaves out a part for pictures, 554 MB that memi does not need.

[Ollama](../reference/embeddings.md#ollama) and [hosted services](../reference/embeddings.md#hosted-and-other-services) work too. A hosted service gets to read all your memories and questions.

In another terminal, write a starter configuration for HTTP:

```sh
memi config init --model embeddinggemma-2 --url http://localhost:8091/v1
```

If you already have a settings file, add the [HTTP settings](../reference/embeddings.md#llamacpp-and-embeddinggemma-2) yourself. If you used presets before, see [how to migrate](../reference/embeddings.md#migrating-from-presets).

## 2. Start indexing

```sh
memi server restart
memi embeddings status
memi wait --pending
```

Use `memi server start` if no server runs yet. When replacing the binary with a local-capable build, stop the old server and start it with the new binary. `embeddings status` shows the actual device, any CPU fallback reason and indexing progress. `wait --pending` waits for the queue; its answer should say `"failed":0`. A first download or a large store may need a longer wait. NVIDIA shader compilation can also take 10–20 seconds on the first one or two starts. Keyword search and writes still work while the model loads. On Apple Silicon, the very first start of the local engine adds about 5 seconds before memi can answer, even for keyword search. Later starts do not have this delay.

## 3. Try it

```sh
memi write 'The car is parked in the garage.' --wait 10s
memi recall --text 'where is my automobile'
```

The car is found, and the line `degraded: semantic: not_configured` is gone. If search still reports degradation, `memi doctor` checks local readiness or the HTTP connection, depending on the provider.

In the browser there is now a **Map**. Memories that say similar things are close together:

![The Map: points for memories, with names such as payment, planning and prices on the regions](../images/map.png)

If the model is unavailable or takes too long, hybrid search goes on by words and tells you so.
