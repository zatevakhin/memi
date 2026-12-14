# One discovery call, then one action

## A fresh agent's workflow

1. `memory_catalog` with `{"scope":"personal","search":"commitment"}` returns a short description of the type and relevant named views, fields, accepted values and required parameters. The catalog is authoritative for what's active; no package is loaded into the prompt wholesale.
2. `memory_write` with `{"scope":"personal","type":"commitment","text":"Review the proposal","fields":{"responsible":"person:me","beneficiary":"person:alex","due":"2027-01-08"}}` creates a record. The response includes `memory.id` and `memory.version`.
3. Another agent calls `memory_query` with `{"view":"commitments.by-person","scopes":["personal"],"parameters":{"person":"person:alex"}}`. Each row includes ID and version. No follow-up `get` is needed just to patch.
4. `memory_write` with `{"id":"<returned-id>","expected_version":1,"fields":{"status":"done"}}` removes it from the view without erasing its history. A competing edit gets the current version and fields, not a silent overwrite.

The CLI equivalents are `memi catalog --scope personal --search commitment`, `memi write --in -`, `memi query --scope personal --view commitments.by-person --parameters '{"person":"person:alex"}'` and `memi write --id <id> --expected-version 1 --fields '{"status":"done"}'`. These examples describe the new release, not commands for an old server.

## One data-only query shape

This fragment completes the `commitments` example from change 1. No embedded interpolation or arbitrary expressions:

```json
{
  "views": {
    "by-person": {
      "description": "Open promises to this person or agent, earliest due first",
      "parameters": {"person":{"type":"entity","accepts":["person","agent","org"]}},
      "query": {
        "type":"commitment",
        "where":[
          {"field":"beneficiary","op":"eq","value":{"param":"person"}},
          {"field":"status","op":"in","value":["open","waiting"]}
        ],
        "order_by":{"field":"due","direction":"asc"}
      }
    }
  }
}
```

A direct `memory_query` uses the query object itself with literal typed values instead of parameter objects. `scopes`, `limit` and `cursor` are request options. A view is a named query, not cached results or an authority boundary. Return full flat rows, not projected copies that lose ID/version. A small optional `columns` array of declared field names is display metadata only. Parameters cannot become field names, operators or scope patterns. Keep comparisons local to one type; defer joins, relative-date expressions and more sophisticated query ideas. Use a typed cutoff parameter for deadlines.

Package views are shared with definitions and limited to bindings. Local views are store data named `local.<name>`, owned by one existing literal scope, reusable by its authorized readers and writable only through explicit view management. Local does not mean private per person. Do not put an individual's concrete parameters in a shareable package. Refuse collisions between owner namespaces and use an explicit expected revision for changing a saved view. Validate views against the active type contract, not executable scripts. A view narrowing cannot broaden access. Compile fixed operators to parameterized database reads; apply filters before stable pagination. Bind cursors to effective policy, scope set, sort, view revision, definition revision and parameters, not to the result count.

Implementation notes (ledger DEV-1 to DEV-6): view names, package and local, are a lowercase letter followed by lowercase letters, digits, `_` or `-`, at most 64, so `by-person` and `follow-up` are valid; package, type, kind and field names keep the change-1 slug rule. `local.` is syntax: the `saved_views` row and the export record keep the short name next to the owning scope, while results, events and the CLI/MCP surfaces show `local.NAME`. Saving or removing an existing local view always takes its current `expected_version` (`memi view remove --expected-version N`). A cursor is opaque: a digest of the binding above plus the page position; old list cursors are refused. `writes` batches hold creations only; `id` and `supersede` are single-write targets. `result: unchanged` is reported for a patch that supplies no change; other no-op writes keep their existing `reused` reporting.

Release notes (ledger DEV-9, DEV-10): memi ships no shell completions, so there are none to refresh; adding a generator is not part of this change. Integration renames only what the map spells mechanically; the memory-events scenario built on change 1's removed `vocab add-type` and `vocabulary.changed` stays for a later delta, and wording inside requirements this change modifies is replaced when it is archived.

## Breaking operation map

This map governs the whole current contract, including old scenarios referring to operation names in other capabilities. Carry mechanical renames into the canonical examples at integration, not the immutable change archive. Keep semantics unless a delta explicitly changes them. There is one public spelling, no translation server.

| Old purpose | New CLI | New MCP |
|---|---|---|
| remember | `write [TEXT]` | `memory_write` with no target |
| update | `write --id ID` | `memory_write` with `id` |
| supersede | `write --supersede ID` | `memory_write` with `supersede` |
| list | `query` | `memory_query` |
| scopes, vocab list/show/check | `catalog --scopes`, `catalog`, `package check` | `memory_catalog` with `section:"scopes"`, selectors or `check:true` |
| vocab modifications | `package apply`, `package bind`, `package unbind` | admin `memory_package` with action; edit a definition then reapply instead of incremental add commands |
| saved view definitions | `view save`, `view remove` | admin `memory_view` with action; read via catalog, execute via query |
| used, consolidate, invalidate, restore, forget, purge, describe-scope | `maintenance <old-command>` | corresponding existing admin-only tool, e.g. `memory_used`, `memory_purge` |
| graph, link, entity, similar, stats and operational commands | existing CLI names outside the primary group | existing admin-only tools where applicable |

`context`, `recall`, `get` and `history` keep their names. Control methods use `write`, `query`, `catalog`, `package.*`, `view.*`, `maintenance.*`; the admin tools for maintenance preserve their individual hints and confirmation rules. `memi exec` still runs independent commands. `memi write --in -` takes one JSON object or one atomic envelope, not a shell program. CLI text mode is a rendering, not the stored `text` property. No widening of `reader` or an existing restricted profile to work around an old tool list. Reject obsolete profile entries with a replacement hint. The new core tool list is stable regardless of installed packages.

## Release and review

Keep default query scopes consistent with the old list operation; `recall` and `context` retain broader unconfigured discovery. Package views run within caller-selected scopes and bindings, not the entirety of a package by default. Authorizations and visibility apply before query, discovery, validation diagnostics and cursor creation. Local views are not a new auth system. A reader never reinforces results. Update the served skill, CLI help, completions, README, protocol examples, JSON selectors, configuration docs, UI callers and fixtures together. Old command examples stay only in the migration map and historical material. Do not provide aliases. No new upstream code is carried over; adapt `src/cli.rs`, `src/protocol.rs`, `src/mcp.rs`, `src/ops/read.rs` and the existing operation catalog.
