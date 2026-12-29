# Lua

memi embeds [Luau](https://luau.org/), a language based on Lua 5.1. Ordinary Lua syntax works for the examples here, but this is not a system Lua interpreter: there is no file or process I/O, module loading, dynamic code loading or access to the environment. The sandbox exposes safe computation and the bindings below. See [language compatibility](https://luau.org/compatibility/) for other differences.

## Enable execution

Build with `cargo build --features lua` or use the Docker image, which includes Lua. Default Cargo builds omit it. In either case execution starts off. To enable it in a capable server, set this in `config.toml` and restart:

<!-- tested: lua-opt-in -->
```toml
[lua]
enabled = true
```

`memi server status` reports `lua.compiled` and `lua.enabled` separately. Use Lua only on a trusted deployment: callers use their existing permissions and MCP listeners expose their configured profiles. When execution is unavailable, ad hoc evaluation, adding Lua and invoking it return `lua_unavailable`; inspection, export, import, removal and declarative views still work. The web UI inspects programs and explicitly runs available computed views; it cannot run operations or evaluate source.

## Try a script

<!-- tested: lua-expression -->
```sh
printf 'return args.n * 2' | memi lua eval --scope demo --in - --parameters '{"n":21}'
```

This returns `{"ok":true,"value":42}`. `--in FILE` reads a local file; `--in -` reads stdin. The CLI sends source, not a path or bytecode. A plain script gets `--parameters` as the global `args` object, defaulting to `{}`. Source and parameters are not saved or logged. Each request runs in a fresh sandbox. Default evaluation is read-only and passive: it takes one snapshot and does not record usage. Scope patterns select only scopes the caller may read.

For mutations, supply one literal `--scope` and either `--dry-run` or `--write`. Both require write permission. A preview stages real changes, lets reads see them, then rolls everything back. `committed: false` and `changes` describe actions, IDs, changed fields and validation issues alongside `value`. No rows, history, links, idempotency keys, events or queued jobs remain; proposed IDs are not durable. `--write` reruns against current state and commits atomically. Use `expected_version` to detect intervening edits and normal idempotency keys for creations. Do not retry an unknown commit outcome blindly.

## Save a program

A file returns a table with `type` (`view` or `operation`), an unprefixed `name`, `description`, optional typed `parameters` and a `run` function. Other keys are rejected by name. `run` receives the checked parameters as its only argument. A view is read-only; an operation may write. Try that same file with `memi lua eval --in FILE`; an operation file requires a write mode.

<!-- tested: saved-programs-publish -->
```sh
memi write --scope demo --kind note 'An existing note'

cat > note-count.lua <<'LUA'
return {
    type = 'view', name = 'note-count', description = 'Count notes in this scope',
    run = function()
        local count = 0
        for _ in memi.query({kind = 'note'}) do
            count = count + 1
        end
        return count
    end,
}
LUA
memi lua eval --scope demo --in note-count.lua
memi saved add note-count.lua --scope demo
memi saved show local.note-count --scope demo > retrieved.lua
cmp note-count.lua retrieved.lua

cat > add-note.lua <<'LUA'
return {
    type = 'operation', name = 'add-note', description = 'Add one note',
    parameters = {text = {type = 'string'}},
    run = function(args)
        local result = memi.write({kind = 'note', text = args.text})
        return result.created
    end,
}
LUA
memi saved add add-note.lua --scope demo
rm note-count.lua retrieved.lua add-note.lua
```

Adding runs only the outer part of the file, outside any write transaction, to read its table. It rejects outer `memi.*` calls before they can access the store. Local helpers and aliases such as `local query = memi.query` work. On invocation the outer part runs again in a fresh sandbox under the same restriction, then `run` executes with the saved definition's parameters. Ad hoc evaluation cannot identify a definition until its outer code returns, so outer calls may read data before rejection; any staged mutations roll back.

Catalog detail (`--view NAME` or `--operation NAME`) exposes source, parameters, availability and version. `saved show` returns exact Lua source. Supply the current `--expected-version` to replace or remove a local definition. If it changed, review the new version rather than overwriting it.

<!-- tested: saved-programs-query -->
```sh
memi query --scope demo --view local.note-count
```

<!-- tested: saved-programs-preview -->
```sh
memi write --scope demo --operation local.add-note --parameters '{"text":"Another note"}' --dry-run
```

A computed view returns JSON `value`, `view` (name and version), `searched_scopes` and `warnings`, not rows or a cursor. Omit `--dry-run` to commit a named operation. Do not mix it with ordinary record targets or fields. The result includes `operation`, `version`, `value`, `changes` and `committed`. Named calls use the caller's permissions, not the author's; neither publishing nor ad hoc evaluation permission is required.

A package lists Lua files with `lua_files = ["note-count.lua", "add-note.lua"]` in TOML (or the equivalent array in JSON or YAML). Paths are relative to the package file and must not escape its directory. Only the CLI reads these files. Each program becomes `PACKAGE.NAME`; names are distinct across views and operations. `views` holds declarative views only, and authors do not write an `operations` section. Apply reads the tables without invoking `run`. Binding, import, startup and discovery execute no code.

## Bindings and limits

| Binding | Operation |
| --- | --- |
| `memi.get(id)`, `memi.history(id)` | One visible record or its ordinary history response |
| `memi.query(filters)` | Iterator over exact matches; accepts `limit` but not `cursor` or `view` |
| `memi.view(name, parameters)` | Iterator for a declarative view, JSON value for a computed view |
| `memi.recall(request)`, `memi.context(request)`, `memi.similar(request)` | Ordinary ranked results, briefing or similarity response, including [degradation and re-embedding](retrieval.md#degradation-and-re-embedding) from the configured provider |
| `memi.graph(request)`, `memi.catalog(request)`, `memi.stats(request)` | Ordinary responses limited to visible data |
| `memi.write(request)`, `memi.link(request)` | Ordinary record write or link addition, only in mutation mode |

Bindings use existing request fields and permissions. Iterators freeze their selected IDs on open; a new query in a mutation sees earlier edits. The default total is 10,000 selected rows, including rows not visited after a `break`. `memi.query({limit = 10})` selects and charges only the first ten matches in query order. Valid limits run from 1 to `[lua] max_rows`. The host data budget is 4 KiB per allowed row, at least 8 MiB. Narrow the filter or use a smaller query limit to read less data.

Only the outermost `value` counts against the answer limit: 131,072 JSON bytes by default (`[lua] max_answer_bytes`). Return totals, fewer fields or fewer rows, or request up to 1,048,576 bytes with `--max-answer-bytes` (`max_answer_bytes` on the wire). The UI requests that maximum for computed views. Oversized answers are rejected, not truncated, and previews and commits both roll back.

Other bounds include 64 KiB of source, 16 MiB of VM memory, 1,024 host calls, 128 mutation items (including each batched item and link), 1 MiB of parameter JSON, 16 nested computed views and the request deadline. Nested views are read-only, narrow the parent scopes and share the snapshot and budgets, including tentative writes. Cycles are rejected. Lua cannot invoke a saved operation from Lua.

Inside a mutation, recall must be explicitly keyword-only, context must have no query, and similarity must use a stored ID. No model request is made inside a mutation. A failed mutation, fatal limit or invalid return rolls back the invocation even if the script attempts to catch the failure.

An uncaught `error("stop")` or `assert(false, "record changed")` returns `lua_error` with bounded text to the caller. For other raised values, the error names the type instead. Syntax errors include a short compiler hint when it can be shown without quoting source. Nested failures include the view call chain. Error text is not logged or added to events.

## Control and MCP

On the socket and `/api`, call `lua.eval` with `lua`, `scopes`, and optional `parameters` and `max_answer_bytes`. `lua.write` takes exactly one literal scope and also accepts `dry_run: true` to preview; omitting it commits. `saved.add` takes a literal `scope`, optional `expected_version` and either `lua` text or a declarative `view` object; `saved.remove` takes `scope`, `name` and `expected_version`. Use `catalog` for detail and `query` or `write` to invoke a name. The package apply request takes `lua` as a list of source texts, not paths.

MCP uses `memory_lua_eval`, `memory_lua_write`, `memory_saved` (`action: "add"` or `"remove"`), `memory_package`, `memory_catalog`, `memory_query` and `memory_write`. Publishing and ad hoc evaluation require their own tools, which are not part of the normal agent toolset. Each binding requires the corresponding data tool. For example, `memory_lua_eval` alone allows computation but not queries; include `memory_query` for `memi.query` and `memi.view`. Read-only callers cannot preview mutations. Tools and inputs that need Lua are hidden when execution is unavailable.
