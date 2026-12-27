# Save the program, not the result

## From a one-off read to a shared question

With the `expense` example in `add-luau-runtime/design.md`, try the source, then save it as `local.total` in one existing scope:

```sh
memi lua eval --scope home --in total.lua
memi view save --scope home --in total.json
memi catalog --scope home --view local.total
memi query --scope home --view local.total
```

The local input `total.json`, next to the script:

```json
{"name":"local.total","description":"Sum known expenses and count missing amounts","lua_file":"total.lua"}
```

`memory_view` accepts the same definition with inline `lua` instead of `lua_file`. There is no temporary script store or promotion API. Saving submits the exact source to publish. Removing the files does not remove the view. A reader uses `memory_query` with `{"scopes":["home"],"view":"local.total"}` and gets `value` instead of `items`. The result is computed anew, not cached. Definition detail includes source, never an editor in the UI.

## From a one-off patch to an operation

A local operation is saved with `memi operation save --scope home --in adjust.json`. Use the same `adjust.lua` as in the runtime example:

```json
{
  "name":"local.adjust",
  "description":"Correct the amount of an expense at a known version",
  "parameters":{"id":{"type":"string"},"version":{"type":"integer"},"amount":{"type":"number"}},
  "lua_file":"adjust.lua"
}
```

```sh
memi write --scope home --operation local.adjust --parameters '{"id":"<id>","version":2,"amount":42}' --dry-run
```

Omit `--dry-run` to invoke the named write for real. This differs deliberately from ad hoc evaluation: `write` is already explicit mutation intent. The same request through `memory_write` uses `scope`, `operation`, `parameters` and `dry_run`. Preview and commit use the same guards. Conflicts abort rather than overwrite. Parameters are ordinary typed view parameters, not string interpolation. An application wanting an exact target checks the record type as well as its version before writing.

## Reuse in a package

Package definitions use ordinary JSON, YAML or TOML. `views` is still the read namespace. `operations` is the mutation namespace. A regular query definition is not a script and never becomes executable by accident. Example package fragment, assuming `expense` is already bound:

```toml
[views.total]
description = "Sum known expenses and count missing amounts"
lua_file = "total.lua"

[views.has-gaps]
description = "Any missing amounts?"
lua = 'return memi.view("costs.total", {}).missing > 0'

[operations.adjust]
description = "Correct an amount"
lua_file = "adjust.lua"
[operations.adjust.parameters]
id = { type = "string" }
version = { type = "integer" }
amount = { type = "number" }
```

Here the package name is `costs`. A call to `costs.has-gaps` shares the current snapshot and budget with `costs.total`. A nested program gets only its arguments and a read-only environment. Declarative views already have row semantics and return iterators to Luau; computed views may return anything representable as JSON. Publish a description explaining the output. No automatic paging of arbitrary computed results.

## Design choices

1. **One storage format.** Normalize local and package definitions to JSON containing exactly one `query` or `lua` body for a view, only `lua` for an operation. Resolve `lua_file` on the CLI before sending. Keep the existing plain-view encoding. Store operations with a discriminator in the existing definition JSON slots (`src/store/schema.sql:105`); reserve one name per scope or package across both categories. Filter by discriminator before query or execution. No new table, schema bump or namespace tied to a user's data. Keep saved-operation revisions and package revisions, not a second version archive.
2. **Execution is optional; preservation isn't.** Validate shape without Luau. If execution is enabled, syntax check authored definitions before publishing, never run them then. Opening, inspecting and transferring a store must not require loading a VM. Reject invalid source upon execution if not checked earlier. A build lacking Luau preserves source and marks definitions unavailable, never converts them to data queries. The feature-off contract applies to the new release, not older binaries unaware of these definitions.
3. **Caller authority.** Use current configured toolsets and scope rules, not user or agent attributes. `memory_view` and `memory_operation` manage local definitions, `memory_package` manages packages. Publishing is distinct from ad hoc execution and consumption. Readers can use saved queries and writable sessions can run named operations subject to the same host permissions as direct calls. For example, a caller without link permission cannot indirectly create links. No operation runs via `query`, a nested call, catalog listing, import, startup or the UI. Discoverability is not a grant. Review executable package source before enabling it in a trusted deployment.
4. **No dependency manager.** Resolve by name in the invocation snapshot. Track active definitions by owner scope/package and name, not merely parameter values. Intersect each edge's allowed scopes with its parent's. No local wildcard lookup. Reject recursion, even with changing arguments. Repeated sequential calls are fine. Missing dependencies fail where used with a visible call chain; never include inaccessible details. An inner view sees preceding writes but cannot write. Mutation-mode retrieval restrictions persist across the entire chain.
5. **Explicit result boundary.** Use `value` for computed JSON; include definition name, revision, effective scopes and diagnostics even for null. A named operation includes the same `committed` and `changes` as ad hoc mutation. No generic result paging or invented record IDs. The UI displays inert JSON for computed values and keeps normal record tables for ordinary views.

## Integration

Adapt `src/ops/view.rs`, `src/ops/catalog.rs`, `src/ops/query.rs`, `src/ops/records.rs`, `src/ops/transfer.rs`, `src/vocab.rs` and the existing UI. No code copied or adapted from an upstream knowledge layer. Change 1 owns execution, limits, transactions and data conversion; this change adds only definition management, invocation and consumers. Keep test packages fictional and self-contained.
