## REMOVED Requirements

### Requirement: Embeddings come only from an external endpoint
**Reason**: HTTP remains available, but an explicitly enabled server can now embed locally.
**Migration**: Keep `url` and `model` for HTTP. Select `provider = "local"` only for local inference. Leave embedding configuration absent to stay off.

### Requirement: Model presets define task templates
**Reason**: Users select the model, not a second model selector.
**Migration**: Use `model` for known names. For an arbitrary HTTP alias, retain its wire name and specify the desired templates and dimensions explicitly. The task formatting and HTTP scenarios continue under the provider and model requirements below.

## ADDED Requirements

### Requirement: One optional embedding provider

With no embedding configuration memi SHALL run without inference. An HTTP URL and model SHALL select HTTP unless another provider is explicitly selected. Only explicit `provider = "local"` SHALL enable in-process inference. The same provider and model SHALL serve background indexing, searches and every other embedding consumer. No provider SHALL silently fall back to another.

#### Scenario: Request shape
- **WHEN** the worker embeds two memories with base URL `http://127.0.0.1:8091/v1` and model `embeddinggemma-2`
- **THEN** the endpoint receives `POST /v1/embeddings` with `model` `embeddinggemma-2`, an `input` array of two strings and `encoding_format` `float`, without any local model download

#### Scenario: Out-of-order response
- **WHEN** the endpoint returns the vectors for indexes 1 and 0 in that order
- **THEN** each memory gets the vector whose `index` matches its input position

#### Scenario: Local inference needs no listener
- **WHEN** a capable server starts with only `provider = "local"` in `[embedding]` and the model is available
- **THEN** it uses `embeddinggemma-2-Q8_0.gguf` from `ggml-org/embeddinggemma-2-GGUF` for both records and queries, without any embedding endpoint, extra server process or new listener

### Requirement: Cargo users can choose hardware support

Default Cargo, Nix and Docker builds SHALL support disabled and HTTP modes without a local engine. Source builds with `llama` SHALL add CPU on Linux or Metal plus CPU on Apple Silicon; `vulkan` SHALL add Linux Vulkan plus CPU. These features are independent of `ui`. No install SHALL fetch or bundle model weights.

#### Scenario: Distinguish absent support from unavailable hardware
- **WHEN** a server built without `llama` is explicitly configured for local inference
- **THEN** startup exits 1 with `invalid_config` naming the required build feature before modifying the store or contacting a model host; the same binary still supports HTTP and disabled operation

#### Scenario: Install a local provider using Cargo
- **WHEN** the Linux CPU, Linux Vulkan and Apple Silicon Metal variants are built from the full checkout on their supported hosts with documented prerequisites
- **THEN** each can perform a local write and semantic lookup with its intended device, without HTTP inference, and the CPU variant requires no GPU runtime

### Requirement: Nix offers a separate full package

Nix `.#full` SHALL include Lua, plus Vulkan on Linux or Metal on Apple Silicon. On x86_64 it SHALL target x86-64-v3. The default package SHALL remain engine-free.

#### Scenario: Persistent driver cache in system mode
- **WHEN** a NixOS system service starts with the full package
- **THEN** it keeps `MEMI_HOME=/var/lib/memi` and systemd creates `/var/cache/memi` writable by `memi` and assigns it to `XDG_CACHE_HOME`

### Requirement: Select an actual checkpoint

For local inference `model` SHALL name a Hugging Face model repository and `file` SHALL select an exact repository-relative GGUF filename, not a quantization alias. The GGUF SHALL supply the weights, tokenizer and pooling information. Support compatible BERT CLS, EmbeddingGemma 2 and Qwen3 text GGUFs. Never infer a different repository, substitute weights or execute repository code.

#### Scenario: Explicit GGUF
- **WHEN** `model = "Qwen/Qwen3-Embedding-4B-GGUF"` and `file = "Qwen3-Embedding-4B-Q4_K_M.gguf"` are selected
- **THEN** the exact file and its embedded tokenizer are used for indexing and queries without loading an alternate artifact

#### Scenario: Missing tokenizer or unsupported checkpoint
- **WHEN** the selected GGUF lacks usable tokenizer data, the named file is absent or the architecture or pooling is unsupported
- **THEN** status identifies the problem with the selected artifact; the old index is not discarded and keyword search still works

#### Scenario: Compatible custom repository
- **WHEN** an unlisted checkpoint has a supported architecture, compatible weights and tokenizer and an unambiguous pooling rule
- **THEN** the server accepts it without a model allowlist or preset, applies configured formatting overrides and verifies its output dimension

### Requirement: Model selection determines task formatting

Memi SHALL render the query or document template exactly once before inference. `{text}` is the actual query or searchable record chunk and `{title}` is the explicit summary or `none` when defaulted. Use model-specific instructions for recognized models and plain text for unknown HTTP aliases unless overridden. Provider-side prompt helpers SHALL NOT add a second prefix.

#### Scenario: EmbeddingGemma 2 document input
- **WHEN** a record with summary "Prefs" and text "User likes terse answers" uses HTTP `embeddinggemma-2` or local `ggml-org/embeddinggemma-2-GGUF`
- **THEN** the model input is `title: Prefs | text: User likes terse answers`

#### Scenario: Defaulted summary uses no title
- **WHEN** a memory written without a summary uses the same model
- **THEN** its input starts with `title: none | text: `

#### Scenario: EmbeddingGemma 2 query input
- **WHEN** `memi recall "deploy days"` runs with either form of that model
- **THEN** the model input is `task: search result | query: deploy days`

#### Scenario: EmbeddingGemma 1 uses the same templates
- **WHEN** the same memory and query are embedded with HTTP `embeddinggemma`
- **THEN** the endpoint receives the same inputs as with `embeddinggemma-2`

#### Scenario: Nomic prefixes
- **WHEN** the memory text "x" and query "y" use HTTP `nomic-embed-text`
- **THEN** the endpoint receives `search_document: x` and `search_query: y` respectively

#### Scenario: Qwen3 instruction
- **WHEN** the memory text "x" and query "y" use HTTP `qwen3-embedding` or a supported local Qwen3 embedding checkpoint, including GGUF
- **THEN** the document input is `x` and the query input is `Instruct: Given a question, retrieve memories that answer it` followed by a newline and `Query: y`

#### Scenario: Small English encoder
- **WHEN** `CompendiumLabs/bge-small-en-v1.5-gguf` embeds the document "x" and query "y"
- **THEN** inputs are `x` and `Represent this sentence for searching relevant passages: y` respectively, with 384 native components

#### Scenario: Plain input
- **WHEN** a model with no known instructions or overrides embeds "x" and "y"
- **THEN** both inputs are unchanged

### Requirement: Model acquisition is automatic and bounded to assets

Local mode SHALL fetch the selected GGUF on cache miss by default. It SHALL reuse complete cached files without update checks. `auto_download = false` SHALL forbid all model-host requests, including metadata and optional files. Model acquisition SHALL NOT transmit memory or query text, HTTP provider credentials or unrelated local files. Downloads SHALL NOT expose secrets in status, errors, logs or events.

#### Scenario: Cache once and restart offline
- **WHEN** a fresh local server prepares its model, then restarts with a complete cache and no network
- **THEN** the initial requests concern only the selected artifacts, the restart serves local semantic recall without remote requests, and an isolated `MEMI_HOME` contains the cache outside SQLite

#### Scenario: Offline cache miss
- **WHEN** downloads are disabled and a required asset is absent
- **THEN** no request is sent, the local state reports `failed` with the missing asset and remedy, and ordinary writes and keyword reads remain usable

#### Scenario: Interrupted or refused download
- **WHEN** a fetch is interrupted or refused with credentials configured in the environment
- **THEN** no partial file is accepted as complete, errors disclose no credentials or private inputs, and a later successful preparation can recover without erasing memories

### Requirement: Device selection is observable and recoverable

`device` SHALL accept only `auto` (default) or `cpu`. CPU SHALL bypass accelerator initialization. Automatic mode SHALL prefer the supported accelerator in an accelerator build and use CPU without warning in a CPU-only build. When an accelerator is unavailable in an accelerator build or fails recoverably, automatic mode SHALL try the same model on CPU, warn in logs and expose the reason. A failed CPU fallback SHALL degrade semantic search without changing model or provider.

#### Scenario: Prefer acceleration or choose CPU
- **WHEN** the same model is run on a supported accelerator build with working hardware under `auto` and `cpu`
- **THEN** status reports the actual GPU and Vulkan or Metal for `auto` and CPU for `cpu`, not merely the requested preference

#### Scenario: Automatic accelerator fallback is visible
- **WHEN** automatic mode on an accelerator build cannot use its accelerator or encounters a recoverable accelerator failure during initialization, model load, probing or inference
- **THEN** memi logs one warning on transition and reports the fallback reason; a working CPU fallback reports actual CPU execution and continues with the same model, and if CPU also fails, writes and keyword retrieval still succeed

#### Scenario: Automatic CPU on a CPU-only build is normal
- **WHEN** the model runs under `auto` on a CPU-only build
- **THEN** status reports CPU without a fallback reason and no fallback warning is logged

### Requirement: Release idle model resources

The server SHALL release local model resources after `idle_timeout` without inference demand (default `10m`, `0` disables unloading). It SHALL NOT unload during active or queued inference. A subsequent uncached request or background job SHALL reload the configured model once for concurrent demand. Idle unload SHALL NOT clear stored vectors, reindex or require another download.

#### Scenario: Unload and wake on demand
- **WHEN** the queue drains, ten idle minutes elapse, status and keyword reads occur and several new semantic queries then arrive together
- **THEN** the model reports `unloaded` until needed, usable stored vectors remain, only one reload starts, and inference resumes without changing the generation

#### Scenario: Keep warm or busy
- **WHEN** the timeout is zero or an inference job is still active at the idle boundary
- **THEN** the loaded model remains resident

### Requirement: Account for the tokenizer's real input limit

For local inference `max_tokens` SHALL be a positive optional ceiling within model capacity. Count the rendered prefix, title and special tokens. Re-split oversized documents before inference, honoring the existing chunk cap and marking omissions `embedding.truncated`. Never silently discard a query suffix or embed a prefix alone. Reject impossible limits and report an unrepresentable input as `input_too_large`.

#### Scenario: Short context and dense text
- **WHEN** text fits `chunk_chars` but the chosen tokenizer would truncate it at 512 tokens, including the title
- **THEN** later content is searchable through further chunks, each fits the limit, and any omitted tail at the 16-chunk cap is explicitly marked

#### Scenario: Oversized query or title
- **WHEN** a full query cannot fit or a document title alone consumes the token budget
- **THEN** no silently truncated vector is used; recall reports the semantic input failure and the affected document reports `input_too_large` without blocking other records

## MODIFIED Requirements

### Requirement: Templates can be customized

Configuration SHALL allow overriding the query template, document template and input size limit independently of model selection. Each template SHALL contain `{text}`; a template without it SHALL be rejected at configuration load.

#### Scenario: Template without placeholder
- **WHEN** the configured query template is `search:` and any memi command runs
- **THEN** memi exits 1 with error code `invalid_config` naming the template

### Requirement: Vectors are normalized and truncated by dimension

Both providers SHALL use one configured dimension and L2-normalize vectors before indexing or comparison. Keep leading components of a longer vector only at supported Matryoshka dimensions; EmbeddingGemma 2 supports 512, 256 and 128 from 768. Weight quantization SHALL NOT change stored vectors to quantized numbers.

#### Scenario: 768 truncated to 256
- **WHEN** `embeddinggemma-2` is configured at 256 dimensions and the provider returns 768 components
- **THEN** the stored vector has 256 components, equal to the first 256 scaled to unit length (norm 1 +/- 1e-6)

### Requirement: Writes never wait for embeddings

Unless explicitly waiting, `memi write`, consolidation, import and sync SHALL commit and return without waiting for downloading, loading, probing or inference. Changed searchable input SHALL become `pending` with a configured provider, otherwise `disabled`. Results SHALL report each memory's `embedding.state`.

#### Scenario: Endpoint down during a write
- **WHEN** the endpoint refuses connections and `memi write "x"` runs
- **THEN** memi exits 0 with `embedding.state` `pending`

#### Scenario: Slow endpoint does not slow writes
- **WHEN** the provider takes 5 seconds to answer and `memi write "x"` runs
- **THEN** the command returns in under 1 second

#### Scenario: No embedding configured
- **WHEN** no provider is configured and `memi write "x"` runs
- **THEN** memi exits 0 with `embedding.state` `disabled`, and keyword recall finds the memory

### Requirement: The server embeds pending memories in the background

The server SHALL drain the durable queue oldest first in bounded batches, without a client command. `batch_size` limits inputs to 1 through 16; the HTTP default is 16 and the local default adapts within that range. Interactive requests SHALL have priority between local batches. Local CPU use SHALL respect a positive configured `cpu_threads` limit or a conservative automatic default.

#### Scenario: Pending memory is embedded without further commands
- **WHEN** a healthy test provider is ready and `memi write "x"` runs
- **THEN** within 10 seconds `memi get <id>` shows `embedding.state` `embedded`, without any further command

#### Scenario: Batch size is respected
- **WHEN** 40 memories are pending and `batch_size` is 16
- **THEN** no provider request carries more than 16 inputs

#### Scenario: Pending work survives a stop
- **WHEN** five memories are written during provider unavailability and the server restarts with the provider working
- **THEN** all five become `embedded` without another command or duplicate vectors

#### Scenario: Interactive demand during reindex
- **WHEN** a local backlog exists, `cpu_threads` is 2 and a query arrives during a batch
- **THEN** the query is served before draining the backlog, inference respects the thread budget, and writes and keyword reads do not wait for inference

### Requirement: One embedding configuration is in use

Use one compatible vector generation. Include provider, model, selected weights and tokenizer, input shaping, templates, dimension and normalization in compatibility decisions. On restart with incompatible settings, memi SHALL exclude old vectors immediately, retain them until the replacement passes a valid probe, then atomically reset derived vector state, log at `info` and queue live records. Never compare across generations.

#### Scenario: First configuration queues everything
- **WHEN** a provider is configured for the first time on a store holding 5 live memories
- **THEN** `memi embeddings status` reports them pending and the worker indexes them after preparation succeeds

#### Scenario: Model change re-embeds in place
- **WHEN** 100 records embedded at 768 dimensions switch to a working 1024-dimensional model on restart
- **THEN** after probing, all 100 are queued, old vectors are removed and the worker incrementally indexes the new generation

#### Scenario: Recall during re-embedding
- **WHEN** 40 of 100 records have been re-embedded and `memi recall "x"` runs
- **THEN** recall compares only those 40 new vectors, finds other records by keyword and reports `degraded` with signal `semantic` and reason `reembedding`

#### Scenario: Failed replacement preserves the previous index
- **WHEN** a different local provider with the same model label and dimension fails to load or produces an invalid probe
- **THEN** previous vectors are neither used nor discarded, keyword search remains available, and restarting with the original configuration reuses still-current records while scheduling new or edited ones

#### Scenario: No stale results after switching
- **WHEN** the provider, GGUF file, tokenizer or effective input rules change and the replacement passes its probe
- **THEN** the old query cache, Map, similarity results, near-duplicate pairs and late completions cannot contribute to the new generation; memory IDs, contents, history and usage are preserved

#### Scenario: A compatible device change is not a model change
- **WHEN** the backend or reported GPU name changes with otherwise unchanged embedding identity
- **THEN** memi compares a sample of stored inputs including the longest on the new execution path and keeps the index only if it can compare and all normalized dot products are at least `0.999`; otherwise it rebuilds after a valid probe. Device name is stored separately from embedding identity and the JSONL format is unchanged.

### Requirement: Embedding status reports coverage

`memi embeddings status` and `memi server status` SHALL identify provider (`disabled`, `http`, `local`), model, dimension, embedded, pending and failed counts excluding forgotten records, `reembedding`, last error, worker (`running`, `idle`, `backoff` or `disabled`) and HTTP endpoint and circuit when applicable. For local inference report engine `llama.cpp`, requested and active device, backend, optional device name, fallback reason and model state independently of the worker. Memi SHALL persist the provider and, for local inference, the repository and GGUF file atomically with the activated index, including on verified reuse. While a local model downloads or loads, status and stats SHALL count retained vectors only if those stored values identify the same local repository and file, regardless of device. Missing metadata SHALL NOT establish a local match. Otherwise, status and stats SHALL report all live records as pending with none embedded. Retained counts SHALL NOT imply semantic readiness or vector transfer eligibility. `reembedding` SHALL be true only for an actual rebuild.

#### Scenario: Status after failures
- **WHEN** 10 memories are embedded, 2 are pending and 1 failed
- **THEN** `memi embeddings status` reports those counts, with the failure's error

#### Scenario: Forgotten memories are not covered
- **WHEN** 5 memories are embedded, 2 are then forgotten and `memi embeddings status` and `memi server status` run
- **THEN** both report 3 embedded memories, and `memi stats` reports `embedding.embedded` 3 and `states.forgotten` 2

#### Scenario: Prepare a different local selection
- **WHEN** the server switches from HTTP to local inference or selects a different GGUF repository or file and the local model is still downloading or loading
- **THEN** CLI, stats, MCP health and UI status report all live records as pending and none as embedded, and `reembedding` is false until a rebuild actually starts

#### Scenario: Verify a potentially reusable local selection
- **WHEN** a local model is still downloading or loading after a restart with the same stored repository and file, even if the device preference changed
- **THEN** status and stats report retained coverage while the semantic read and transfer guards still apply and `reembedding` remains false during preparation

#### Scenario: Distinguish idle from unavailable
- **WHEN** a local model downloads, loads, becomes ready, unloads or fails
- **THEN** `model_state` reports `downloading`, `loading`, `ready`, `unloaded` or `failed` respectively; `device` and `backend` identify actual execution only when loaded, and HTTP mode never guesses remote hardware
