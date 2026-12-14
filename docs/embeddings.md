# Embedding backends

Semantic search uses any local or remote OpenAI-compatible `POST /v1/embeddings`
endpoint. Set `url` in `[embedding]` to the API base ending in `/v1`; memi appends
`/embeddings`. Omit `[embedding]` for keyword-only search.

We recommend EmbeddingGemma 2. A local embedding service such as llama.cpp or
Ollama on the same machine covers all of memi's embedding needs; a hosted API
is optional.

## llama.cpp + EmbeddingGemma 2

Start [llama-server](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md):

```sh
llama-server --embedding -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 \
  --alias embeddinggemma-2 --port 8091 -c 8192 -b 8192 -ub 8192
```

```toml
[embedding]
preset = "embeddinggemma-2"
url = "http://localhost:8091/v1"
model = "embeddinggemma-2"
dims = 768
```

`memi config init --preset embeddinggemma-2 --url http://localhost:8091/v1`
writes this starter section: `preset`, `url`, `model` (set to the preset name)
and `dims` if the preset supplies it. Templates come from the preset at runtime.
Other presets: `embeddinggemma` (same defaults), `nomic-embed-text`,
`qwen3-embedding` and `plain` (unprefixed text).

## Ollama

Start `ollama serve` if it is not already running, then run `ollama pull nomic-embed-text`.
Use Ollama's [OpenAI-compatible API](https://docs.ollama.com/openai), not `/api/embed`.

```toml
[embedding]
preset = "nomic-embed-text"
url = "http://localhost:11434/v1"
model = "nomic-embed-text"
dims = 768
```

## Other OpenAI-compatible endpoints

For a self-hosted backend, start it in embedding mode and use its base URL and
served model ID. For a hosted API, use its existing endpoint; this example uses
[OpenAI](https://platform.openai.com/docs/guides/embeddings). Set `OPENAI_API_KEY`
in the memi server's environment; put only the variable name in config.

```toml
[embedding]
url = "https://api.openai.com/v1"
model = "text-embedding-3-small"
dims = 1536
api_key_env = "OPENAI_API_KEY"
```

- Match `dims` to the model's output size unless using a preset-supported reduction.
- Prefixes in `query_template` and `document_template` depend on the model; both templates must contain `{text}`.
- Changing the model, `dims` or templates rebuilds vectors on restart. If the model changes behind the same config, run `memi embeddings reindex` (see [Retrieval](retrieval.md#degradation-and-re-embedding)).
- Remote endpoints add latency that counts against `[retrieval].semantic_budget_ms` in hybrid recall.
