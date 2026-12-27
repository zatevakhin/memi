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
| `lua eval` | Runs [Luau source](#evaluate-luau) on request without installing it |
| `config show`, `path`, `init` | Shows or starts the [settings](settings.md) |
| `doctor` | Checks the client's settings and the server's health |
| `stats` | Counts records by scope, kind and state |
| `similar` | Finds the records closest to a record or a text |
| `maintenance` | `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge`, `describe-scope` |
| `sources sync`, `list` | Keeps the notes of a Markdown folder in memi |
| `export`, `import` | Writes and reads the [JSONL format](export-format.md) |
| `exec` | Runs many commands from a file ([Batches](records.md#batches)) |
| `events` | Reads or follows the [change feed](events.md) |
| `embeddings status`, `reindex`, `retry` | Shows the embedding queue, makes all vectors again, or tries failed ones again ([Retrieval](retrieval.md#degradation-and-re-embedding)) |
| `wait` | Waits for embeddings that are still on their way |
| `package`, `view`, `entity`, `link`, `graph` | [Packages](packages.md), views, entities and relations |
| `version` | Shows the version without asking the server |

## Evaluate Luau

Use a server built with the optional Cargo feature `lua` (for example, `cargo build --features lua`). The default build omits Luau. Opt in on the server in `config.toml`, then restart it:

<!-- tested: lua-opt-in -->
```toml
[lua]
enabled = true
```

`memi server status` reports `lua.compiled` and `lua.enabled` separately. If execution is unavailable, `lua eval` returns `lua_unavailable`; other operations still work. Enable execution only for trusted deployments. Callers with access to the control socket or `/api` use the server's existing permissions; callers on MCP can [choose a profile](mcp.md#luau-tools). The web UI cannot evaluate source.

<!-- tested: lua-expression -->
```sh
printf 'return args.n * 2' | memi lua eval --scope demo --in - --parameters '{"n":21}'
```

This returns `{"ok":true,"value":42}`. `--in FILE` reads a local file; `--in -` reads stdin. The CLI sends source, not a path. `--parameters` is a JSON object exposed as `args`, defaulting to `{}`. Source and parameters are not installed, saved or logged. Each request runs in a fresh sandbox without file, process or arbitrary network access. By default evaluation is passive: it takes one snapshot and does not record usage. Scope patterns can select only scopes the caller may read.

| Binding | Operation |
| --- | --- |
| `memi.get(id)`, `memi.history(id)` | One visible record or its ordinary history response |
| `memi.query(filters)` | Iterator over exact matches; no `cursor`, `limit` or `view` input |
| `memi.view(name, parameters)` | Iterator over a declarative view's matches; uses query permission |
| `memi.recall(request)`, `memi.context(request)`, `memi.similar(request)` | Ordinary ranked results, briefing or similarity response, including degradation |
| `memi.graph(request)`, `memi.catalog(request)`, `memi.stats(request)` | Ordinary responses limited to visible data |
| `memi.write(request)`, `memi.link(request)` | Ordinary record write or link addition, only in mutation mode |

Bindings use the existing request fields and operation permissions. Iterators freeze their selected IDs on open; a new query in a mutation sees earlier edits. The invocation can select at most **1,024 rows** in total across query and view iterators, including rows not visited after a `break`. Mutation mode allows at most **128 mutation items** total, counting each item of a batched write and each link request. Other limits include 64 KiB of source, 16 MiB of VM memory, 1,024 host calls, 8 MiB of aggregate host JSON work, 1 MiB each for parameter and returned JSON, and a finite execution budget. Limit failures abort rather than returning truncated exact results.

For mutations, supply one literal `--scope` and either `--dry-run` or `--write`. Both require write permission. A preview stages real changes, lets reads see them, then rolls everything back. It returns `value`, `committed: false` and an ordered `changes` list (actions, IDs, changed fields and validation issues). It leaves no rows, history, links, idempotency keys, events or queued jobs. Proposed IDs are not durable and a preview is not a reservation. `--write` reruns the script against current state and commits atomically; use `expected_version` to detect intervening edits and normal idempotency keys for creations. Do not retry an unknown commit outcome blindly.

In either mutation mode, recall must be explicitly keyword-only, context must have no query, and similarity must use a stored ID. No model request is made inside a mutation. A failed mutation or invalid return value rolls back the invocation. See [control methods](protocol.md#evaluate-luau) and [MCP tools](mcp.md#luau-tools) for the equivalent request shapes.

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
| 2 | Something is not available: no server, a lost connection, a store that does not open, another version, or no embedding endpoint where one is required. `doctor` reports these as failed checks, with 3. |
| 3 | The operation failed, was refused, or was done only in part, such as an import with rejected records |
| 4 | The time ran out, or the command was interrupted |
