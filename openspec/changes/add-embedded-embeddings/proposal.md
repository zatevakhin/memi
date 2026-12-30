# Optional in-process GGUF embeddings with llama.cpp

## Why

Semantic search currently needs a separate OpenAI-compatible service. Let a user install one memi binary and run local inference without managing that service, using an accelerator automatically when available or choosing CPU only. Keep the existing HTTP path for shared inference and keep ordinary installs model-free.

## What Changes

- Opt in at build time with `llama` (Linux CPU or Apple Silicon Metal plus CPU) or `vulkan` (Linux Vulkan plus CPU), then at runtime with `[embedding] provider = "local"`. Nix `.#full` includes Lua and the platform's accelerator; x86_64 uses x86-64-v3. No change to keyword-only defaults.
- **Breaking configuration change:** select `model` directly instead of a separate preset. Preserve the HTTP wire format, model instructions and template overrides. For GGUF, name the repository and exact file or use the default EmbeddingGemma 2 Q8_0. The file supplies its tokenizer. No quantization resolver.
- Download missing assets automatically unless disabled and unload after ten idle minutes by default. Accept `auto` (default) or `cpu` for device selection, report the actual device and warn with a reason when automatic acceleration falls back to CPU. Keep the server responsive during model setup and reindexing.
- Validate a replacement before retiring the previous vector index. Rebuild through the existing queue, never mixing incompatible results. Preserve ordinary memories and their history.

## Non-goals

No cluster, new network listener, inference API, language generation, automatic knowledge decisions, second database, multiple resident models, hot swapping, model registry, revision pinning, native binary downloads or change to the Lua runtime. No extra vector-free build or feature for the Map.

## Capabilities

### Modified Capabilities

- `embedding-pipeline`: provider choice, model inputs, lifecycle, hardware, scheduling, vector identity and status.
- `memory-cli`: model-first configuration, diagnostics and bounded waits.
- `memory-retrieval`: cold and unavailable model behavior under the existing query deadline.
- `memory-sync`: verify vector compatibility on transfer.
- `memory-mcp`: accurate initialization and health for local inference.
- `memory-ui`: device and loading status; hide unavailable semantic controls when off.

## Impact

Changes the HTTP-only rule in `embedding-pipeline`, not memi's separation between indexing and reasoning. At implementation, update the corresponding OpenSpec project context, capability purpose, setup instructions, examples and release notes. The CLI, local socket and `/api` control clients, MCP HTTP and stdio clients, `memi://health` and the existing read-only `/ui/api` status and search consumers use the same server. No new MCP tool or HTTP route. HTTP mode uses `POST <base>/embeddings` as before. The local provider may fetch a GGUF over HTTPS from Hugging Face; inference is local. No foreign database. Retain the SQLite store, sqlite-vec, FTS5, JSONL format, default Nix package and multiarch Docker image. Validate feature-enabled Cargo installs separately.
