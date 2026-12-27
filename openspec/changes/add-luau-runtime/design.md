# A script is one request

## Try it without saving it

Example `total.lua` for a caller-defined `expense` type. `args` holds the parameters; the outer request supplies the scope. Lua loops, not a memi aggregation library, do the work.

```lua
local total, missing = 0, 0
for row in memi.query({type = "expense"}) do
    local amount = row.fields.amount
    if amount == nil then
        missing += 1
    else
        total += amount
    end
end
return {total = total, missing = missing}
```

```sh
memi lua eval --scope home --in total.lua
```

`--in -` reads source on stdin. The CLI sends source, never a path. Success returns e.g. `{"ok":true,"value":{"total":42,"missing":1}}`. Missing values are not silently zero. A caller could instead pass `{"script":"return 6 * 7","scopes":["home"]}` to `memory_lua_eval`. No temporary program ID or retained source.

## Modes

| CLI | Control | MCP | Effect |
| --- | --- | --- | --- |
| `memi lua eval --in FILE` | `lua.eval` | `memory_lua_eval` | read-only snapshot |
| same plus `--dry-run` | `lua.write`, `mode:preview` | `memory_lua_write` | real writes rolled back |
| same plus `--write` | `lua.write`, `mode:commit` | `memory_lua_write` | one atomic commit |

Use `script`, `scopes` and optional `parameters` (CLI `--parameters` JSON object). Reads use `query` scope resolution; writes require one literal `--scope`. The MCP and control write forms require an explicit mode, never inferred from source. Treat preview as a write for permissions. A write example, `adjust.lua`:

```lua
local row = memi.get(args.id)
assert(row.version == args.version, "record changed")
local result = memi.write({
    id = row.id, expected_version = args.version,
    fields = {amount = args.amount}
})
return {id = result.memory.id, version = result.memory.version}
```

```sh
memi lua eval --scope home --in adjust.lua --parameters '{"id":"<id>","version":2,"amount":42}' --dry-run
```

Run again with `--write` instead to commit. A preview is not a reservation. The script runs again against current state; include original versions to require the same inputs. A preview reports proposed changes, not durable IDs. Do not retry unknown commit outcomes blindly. Use normal idempotency keys for creations. A large migration uses explicitly chosen small transactions, not one unbounded writer.

## Small host surface

Reuse memi's JSON field names, validation, defaults within the selected scope, error codes, and result objects without CLI `ok`. `args` is data, never substituted into source. The exceptions below avoid forcing programs to implement cursors and one-element wrappers.

| Luau call | Meaning |
| --- | --- |
| `memi.get(id)` | One visible memory, not a list. Unknown ID is `not_found`. |
| `memi.history(id)` | Existing history response. |
| `memi.query(filters)` | Iterator over all matching exact query rows, not one page. No external cursor, limit or view selector; use `break` to stop. |
| `memi.view(name, parameters)` | Declarative view: iterator as for query. A saved Luau view returns its JSON value in change 2. |
| `memi.recall(request)` | Ranked result with scores, warnings and `degraded`. Not an exact query. |
| `memi.context(request)` | Existing briefing, including budget and omissions. |
| `memi.graph(request)` | Existing `node`, `depth`, `relations` and visible `nodes`, `edges`, `truncated`. |
| `memi.similar(request)` | Existing ID or text comparison, not implicit traversal. |
| `memi.catalog(request)`, `memi.stats(request)` | Only data visible within the invocation. |
| `memi.write(request)`, `memi.link(request)` | Mutation modes only. Ordinary write and relation requests, not named operation invocation. |

No generic dispatch by string, injected raw transaction handle, maintenance or package mutation. Use ordinary Luau `error`/`assert` to abort. Build a single typed adapter to the domain layer rather than looping back through RPC. All reads are passive. Resolve permissions for each host call, including calls from a saved definition; a hidden tool is not made available by scripting. The UI can use only its existing permitted reads. Exposed controls are not authentication: as today, a reachable MCP listener allows choosing profiles. Enable scripting only on appropriately trusted deployments.

## Runtime and transaction boundary

- Default Cargo features remain unchanged. `lua` pulls in optional `mlua` with `luau` and JSON conversion support, no JIT or system Lua. `[lua] enabled = true` opts a capable server into execution. Keep definition parsing independent of the interpreter. Advertise build and effective availability separately; a disabled server remains usable.
- Each top-level evaluation gets a fresh `Lua` state with `sandbox(true)`, selected safe libraries and text-only loading. Register only read-only host bindings. No `require`, load functions, native modules, process, clock service, file or network facilities. No executable bytecode input. A subview gets its own environment and arguments within the same invocation, not the parent's globals or writable API. Do not rely on the sandbox alone for host permissions or resource control.
- Bound interpreter memory with `set_memory_limit`, execution with `set_interrupt` and the existing request deadline, and host work with finite row, call, mutation, nesting and serialized byte budgets. Include parameter and source parsing, page fetches, large individual rows, nested calls and output conversion. Use named implementation constants, not a family of new settings. Document and exercise boundary values. Reject over-budget work rather than silently truncating exact results. Host limits and failed mutations mark the invocation failed outside the VM even if `pcall` catches an error. Cancellation must stop work, not just abandon a live writer.
- Use existing domain helpers with a shared transaction-aware execution context. Avoid re-entering the RPC layer, acquiring a second writer or queuing side effects before commit. Keep a single consistent DB snapshot per request. A fresh query sees preceding writes. An already opened iterator visits the initial matching IDs in order once; freeze that bounded ID selection before a script mutates fields used for sort/filter. Fetch rows from the same transaction. An iterator stopped early need not fetch the remaining bodies. Never keep a SQLite statement borrowed across an arbitrary callback.
- In read mode allow normal retrieval, including configured query embeddings, subject to the same remaining deadline. Do not pin a writer while waiting for a model. In mutation mode reject semantic/hybrid recall, text similarity and task context before any endpoint call, including nested views. Allow explicit keyword recall, similarity by an existing vector and standing context. A committed text change still schedules normal background embedding. Retrieval failure and degradation retain their ordinary meaning.
- Convert return data to bounded JSON before commit. Map nil at the top level to null, dense one-based arrays to arrays, string-keyed tables to objects and an empty unmarked table to an object. Preserve JSON array/null identity in round trips, including empty arrays via the bridge's array marker and explicit JSON null sentinel. Missing object fields are nil. Reject cycles, mixed keys, invalid UTF-8, nonfinite numbers and lossy integer input rather than silently corrupting values. No runtime objects can escape. On error identify phase, source line and visible call chain without logging source or records.

## Integration

Adapt existing memi operation implementations (`src/ops/records.rs`, `src/ops/read.rs`, `src/ops/graph.rs`, `src/retrieval.rs`, `src/retrieval/similar.rs`) and the `src/mcp.rs`/CLI registry. No code copied from the upstream knowledge layer; no new client or agent policy. Keep all test services, homes, sockets, and embedding endpoints isolated. Record deviations in the change ledger when implementing.
