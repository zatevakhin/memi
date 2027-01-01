# Embedding backends

```toml
[embedding]
preset = "embeddinggemma-2"
url = "http://localhost:8091/v1"
model = "embeddinggemma-2"
dims = 768
```

An embedding is a list of numbers that stands for the meaning of a text. memi does not run a model. It asks a service that speaks the OpenAI-compatible `POST /v1/embeddings`, on your machine or elsewhere. `url` is the base that ends in `/v1`; memi adds `/embeddings`. Without `[embedding]`, search goes by words only.

We recommend EmbeddingGemma 2. A local service such as llama.cpp or Ollama is enough for everything memi does. [Search by meaning](../guides/search-by-meaning.md) shows the whole way, and [Settings](settings.md#embeddings) lists all keys.

## Exclude a record type

Set `embed = false` in a package type to keep its records out of document embedding, reindexing and similarity. Records still work in word search, structured queries and explicit links. Their `embedding` is `{"state":"disabled","reason":"type"}`. Turning the switch off removes existing chunks, queue entries and near-duplicate pairs for the type where it is bound. Turning it back on queues eligible live records if a provider is configured.

The status and MCP health responses count visible live records separately as `eligible` and `excluded`. Statistics report these counts as `embedding_eligible` and `embedding_excluded`. Excluded records are not failed or pending.

`forget.drop_embedding = true` removes the record's chunks, work and duplicate pairs when it is forgotten. The record stays readable by ID with `--include-forgotten`; its embedding reports `reason: forgotten`, unless `reason: type` takes precedence. Expiry alone keeps embeddings. Removing chunks frees slots for SQLite to reuse, not necessarily file space. A 768-component chunk uses about 3 KB of vector data; vec0 reserves blocks of 1,024 slots per scope. Restoring a record queues missing embeddings if permitted; a compatible retained embedding is reused.

## llama.cpp and EmbeddingGemma 2

Start [llama-server](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md):

```sh
llama-server --embedding -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --no-mmproj \
  --alias embeddinggemma-2 --port 8091 -c 8192 -b 8192 -ub 8192
```

`--no-mmproj` leaves out the part for pictures, a download of 554 MB that memi does not need.

Then write the section above into `config.toml`, or let memi do it:

```sh
memi config init --preset embeddinggemma-2 --url http://localhost:8091/v1
```

It writes `preset`, `url`, `model` (the name of the preset) and `dims`, if the preset knows it. The templates are not written; they come from the preset.

## Ollama

Start `ollama serve` if it is not running, then `ollama pull nomic-embed-text`. Use Ollama's [OpenAI-compatible API](https://docs.ollama.com/openai), not `/api/embed`.

```toml
[embedding]
preset = "nomic-embed-text"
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

## Presets

Many models want a certain text around a question or a record. A preset knows it.

| Preset | Length of a vector | Can be shortened to |
| --- | --- | --- |
| `embeddinggemma-2`, `embeddinggemma` | 768 | 512, 256, 128 |
| `nomic-embed-text` | 768 | 512, 256, 128, 64 |
| `qwen3-embedding` | What the service returns | |
| `plain` (default): the text as it is | What the service returns | |

- You can leave out `dims`. If you set it, it must be what the model returns, or one of the shorter lengths above.
- Without a `preset`, `model` is required.
- For another model, set `query_template` and `document_template` yourself. Both must contain `{text}`.

## Changing the model

After a change of the model, `dims` or a template, the server makes all vectors again when it restarts. If the service has a new model under the old name, run `memi embeddings reindex`. See [Degradation and re-embedding](retrieval.md#degradation-and-re-embedding).
