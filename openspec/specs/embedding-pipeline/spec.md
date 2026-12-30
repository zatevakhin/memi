# embedding-pipeline Specification

## Purpose
memi optionally turns text into vectors using one configured provider: an OpenAI-compatible
HTTP endpoint or in-process llama.cpp with GGUF in a local-capable build. Model selection controls default
formatting, with configurable task templates, vector truncation and chunking. A durable background
queue processes embeddings without blocking writes and rebuilds when a compatible index cannot be
retained. The server reports provider readiness and coverage separately from keyword search.

## Requirements

### Requirement: Embeddings come only from an external endpoint

memi SHALL compute embeddings only by calling a configured HTTP endpoint that implements the OpenAI embeddings API. It SHALL send `POST <base_url>/embeddings` with `model`, an `input` array and `encoding_format` `float`. It SHALL match the returned vectors to inputs by their `index`. memi SHALL contain no embedding model.

#### Scenario: Request shape
- **WHEN** the worker embeds two memories with base URL `http://127.0.0.1:8091/v1` and model `embeddinggemma-2`
- **THEN** the endpoint receives `POST /v1/embeddings` with `model` `embeddinggemma-2`, an `input` array of two strings and `encoding_format` `float`

#### Scenario: Out-of-order response
- **WHEN** the endpoint returns the vectors for indexes 1 and 0 in that order
- **THEN** each memory gets the vector whose `index` matches its input position

### Requirement: API keys stay out of storage and output

When an endpoint needs a key, the configuration SHALL name the environment variable that holds it, and memi SHALL send it as a bearer token. The key SHALL never be written to the database, configuration output, logs, events, errors or MCP results.

#### Scenario: Key is redacted
- **WHEN** `MEMI_TEST_KEY=s3cret` is the configured key variable and `memi config show` and `memi doctor` run
- **THEN** neither output contains `s3cret`, and the endpoint received `Authorization: Bearer s3cret`

### Requirement: Model presets define task templates

memi SHALL apply a query template to recall queries and a document template to memories, with `{text}` and `{title}` placeholders. The title is the memory's summary, or `none` when the summary was defaulted from the text. The built-in presets are `embeddinggemma-2`, `embeddinggemma`, `nomic-embed-text`, `qwen3-embedding` and `plain`. The scenarios below give their templates.

#### Scenario: EmbeddingGemma 2 document input
- **WHEN** a memory with summary "Prefs" and text "User likes terse answers" is embedded with the `embeddinggemma-2` preset
- **THEN** the endpoint receives the input `title: Prefs | text: User likes terse answers`

#### Scenario: Defaulted summary uses no title
- **WHEN** a memory remembered without a summary is embedded with the same preset
- **THEN** its input starts with `title: none | text: `

#### Scenario: EmbeddingGemma 2 query input
- **WHEN** `memi recall "deploy days"` runs with the same preset
- **THEN** the endpoint receives the input `task: search result | query: deploy days`

#### Scenario: EmbeddingGemma 1 uses the same templates
- **WHEN** the same memory and query are embedded with the `embeddinggemma` preset
- **THEN** the endpoint receives the same inputs as with `embeddinggemma-2`

#### Scenario: Nomic prefixes
- **WHEN** the memory text "x" and the query "y" are embedded with the `nomic-embed-text` preset
- **THEN** the endpoint receives `search_document: x` for the memory and `search_query: y` for the query

#### Scenario: Qwen3 instruction
- **WHEN** the memory text "x" and the query "y" are embedded with the `qwen3-embedding` preset
- **THEN** the endpoint receives `x` for the memory, and `Instruct: Given a question, retrieve memories that answer it` followed by a newline and `Query: y` for the query

#### Scenario: Plain preset
- **WHEN** the memory text "x" and the query "y" are embedded with the `plain` preset
- **THEN** the endpoint receives `x` and `y` unchanged

### Requirement: Templates can be customized

The configuration SHALL be able to override the query template, the document template and the input size limit of any preset, and to define a model with no preset. A template SHALL contain `{text}`; a template without it SHALL be rejected when the configuration is loaded.

#### Scenario: Template without placeholder
- **WHEN** the configured query template is `search:` and any memi command runs
- **THEN** memi exits 1 with error code `invalid_config` naming the template

### Requirement: Vectors are normalized and truncated by dimension

The configured embedding SHALL have one dimension. memi SHALL keep the leading components of a longer vector only when the model's preset declares that truncation, as Matryoshka dimensions; EmbeddingGemma 2 declares 512, 256 and 128 for its 768. memi SHALL L2-normalize every vector before storing it or querying with it.

#### Scenario: 768 truncated to 256
- **WHEN** `embeddinggemma-2` is configured at 256 dimensions and the endpoint returns 768 components
- **THEN** the stored vector has 256 components, equal to the first 256 scaled to unit length (norm 1 ± 1e-6)

### Requirement: Dimension mismatches fail loudly

When the endpoint returns a vector whose length is neither the configured dimension nor a declared truncation source for it, memi SHALL store nothing for that memory. It SHALL mark the memory `failed` with error `dimension_mismatch`, giving the expected and received lengths, and `memi doctor` SHALL report the mismatch.

#### Scenario: Model swapped behind the endpoint
- **WHEN** 768 dimensions are configured and the endpoint starts returning 1024-component vectors
- **THEN** newly embedded memories become `failed` with `dimension_mismatch` (expected 768, received 1024), and `memi doctor` exits 3 naming the mismatch

### Requirement: Writes never wait for embeddings

Remember, update, supersede, consolidate, import and sync SHALL commit and return without contacting the embedding endpoint. Each memory whose embedded text changed SHALL become `pending`. The result SHALL report each memory's `embedding.state`.

#### Scenario: Endpoint down during a write
- **WHEN** the endpoint refuses connections and `memi write "x"` runs
- **THEN** memi exits 0 with `embedding.state` `pending`

#### Scenario: Slow endpoint does not slow writes
- **WHEN** the endpoint takes 5 seconds to answer and `memi write "x"` runs
- **THEN** the command returns in under 1 second

#### Scenario: No embedding configured
- **WHEN** no endpoint is configured and `memi write "x"` runs
- **THEN** memi exits 0 with `embedding.state` `disabled`, and keyword recall finds the memory

### Requirement: The server embeds pending memories in the background

While it runs, the server SHALL embed pending memories in batches of at most `batch_size` inputs (default 16), oldest first, with no further command. The queue SHALL be durable: memories pending when the server stops SHALL stay pending and SHALL be embedded after it starts again.

#### Scenario: Pending memory is embedded without further commands
- **WHEN** the endpoint is healthy and `memi write "x"` runs
- **THEN** within 10 seconds `memi get <id>` shows `embedding.state` `embedded`, without any further command

#### Scenario: Batch size is respected
- **WHEN** 40 memories are pending and `batch_size` is 16
- **THEN** no request to the endpoint carries more than 16 inputs

#### Scenario: Pending work survives a stop
- **WHEN** the endpoint is down, 5 memories are remembered, the server is stopped, the endpoint recovers, and the server starts again
- **THEN** all 5 memories become `embedded` without any further command

### Requirement: Transient failures are retried and permanent failures recorded

The worker SHALL retry these failures with exponential backoff and jitter, honouring `Retry-After`: connection errors, timeouts, HTTP 408, HTTP 429 and HTTP 5xx. It SHALL retry up to `max_attempts` (default 8). Other failures, and exhausted attempts, SHALL mark the memory `failed` with the error. `embeddings retry` SHALL re-queue failed memories, all of them or by ID.

#### Scenario: Two server errors, then success
- **WHEN** the endpoint answers 503 twice and then succeeds
- **THEN** the memory becomes `embedded` after 3 attempts

#### Scenario: Client error is permanent
- **WHEN** the endpoint answers 400 with "invalid model"
- **THEN** the memory becomes `failed` with that message, and the worker stops sending it

#### Scenario: Failed memories are retried on request
- **WHEN** `memi embeddings retry --failed` runs after the endpoint is fixed
- **THEN** the failed memories become `pending` and are then embedded

### Requirement: Oversized inputs are split further

When the endpoint rejects an input as too large, the worker SHALL split that memory into smaller chunks and retry, halving the chunk size each time. The rejection is HTTP 413, or an error message saying the input is too large or exceeds the context or batch size. Below a minimum chunk size (default 200 characters), the memory SHALL be marked `failed` with `input_too_large`.

#### Scenario: llama.cpp batch limit
- **WHEN** the endpoint answers HTTP 500 with "input is too large to process. increase the physical batch size" for a 1500-character chunk, and accepts 750-character chunks
- **THEN** the memory becomes `embedded` from chunks of at most 750 characters

### Requirement: Long texts are embedded as chunks

A text longer than the chunk size SHALL be split into overlapping chunks at paragraph, sentence or whitespace boundaries. The default chunk size is 1500 characters with 150 overlapping, capped at 16 chunks. Each chunk SHALL use the memory's title. A memory's similarity SHALL be the best of its chunks. Text beyond the cap SHALL not be embedded, and the memory SHALL report `embedding.truncated` true.

#### Scenario: Match in a later chunk
- **WHEN** a 6000-character memory mentions "kubernetes" only in its last paragraph, and semantic recall asks about kubernetes
- **THEN** the memory is returned, and `explain` names the chunk that matched

### Requirement: Unchanged content is not re-embedded

memi SHALL fingerprint the exact text it would send for each chunk. A change that leaves every fingerprint the same SHALL not re-embed the memory, and SHALL not change its `embedding.state`. A restore SHALL not re-embed a memory whose vectors are still stored.

#### Scenario: Summary set to the same title
- **WHEN** an embedded memory's topics change but its text and summary do not
- **THEN** the endpoint receives no request for it, and its state stays `embedded`

### Requirement: One embedding configuration is in use

The store SHALL hold vectors for one embedding configuration only: model, dimension, query template and document template. A query SHALL only ever be compared with vectors made by the same configuration. When the server starts with an embedding configured and the store holds vectors for another configuration, or none, it SHALL delete the stored vectors and mark every live memory `pending`. It SHALL log the change at `info`.

#### Scenario: First configuration queues everything
- **WHEN** an endpoint is configured for the first time on a store holding 5 memories, and the server starts
- **THEN** `memi embeddings status` shows 5 memories pending, and they are then embedded

#### Scenario: Model change re-embeds in place
- **WHEN** 100 memories are embedded with `embeddinggemma-2` at 768 dimensions, the configuration changes to `qwen3-embedding` at 1024, and the server restarts
- **THEN** all 100 memories become `pending`, no 768-dimension vector remains, and they are embedded again with the new model

#### Scenario: Recall during re-embedding
- **WHEN** 40 of 100 memories have been re-embedded after a model change, and `memi recall "x"` runs
- **THEN** recall compares the query only with the 40 new vectors, finds the others by keyword, and reports `degraded` with signal `semantic` and reason `reembedding`

### Requirement: Re-embedding can be requested

`embeddings reindex` SHALL delete the stored vectors and mark every live memory `pending`, for example after the model file behind the same name was replaced. It SHALL return at once with the number of memories queued.

#### Scenario: Forced re-embed
- **WHEN** `memi embeddings reindex` runs on a store with 50 embedded memories
- **THEN** it returns at once reporting 50 queued, and all 50 are embedded again

### Requirement: The server tracks endpoint health

The server SHALL track each endpoint's last success, last error and count of consecutive failures. After the configured number of consecutive failures (default 3), recall SHALL skip the endpoint for a cool-down (default 30 seconds), and report `circuit_open`. One success SHALL reset the count.

#### Scenario: Open circuit skips the network
- **WHEN** three consecutive embedding calls failed within the cool-down, and `memi recall "x"` runs
- **THEN** recall sends no request to the endpoint, and reports `degraded` reason `circuit_open`

### Requirement: Embedding status reports coverage

`embeddings status` SHALL report:
- the configured model, dimension and endpoint;
- the counts of embedded, pending and failed memories, not counting forgotten memories;
- the last error;
- the endpoint's circuit state;
- the state of the server's embedding worker: `running`, `idle`, `backoff` or `disabled`.

#### Scenario: Status after failures
- **WHEN** 10 memories are embedded, 2 are pending and 1 failed
- **THEN** `memi embeddings status` reports those counts, with the failure's error

#### Scenario: Forgotten memories are not covered
- **WHEN** 5 memories are embedded, 2 of them are then forgotten, and `memi embeddings status` and `memi server status` run
- **THEN** both report 3 embedded memories, and `memi stats` reports `embedding.embedded` 3 and `states.forgotten` 2
