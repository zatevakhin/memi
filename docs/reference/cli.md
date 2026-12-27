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
| `package`, `view`, `operation`, `entity`, `link`, `graph` | [Packages](packages.md), [saved programs](#save-luau-programs), entities and relations |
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
| `memi.view(name, parameters)` | Iterator for a declarative view, JSON value for a computed view; uses query permission |
| `memi.recall(request)`, `memi.context(request)`, `memi.similar(request)` | Ordinary ranked results, briefing or similarity response, including degradation |
| `memi.graph(request)`, `memi.catalog(request)`, `memi.stats(request)` | Ordinary responses limited to visible data |
| `memi.write(request)`, `memi.link(request)` | Ordinary record write or link addition, only in mutation mode |

Bindings use the existing request fields and operation permissions. Iterators freeze their selected IDs on open; a new query in a mutation sees earlier edits. The invocation can select at most **1,024 rows** in total across query and view iterators, including rows not visited after a `break`. Mutation mode allows at most **128 mutation items** total, counting each item of a batched write and each link request. Other limits include 64 KiB of source, 16 MiB of VM memory, 1,024 host calls, 8 MiB of aggregate host JSON work, 1 MiB each for parameter and returned JSON, and a finite execution budget. Limit failures abort rather than returning truncated exact results.

For mutations, supply one literal `--scope` and either `--dry-run` or `--write`. Both require write permission. A preview stages real changes, lets reads see them, then rolls everything back. It returns `value`, `committed: false` and an ordered `changes` list (actions, IDs, changed fields and validation issues). It leaves no rows, history, links, idempotency keys, events or queued jobs. Proposed IDs are not durable and a preview is not a reservation. `--write` reruns the script against current state and commits atomically; use `expected_version` to detect intervening edits and normal idempotency keys for creations. Do not retry an unknown commit outcome blindly.

In either mutation mode, recall must be explicitly keyword-only, context must have no query, and similarity must use a stored ID. No model request is made inside a mutation. A failed mutation or invalid return value rolls back the invocation. See [control methods](protocol.md#evaluate-luau) and [MCP tools](mcp.md#luau-tools) for the equivalent request shapes.

An uncaught `error("stop")` or `assert(false, "record changed")` returns `lua_error` with bounded text to the caller. For other raised values, the error names the type instead. Syntax errors include a short compiler hint when it can be shown without quoting source. Nested failures include the view call chain. Error text is not logged or added to events.

## Save Luau programs

Try a read with `memi lua eval --scope demo --in note-count.lua`, then give the same source a name so others can reuse it. A view is read-only. An operation is an explicit atomic write. The following example establishes the `demo` scope and saves both kinds of program:

<!-- tested: saved-programs-publish -->
```sh
memi write --scope demo --kind note 'An existing note'

cat > note-count.lua <<'LUA'
local count = 0
for _ in memi.query({kind = 'note'}) do
    count += 1
end
return count
LUA
cat > note-count.json <<'JSON'
{"name":"local.note-count","description":"Count notes in this scope","lua_file":"note-count.lua"}
JSON
memi view save --scope demo --in note-count.json

cat > add-note.lua <<'LUA'
local result = memi.write({kind = 'note', text = args.text})
return result.created
LUA
cat > add-note.json <<'JSON'
{"name":"local.add-note","description":"Add one note","parameters":{"text":{"type":"string"}},"lua_file":"add-note.lua"}
JSON
memi operation save --scope demo --in add-note.json
rm note-count.lua note-count.json add-note.lua add-note.json
```

The CLI reads `lua_file` relative to the definition file and sends source, not a path. You can use inline `lua` instead. There is no runtime dependency on these files. Save and package installation check the definition but never run it; neither do binding, import, startup or discovery. There are no scheduled runs or lifecycle hooks.

Use `memi catalog --scope demo --view local.note-count` or `memi catalog --scope demo --operation local.add-note` to see source, parameters, availability and revision. To replace or remove a local definition, supply the current `expected_version` (`--expected-version` on remove). If it changed, read and review the new revision instead of overwriting it.

<!-- tested: saved-programs-query -->
```sh
memi query --scope demo --view local.note-count
```

<!-- tested: saved-programs-preview -->
```sh
memi write --scope demo --operation local.add-note --parameters '{"text":"Another note"}' --dry-run
```

Omit `--dry-run` to commit. Do not mix an operation with ordinary write targets or record fields. The result includes `operation`, `revision`, `value`, `changes` and `committed`. Inside an operation, use record `expected_version` guards for updates; a conflict rolls back the transaction. Named calls use the caller's scopes and permissions, not the author's. No permission to publish or evaluate arbitrary source is needed to invoke a saved program.

Nested `memi.view` calls are read-only, narrow the parent scopes and share the snapshot and budgets, including any tentative writes from the enclosing operation. Cycles are rejected, and an invocation can descend through at most 16 nested computed views. A script cannot invoke a saved operation.

When Luau is disabled or absent, programs can still be saved, inspected and transferred; invoking a visible program returns `lua_unavailable`. Declarative views still run. The web UI can inspect source and explicitly run available computed views; it never runs operations or accepts ad hoc source.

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
