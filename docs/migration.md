# Migrating to the seven-command interface

This release changes the control protocol to version 2 and replaces the CLI commands, JSON-RPC methods and MCP tools below. There are no aliases: an old name fails (CLI exit 1, with the replacement in the message) and an old method is unknown. This page is the only place that still spells the old names. Nothing here is a command for an old server: a protocol 1 client is refused at `hello` with `protocol_mismatch`, so upgrade the server and its clients together.

The everyday surface is seven commands, `context`, `recall`, `get`, `write`, `query`, `catalog` and `history`. `reader` profiles get six (no `write`). Everything else is administration or operations. See [Querying and views](query.md) for the new query model.

## CLI

| Old | New |
|---|---|
| `memi remember [TEXT]` | `memi write [TEXT]` |
| `memi update ID --text T` | `memi write --id ID [TEXT]` (`--expected-version N` guards against a lost update; `--unpin` stays) |
| `memi supersede ID --text T` | `memi write --supersede ID [TEXT]` |
| `memi list` | `memi query` (the result key `memories` is now `items`) |
| `memi scopes` | `memi catalog --scopes` |
| `memi package show`, `memi package list` | `memi catalog` with `--scope`, `--package`, `--type`, `--view` or `--search` |
| `memi package check` | `memi package check` (the result is under `check`) |
| `memi used` | `memi maintenance used` |
| `memi consolidate` | `memi maintenance consolidate` |
| `memi invalidate` | `memi maintenance invalidate` |
| `memi restore` | `memi maintenance restore` |
| `memi forget` | `memi maintenance forget` |
| `memi purge` | `memi maintenance purge` (still needs `--yes`) |
| `memi describe-scope` | `memi maintenance describe-scope` |

Unchanged: `context`, `recall`, `get`, `history`, `graph`, `link`, `entity`, `similar`, `stats`, `events`, `export`, `import`, `sources`, `embeddings`, `package apply|bind|unbind`, `exec` and the server and configuration commands. `memi exec` still runs independent commands, one per line. `memi write --in -` takes one JSON object or one atomic `writes` envelope, not a shell program, and is refused inside `exec`.

`memi write --id ID` patches the memory where it lives: an explicit `--scope` with it is refused (old `update` ignored it), as is `scope` in a JSON patch. A `--scope` given to `memi exec` still applies to the batch's creations. To move a memory, use `memi write --supersede ID --scope S`.

New: `memi view save --scope S --in FILE` and `memi view remove --scope S local.NAME --expected-version N` manage local views; `memi query` gains `--type`, `--validation`, `--where`, `--order-by`, `--view`, `--parameters` and `--in`.

Dropped without replacement: the default value of `--order` (omit it for newest first) and the incremental vocabulary edit commands; edit the package definition and `memi package apply` it again.

## JSON selectors and fields

- `query` results: `memories` is `items`; rows add `version`, `scope` and `validation`; `view` carries `name`, `revision` and `columns`. `get`, `entity show` and the other readers keep `memories`.
- `query` cursors are a new opaque format; a cursor from the old `list` is refused with `invalid_argument` (restart paging).
- `write` results add `result` (`created`, `updated`, `formalized`, `superseded`, `reused` or `unchanged`) and, for a replacement, `previous`. A `writes` item holds a creation only; a `writes`, `id` or `supersede` inside an item is refused.
- `catalog` replaces `package show` (`memory_types` is `types`; `entities`, `relations` and `kinds` stay) and `package list` (package entries gain `views`). With `check`, `package check` previews a binding.
- A new event, `view.changed`, carries only the scope, name, revision and action.
- `write --wait` on a `writes` batch waits for every item; the recovery `ids` of a timeout or embedding failure list every committed ID.

## Control protocol (version 2)

| Removed method | Use |
|---|---|
| `remember`, `update`, `supersede` | `write` |
| `list` | `query` |
| `scopes` | `catalog` with `section: "scopes"` |
| `package.show`, `package.list`, `package.check` | `catalog` (with `check: true` for a check) |
| `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge` | `maintenance.used`, `maintenance.consolidate`, `maintenance.invalidate`, `maintenance.restore`, `maintenance.forget`, `maintenance.purge` |
| `scope.describe` | `maintenance.describe_scope` |

Added: `write`, `query`, `catalog`, `view.save`, `view.remove`. `package.apply`, `package.bind` and `package.unbind` are unchanged. The test fault `crash_after_commit:remember` is now `crash_after_commit:write`.

The embedded UI reads memories with `POST /ui/api/query` and scopes with `POST /ui/api/catalog` (`section: "scopes"`); `/ui/api/list` and `/ui/api/scopes` are gone.

## MCP tools and profiles

| Removed tool | Use |
|---|---|
| `memory_remember`, `memory_update`, `memory_supersede` | `memory_write` (no target, `id` or `supersede`) |
| `memory_list` | `memory_query` |
| `memory_scopes` | `memory_catalog` with `section: "scopes"` |

`memory_catalog` also covers `check`. New admin tool: `memory_view` (`save`, `remove`). `memory_package` keeps its actions and is annotated destructive. The `agent` toolset is exactly `memory_context`, `memory_recall`, `memory_get`, `memory_write`, `memory_query`, `memory_catalog` and `memory_history`; `memory_used`, `memory_consolidate`, `memory_invalidate`, `memory_restore`, `memory_forget`, `memory_purge`, `memory_describe_scope`, `memory_link`, `memory_stats`, `memory_similar`, `memory_events`, `memory_wait` and the rest are admin only. The built-in `reader` profile is the first six (no `memory_write`); `contributor` is `reader` plus `memory_write`. The `consolidate` and `capture` prompts are offered only to a profile that has `memory_consolidate` or `memory_write`.

A custom profile that lists a retired tool in its `toolset` now fails configuration with a message naming the replacement. Replace the entry; a profile is never widened to compensate. A tool a profile lists that was never a tool is still ignored as before.
