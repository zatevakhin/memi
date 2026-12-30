# Command line

```sh
memi write --scope myapp --kind preference 'Prefer focused commits'
memi recall --scope myapp --mode keyword 'focused commits'
```

Each command is a short request to a running server. `memi <command> --help` lists the options of a command.

## Everyday commands

| Command | What it does |
| --- | --- |
| `context` | Builds a short briefing for a task or for the start of a session |
| `recall` | Finds the best matches for a question ([Retrieval](retrieval.md)) |
| `get` | Shows records by ID |
| `write` | Creates a record, changes it (`--id`) or replaces it (`--supersede`) ([Records](records.md)) |
| `query` | Returns every record that matches exact conditions or a named view ([Query](query.md)) |
| `catalog` | Shows which scopes, kinds, types and views exist |
| `history` | Shows the earlier versions of a record |

## All other commands

| Command | What it does |
| --- | --- |
| `serve` | Runs the server in the foreground |
| `server start`, `stop`, `restart`, `status` | Manages a server in the background |
| `mcp` | Connects one MCP client to the server ([MCP](mcp.md)) |
| `lua eval` | Runs [Lua source](lua.md#try-a-script) on request without installing it |
| `config show`, `path`, `init` | Shows or starts the [settings](settings.md) |
| `doctor` | Checks the client's settings and the server's health |
| `stats` | Counts records by scope, kind and state |
| `similar` | Finds the records closest to a record or a text |
| `maintenance` | `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge`, `describe-scope` |
| `sources sync`, `list` | Keeps Markdown notes or [OKF references](records.md#sync-and-review-okf-references) in memi |
| `export`, `import` | Writes and reads [JSONL backups](export-format.md); export can also publish one scope as [OKF Markdown](export-format.md#publish-as-okf-markdown) |
| `exec` | Runs many commands from a file ([Batches](records.md#batches)) |
| `events` | Reads or follows the [change feed](events.md) |
| `embeddings status`, `reindex`, `retry` | Shows the provider and queue, makes all vectors again, or tries failed ones again ([Retrieval](retrieval.md#degradation-and-re-embedding)) |
| `wait` | Waits for embeddings that are still on their way |
| `saved add`, `show`, `remove` | Manages [JSON views](query.md#views) and [Lua programs](lua.md#save-a-program) |
| `package`, `entity`, `link`, `graph` | [Packages](packages.md), entities and relations |
| `version` | Shows the version without asking the server |

### Publish one scope

**Publish only what others may read.** OKF does not redact names, machines, places or authored text.

```sh
memi export --format okf --scope reading --out ./published
```

OKF needs one explicit literal `--scope` and a folder on the client. It cannot write to stdout or include forgotten records or vectors. Use JSONL for backups.

## Embedding setup and diagnosis

`memi config init --provider local` writes a starter configuration for a local-capable build. It selects `ggml-org/embeddinggemma-2-GGUF` with `embeddinggemma-2-Q8_0.gguf`. For HTTP, use `memi config init --model NAME --url BASE`; a URL implies HTTP unless a provider is explicitly set. `--force` is required to overwrite an existing file. Neither `config init` nor `config show` loads a model. See [Migrating from presets](embeddings.md#migrating-from-presets) for the retired selectors.

`memi config show` shows the selected provider and settings. `memi embeddings status` and `memi server status` show the running provider and indexing coverage, plus model and device state for local llama.cpp inference. `memi doctor` probes an HTTP embedding service, but for local inference it reads readiness without starting inference: an idle model is healthy, a working CPU fallback is a warning, and failed preparation is a failed check.

An explicit `memi write --wait 1s 'text'` can time out during a local cold start. Exit 4 after a committed write includes the saved ID in `recovery`; the record remains saved and background indexing can finish later. Inspect it with `memi get ID` or wait for it with `memi wait --ids ID`.

## Output

Results are JSON on standard output, one line per result. Messages go to standard error.

| Option | Effect |
| --- | --- |
| `--pretty` | JSON on several lines. Streams refuse it: `events --follow`, `exec`, and `export` without `--out`. |
| `--text` | Text for people, for the commands in the table below. Most others print a label and JSON. Streams refuse it too. |
| `--quiet` | No log and no warnings on standard error. Errors are still reported. `serve` ignores it. |
| `--deadline 10s` | The time for one request (default 30 seconds). `wait` and `events --follow` have a `--timeout` of their own. |
| `--start-server` | Starts a server first if none is running |
| `--no-touch` | Does not record that a record was read |
| `--scope NAME` | The scope. Reads take several, and patterns such as `'fleet:*'`; `stats` uses only the last one. Writes take one, literally. |
| `-v`, `--log-format json` | More messages, or messages as JSON |

| Command with `--text` | Prints |
| --- | --- |
| `recall`, `query`, `similar` | One row per record: ID, scope, kind and summary, separated by tabs |
| `get` | Summary, text and details of every record, as lines with labels. Type, fields, version and validation are only in the JSON. |
| `write` | One row: ID, version, what happened and summary |
| `graph` | One `node` line per node, one `edge` line per edge |
| `context` | The briefing |
| `lua eval` | The JSON result, including `value` |

These are the same texts that an MCP client gets; [Tool results](mcp.md#tool-results) describes them line by line.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done |
| 1 | The command line or the configuration is wrong, or a confirmation is missing |
| 2 | Something is not available: no server, a lost connection, a store that does not open, another version, or unavailable embeddings in a semantic-only search (`embedding_unavailable`). `doctor` exits 3 if a check fails. |
| 3 | The operation failed, was refused, or was done only in part, such as an import with rejected records |
| 4 | The time ran out, or the command was interrupted |
