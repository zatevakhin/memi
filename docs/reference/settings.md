# Settings

memi runs without any settings. To change one, use a flag, an environment variable or the file `config.toml`. A flag wins over the environment, and the environment wins over the file. A value in the environment that is not valid can stop a command even if a flag replaces it.

```sh
memi config path    # where the file is
memi config show    # every setting, its value and where it comes from
```

`memi config show` lists the settings of the server only while one runs. It never prints a token, only whether one is set. The server reads its settings when it starts.

`memi server restart` rereads the settings file and uses the environment of the restart command. It keeps only explicit server flags from the previous launch, and a new flag replaces only the corresponding old one. For settings without a flag, the usual precedence applies: environment, file, then defaults.

## The file

This file holds every setting that has a default, with that default. Write only the lines you want to change.

<!-- tested: defaults -->
```toml
default_scope = "global"

[client]
deadline_secs = 30
start_server = false

[server]
http = true
http_host = "127.0.0.1"
http_port = 3040
mcp = true
api = true
ui = false
ui_hosts = []
read_only = false
max_text_bytes = 262144

[retrieval]
semantic_budget_ms = 3000
near_duplicate_threshold = 0.92
recall_counts_as_use = false
weights = { relevance = 0.70, importance = 0.15, activation = 0.10, pinned = 0.05 }

[events]
retention_days = 30
max_events = 100000

[mcp]
output_schema = false

[lua]
enabled = false
max_rows = 10000
max_answer_bytes = 131072
```

## Where things are

| What | Environment | Flag | File | Default on Linux |
| --- | --- | --- | --- | --- |
| Everything in one folder | `MEMI_HOME` | | | Unset |
| The store | `MEMI_DB` | `--db` (server) | | `~/.local/share/memi/memi.db` |
| The settings | `MEMI_CONFIG` | `--config` | | `~/.config/memi/config.toml` |
| The control socket | `MEMI_SOCKET` | `--socket` | `[client] socket` | `$XDG_RUNTIME_DIR/memi/memi.sock` |

- Logs and other state are in `~/.local/state/memi`. Without `XDG_RUNTIME_DIR`, the socket is in its `run` folder.
- `XDG_DATA_HOME`, `XDG_CONFIG_HOME` and `XDG_STATE_HOME` are respected.
- On macOS, the store and the settings are in `~/Library/Application Support/memi`, and the state is in its `state` folder.
- With `MEMI_HOME`, the store and `config.toml` are in that folder, and state and socket in its `state` and `run` folders. `MEMI_DB`, `MEMI_CONFIG`, `MEMI_SOCKET` and `MEMI_URL` still win over it.

## Every command

| File | Environment | Flag | Default | Meaning |
| --- | --- | --- | --- | --- |
| `default_scope` | `MEMI_SCOPE` | `--scope` | `global` | The scope when none is named |
| `[client] deadline_secs` | `MEMI_DEADLINE` | `--deadline` | 30 seconds | How long a command waits. The flag and the variable take `10s` or `5m`. |
| `[client] start_server` | `MEMI_START_SERVER` | `--start-server` | `false` | Start a server if none is running |
| `[client] url` | `MEMI_URL` | `--url` | Unset | A server on another machine, `http://host:port` |
| `[client] token` | `MEMI_TOKEN` | `--token` | Unset | The API token of that server |
| | `MEMI_MCP_PROFILE` | `memi mcp --profile` | `default` | The [profile](mcp.md#profiles) of an MCP client |
| | `MEMI_LOG`, then `RUST_LOG` | `-v` | `info` for `serve`, else `warn` | What is logged |
| | | `--log-format` | `text` | `text` or `json` |

## The server

| File | Environment | Flag | Default | Meaning |
| --- | --- | --- | --- | --- |
| `[server] http` | `MEMI_HTTP` | `--http[=BOOL]` | `true` | Listen on the HTTP port. Off leaves only the private sockets. |
| `[server] http_host` | `MEMI_HTTP_HOST` | `--http-host` | `127.0.0.1` | The address to listen on |
| `[server] http_port` | `MEMI_HTTP_PORT` | `--http-port` | `3040` | The port; `0` takes a free one |
| `[server] mcp` | `MEMI_MCP` | `--mcp[=BOOL]` | `true` | Serve MCP |
| `[server] api` | `MEMI_API` | `--api[=BOOL]` | `true` | Serve the API for the command line on other machines |
| `[server] ui` | `MEMI_UI` | `--ui[=BOOL]` | `false` | Serve the web UI, which has no login |
| `[server] ui_hosts` | | | `[]` | Extra host names or IP addresses for the [web UI](ui.md#who-can-see-it), without a scheme, port or path. File only; restart to apply. |
| `[server] mcp_token` | `MEMI_MCP_TOKEN` | `--mcp-token` | Unset | The token MCP clients must send |
| `[server] api_token` | `MEMI_API_TOKEN` | `--api-token` | Unset | The token remote command lines must send |
| `[server] read_only` | `MEMI_READ_ONLY` | `--read-only` | `false` | Refuse all changes. [Use](records.md#use) is still counted. |
| `[server] max_text_bytes` | | | 262144 | The longest text of a record |
| `[policy] allowed_scopes` | | `--allow-scope` (repeatable) | All | The only scopes this server gives access to: names, or patterns such as `work:*` |
| `[events] retention_days` | | | 30 | How long the [change feed](events.md) keeps events |
| `[events] max_events` | | | 100000 | How many events it keeps at most |
| `[mcp] output_schema` | | | `false` | Send output schemas with the tool list |
| `[mcp.profiles.NAME]` | | | None | Your own [profiles](mcp.md#profiles) |
| `[lua] enabled` | | | `false` | Allow [Lua execution](lua.md#enable-execution) on a server built with Cargo feature `lua` |
| `[lua] max_rows` | | | 10000 | [Lua row and data budgets](lua.md#bindings-and-limits) |
| `[lua] max_answer_bytes` | | | 131072 | [Lua answer budget](lua.md#bindings-and-limits) |

Switches in the environment take `true`, `false`, `1` and `0`.

## Search

| File | Default | Meaning |
| --- | --- | --- |
| `[retrieval] semantic_budget_ms` | 3000 | How long a search waits for a query embedding, including queueing, cold load and inference |
| `[retrieval] near_duplicate_threshold` | 0.92 | How alike two records must be to count as near-duplicates, -1 to 1 |
| `[retrieval] recall_counts_as_use` | `false` | Whether being found makes a record stronger |
| `[retrieval] weights` | See the file above | What [ranking](retrieval.md#ranking) is made of |

## Embeddings

Without embedding configuration, search by meaning is off. An API key environment setting alone does not enable it. [Embedding backends](embeddings.md) has complete examples.

| `[embedding]` | Environment | Default | Meaning |
| --- | --- | --- | --- |
| `provider` | `MEMI_EMBEDDING_PROVIDER` | `http` with a URL; otherwise off when unconfigured | `http` or explicitly `fastembed` |
| `url` | `MEMI_EMBEDDING_URL` | Required for HTTP | Base of the API, usually ending in `/v1`; forbidden for FastEmbed |
| `model` | `MEMI_EMBEDDING_MODEL` | Required for HTTP; `google/embeddinggemma-2` for FastEmbed | HTTP model name or Hugging Face repository |
| `dims` | `MEMI_EMBEDDING_DIMS` | From the model or its output | The length of a vector |
| `api_key_env` | `MEMI_EMBEDDING_API_KEY_ENV` | Unset | HTTP only: name of the variable holding the key, never the key itself |
| `file` | | Unset | FastEmbed: exact repository-relative Qwen3 GGUF filename; otherwise load safetensors |
| `tokenizer` | | `model` | FastEmbed: repository containing `tokenizer.json` |
| `device` | | `auto` | FastEmbed: `auto` prefers an available accelerator; `cpu` bypasses it |
| `auto_download` | | `true` | FastEmbed: fetch missing assets; `false` forbids all model-host requests |
| `idle_timeout` | | `"10m"` | FastEmbed: release the model after inactivity; `"0"` keeps it warm |
| `cpu_threads` | | Automatic | FastEmbed: positive CPU thread limit |
| `max_tokens` | | Model limit | FastEmbed: positive ceiling for rendered input, within model capacity |
| `query_template` | | From the model | What is sent for a question; must contain `{text}` |
| `document_template` | | From the model | What is sent for a record; must contain `{text}` |
| `chunk_chars` | | 1500; 2000 with `qwen3-embedding` or `Qwen/Qwen3-Embedding-*` | Longer records are embedded in parts of this size |
| `batch_size` | | 16 for HTTP; adaptive for FastEmbed | Input ceiling per batch, 1 to 16 |
| `max_attempts` | | 8 | Tries before a record counts as failed |
| `circuit_failures` | | 3 | Failures in a row after which memi pauses its requests |
| `circuit_cooldown_secs` | | 30 | How long that pause is |
