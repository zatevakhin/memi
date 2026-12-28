# The file is the definition

## Write it, try it, save it, get it back

`total.lua`:

```lua
return {
    type = "view",
    name = "total",
    description = "Sum known expenses and count missing amounts",
    parameters = { since = { type = "date" } },

    run = function(args)
        local total, missing = 0, 0
        for row in memi.query({
            type = "expense",
            where = { { field = "day", op = "gte", value = args.since } },
        }) do
            local amount = row.fields.amount
            if amount == nil then
                missing = missing + 1
            else
                total = total + amount
            end
        end
        return { total = total, missing = missing }
    end,
}
```

```sh
memi lua eval --scope home --in total.lua --parameters '{"since":"2026-12-01"}'   # try it
memi saved add total.lua --scope home                                             # save it
memi query --scope home --view local.total --parameters '{"since":"2026-12-01"}'  # use it
memi saved show local.total --scope home > total.lua                              # get it back
memi saved add total.lua --scope home --expected-version 1                        # replace it after an edit
memi saved remove local.total --scope home --expected-version 2                   # remove it
```

An operation looks the same with `type = "operation"`, may call `memi.write` and `memi.link`, and runs with `memi write --operation local.NAME`, with `--dry-run` for a preview.

A view without Lua is one JSON file. JSON is always a view, so it needs no `type`. New since 0.3.0: its name has no prefix either.

```json
{"name":"follow-up","description":"Promises still open",
 "query":{"type":"commitment","where":[{"field":"status","op":"in","value":["open","waiting"]}]}}
```

A package lists its Lua files. Each becomes a view or operation of that package, here `costs.total` and `costs.adjust`:

```toml
name = "costs"
description = "Household expenses"
lua_files = ["total.lua", "adjust.lua"]
```

## Rules of the file

| Key | |
| --- | --- |
| `type` | `"view"` (reads) or `"operation"` (may write) |
| `name` | Without prefix. It becomes `local.NAME` in a scope and `PACKAGE.NAME` in a package, so one file works in both. `local.total` in the file is refused with that hint. |
| `description` | Required |
| `parameters` | Optional, the same typed parameters as in a JSON view |
| `run` | A function. It gets the checked parameters as its only argument. |

Any other key is refused by name, so that a typo such as `paramters` is not silently lost.

Examples in help and documentation use only syntax that ordinary Lua has too, such as `n = n + 1` rather than `n += 1`.

## Decisions

1. **To read the table, memi runs the outer part of the file once when it is added**, before any write transaction, in the usual sandbox with the usual limits, and never calls `run`. This replaces the old promise that saving runs nothing. While the outer part runs, every `memi.*` call fails with "use memi inside run". The names exist, so `local query = memi.query` at the top of a file works. On each use the outer part runs again in a fresh sandbox under the same rule, then `run` is called. The saved name, type, description and parameters count, not what the file would say on that later run.
2. **Store the text of the file as the source, and what it says about itself next to it**, in the present definition JSON. So the catalog, export, import and a memi without Lua work as before, and `show` can print the same bytes. Adding a Lua file needs a server with Lua switched on, because only that can read it. Showing, removing, importing and adding JSON do not.
3. **`memi lua eval` takes both plain scripts and these files.** A plain script keeps the global `args`. If the script returns a table whose `run` is a function, memi treats it as a file as above. No plain script can mean that, because a function is not a valid answer. A view runs without a write mode, an operation needs `--dry-run` or `--write`. If the outer part called `memi`, evaluation fails just as adding would.
4. **The CLI tells the two formats apart by content:** an object in braces is JSON, everything else is Lua. A Lua script cannot start with `{`. So standard input (`-`) works too. The tools take either `lua` (text) or `view` (an object with a schema), because an agent makes fewer mistakes with a described object than with JSON inside a string.
5. **`show` is a catalog read, printed as a file.** It writes the text and nothing else, like `export`. It works for package definitions too. A JSON view comes back as JSON that can be added again; its layout may differ. MCP agents get the same source from `memory_catalog`, so `memory_saved` has no third action.
6. **`version`, not `revision`.** Records and packages already say `version`, and `expected_version` asks for it. Change it in the results of `saved`, `query`, `write` and `catalog`, in change events and in the UI. Two things stay: the export format, because old exports must still import, and `definition_revision` on records, which means something else.
7. **Rows.** `limit` counts only the rows it lets through, also when more match. The default of 10,000 goes with a larger data budget, because records are bigger than one would think: on a real store of 1,458 records they average 2.2 KB, so today's 8 MiB would stop a script at about 3,800 rows, whatever the row limit says. The data budget is therefore 4 KiB for each allowed row, at least 8 MiB. One setting moves both. Records are still read one at a time and VM memory stays at 16 MiB. The existing deadline ends a run that takes too long.
8. **Answers.** 16 KiB is a normal summary and a small part of an agent's context. On the same store, 20 full records are 35 to 46 KB as JSON. Count the bytes of `value` as JSON, for the outermost program only. The limit is the same in the CLI, because agents use that too. A caller can ask for up to 1 MiB, as today. An operation with too long an answer commits nothing; `--dry-run` shows that beforehand. The UI always uses 1 MiB, since a person reads it there.
9. **Settings:** `[lua] max_rows` and `[lua] max_answer_bytes`. The second has the same name in the tools (`max_answer_bytes`) and CLI (`--max-answer-bytes`). Everything else stays a constant.
10. **`pcall`.** About 100 lines of unsafe C API code (`install_protected_calls` and `protected_call` in `src/lua.rs`) make sure that a script cannot catch a limit and go on. Yet a limit already marks the whole run as failed outside the VM, and the next interrupt raises it again. So first try Luau's own `pcall` and `xpcall` inside a small safe wrapper that asks the host after each call whether the run has failed, and that treats running out of memory as such a failure. The present tests decide, including error values keeping their type and identity. If one cannot pass, keep the unsafe code and write next to it which test needs it and why each block is sound.

## Limits and their errors

| Limit | Default | Change it with | The error says |
| --- | --- | --- | --- |
| Rows selected in one run | 10,000 | `[lua] max_rows` | Narrow the filter or give the query a `limit`; the setting's name |
| Size of the answer | 16 KiB | `max_answer_bytes`, `--max-answer-bytes`, `[lua] max_answer_bytes` | The real size, the limit, "return totals, fewer fields or fewer rows", how to ask for more and the maximum |
| Data read in one run | 4 KiB for each allowed row, at least 8 MiB | Follows `max_rows` | Select fewer rows |
| Source, VM memory, host calls, changes, nesting | As before | | Which limit, and its value |
| Time | As before | | The ordinary timeout error for all requests: `request deadline elapsed` |

## Integration

Adapt `src/lua.rs`, `src/ops/lua.rs`, `src/ops/view.rs`, `src/ops/query.rs`, `src/ops/catalog.rs`, `src/views.rs`, `src/package_file.rs`, `src/config.rs`, `src/cli.rs`, `src/mcp.rs` and the UI's view pages. No code copied from elsewhere. Definitions saved by unreleased builds of the two earlier changes need no migration. JSON views saved by 0.3.0 keep working without a change.
