# Deviations

## DEV-1: View names may contain `-`
- Ref: design.md "One data-only query shape" (`commitments.by-person`); change 1 `slug()` for view names
- Planned: package view names follow the change-1 slug rule (lowercase letters, digits, `_`).
- Implemented: view names (package and `local.NAME`) are a lowercase letter followed by lowercase letters, digits, `_` or `-`, at most 64 (`views::name`). Package, type, kind and field names keep the slug rule.
- Why: the design's own example view is `by-person`; the old rule would reject it.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: the design names `by-person` and the spec `local.follow-up`, so the hyphen is required by them. Recorded in design.md (implementation notes). Package, type, kind and field names keep the slug rule.

## DEV-2: Saved views are stored under their short name
- Ref: knowledge-query "Local views need no package fork"; schema 4 `saved_views`
- Planned: local views are named `local.<name>`.
- Implemented: the `local.` owner prefix is syntax, not stored. The `saved_views.name` column and the export record `name` keep the short `NAME` (the change-1 export shape is unchanged and import accepts it). Results, `view.changed` events and the CLI/MCP surfaces show `local.NAME`.
- Why: the scope column already names the owner, and change 1 fixed the export format.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: no requirement fixes the storage or export spelling; every name a caller sees (results, events, catalog, CLI/MCP) is `local.NAME`, and the change-1 export shape stays importable. Recorded in design.md.

## DEV-3: `unchanged` is returned only for an empty patch
- Ref: memory-cli "Shared write outcomes support recovery"
- Planned: `result` distinguishes created, updated, formalized, superseded, reused and unchanged.
- Implemented: `unchanged` is returned when `write --id` supplies no change at all (no version bump, no history); every other no-op write keeps its existing reporting (`reused` for duplicates and idempotent retries).
- Why: the engine has no other no-change path; a real change always bumps the version.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: the spec lists the values `result` can take, not that every no-op is `unchanged`; `reused` for retries and duplicates is what "Lost reply and a harmless replay" requires. Recorded in design.md.

## DEV-4: `writes` batches hold creations only
- Ref: memory-cli "A write distinguishes intent by its target"
- Planned: `--in` supplies the whole request, including `writes`.
- Implemented: `writes` items are creations (as `remember` batches were); `id`/`supersede` are not allowed inside items and are refused together with `writes`.
- Why: keeps the atomic batch semantics unchanged; a patch inside a batch was not requested.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: the requirement asks that `--in` carry `writes` for an atomic batch; nothing asks for patches inside a batch, and targets mixed with `writes` are refused before commit. Recorded in design.md. Fixed in task 2.1 (review finding): an item that contains `writes`, `id` or `supersede` is refused with `invalid_argument` and its index before anything is written. Review of 2.1: the refusal only worked over the protocol and MCP; `memi write --in` re-serialized the parsed request and dropped those keys, so a nested batch was written with them ignored (the CLI test wrote every case to one file and missed it). Fixed: the keys are forwarded and refused (`query --in` with `scope` had the same defect and is fixed the same way); the test now uses one file per case.

## DEV-5: `memi view remove` needs `--expected-version`
- Ref: knowledge-query "Local views need no package fork" (CLI example without it)
- Planned: the example `memi view remove --scope S local.NAME`; the same requirement says removal requires the current `expected_version`.
- Implemented: `--expected-version N` is a required flag of `view remove`.
- Why: the requirement text wins over the abbreviated example.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: the requirement requires the current `expected_version` to change or remove; the CLI example is abbreviated. Recorded in design.md.

## DEV-6: Query cursors are a new opaque format
- Ref: knowledge-query "Typed order is stable across pages"
- Planned: cursors bound to policy, scope set, sort, view and definition revision and parameters.
- Implemented: `<16 hex of a SHA-256 over the request, searched scopes, policy, view revision, bound query and type revision>.<JSON position>`. Position is `[created-or-used time, id]` for ordinary orders and `[0|1, value, id]` for typed `order_by` (1 = missing value). Clients must treat it as opaque; old `time|id` cursors are refused with `invalid_argument`.
- Why: one scheme for ordinary and typed ordering.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: the spec requires binding and rejection, not a format; the digest covers the request, searched scopes, policy, view revision, bound query and type revision. Old cursors are refused with `invalid_argument` (a breaking change for clients holding a list cursor across the upgrade, listed below). Recorded in design.md.

## DEV-7: UI read routes switch in this change (orchestrator decision)
- Ref: change 3 proposal "Ship the minimum HTTP and existing-client route switch with change 2"; task 3.2
- Planned: task 3.2 ports existing UI reads.
- Implemented (to do in task 3.2): `/api/list` -> `POST /api/query` and `/api/scopes` -> `POST /api/catalog` (section scopes) in `src/ui*.rs` and the web callers (Memories list, scope picker), with the allowlist updated; no new UI features.
- Why: orchestrator instruction.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: matches the proposal's Impact ("Update the embedded UI's current read bindings at cutover") and task 3.2 ("Port existing UI reads to query/catalog"); no spec or design change needed. The route switch itself is still to do in task 3.2; the three failing `tests/ui_api.rs` tests track it.

## DEV-8: A global `--scope` is ignored by `write --id`
- Ref: memory-cli "A write distinguishes intent by its target", "Never guess intent"
- Planned: ambiguous forms fail before committing; a patch never changes the scope.
- Implemented: the CLI builds a patch without a scope, so an explicit global `--scope S` given to `memi write --id ID` is ignored (the patch applies to the memory where it lives); a JSON `scope` in a patch request is refused with `invalid_argument` (tested). Refusing the flag would also break `memi exec --scope S` batches that mix creations and patches, because `exec` copies its own `--scope` onto every line.
- Why: no way to tell an inherited scope from an explicit one on a batch line without a new knob.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: ignoring the flag is guessing intent (the caller may mean "move it" or "only if it is in S"), and the JSON form already refuses `scope` on a patch, so "Flags and JSON agree" also asks for refusal. Fixed in code: an explicit `--scope` with `write --id` (flags or a `--in` patch) is refused with `invalid_argument` before anything is sent; `exec` marks a scope it copies onto a line as inherited (internal, not a flag), and an inherited scope still applies to creations only. Tested in `tests/cli.rs` (ambiguous writes, and an `exec --scope` batch mixing a creation and a patch). Listed in docs/migration.md.

## DEV-9: There are no shell completions to update
- Ref: memory-cli "The breaking release teaches the new surface" and "Upgrade is explicit across interfaces" (completions); design "Release and review"; task 3.2
- Planned: refresh completions with help, README and the other consumers.
- Implemented: nothing; memi has no completions command, no `clap_complete` dependency and no packaged completion files (Nix module, contrib), so there is nothing that could still offer the old names.
- Why: adding a completions generator would be a new feature this change does not request.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: the requirement is to update completions that exist; none do, so no stale completion can teach a retired name. Recorded in design.md. (The pre-existing main spec memory-cli still names `completions` among the CLI-only commands; that gap predates this change.)

## DEV-10: Non-mechanical stale examples are left in the current specs
- Ref: design "Breaking operation map" ("Carry mechanical renames ... Keep semantics"); task 3.2
- Planned: apply the operation map to all remaining current spec examples.
- Implemented: every command and tool spelling in the map was renamed outside requirements this change replaces. Left as is: memory-events "Vocabulary and entity events" (`memi vocab add-type`, `vocabulary.changed` with `add_type`), which describes an incremental command and an event name that change 1 removed and has no mechanical counterpart; and the `memory_vocab`/`memory_vocab_admin` wording inside memory-mcp requirements this change MODIFIES, which archiving replaces wholesale.
- Why: rewriting the events scenario changes its semantics (change 1's `package.changed`), which the design reserves for deltas.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: the design limits integration edits to mechanical renames; the remaining events scenario is change-1 drift to fix with a delta in a later change. Recorded in design.md.

## Breaking changes (running list for the PR body and migration table)

### CLI
- `remember`, `update`, `supersede` -> `write [TEXT]`, `write --id ID`, `write --supersede ID` (`update --text T` is now the positional TEXT; `--unpin` stays).
- `list` -> `query`; output key `memories` -> `items`; `--order` has no default flag value (omit for newest); new `--type`, `--validation`, `--where`, `--order-by`, `--view`, `--parameters`, `--in`.
- `scopes` -> `catalog --scopes [--prefix P] [--all]`.
- `package show`, `package list` -> `catalog [--scope S] [--package P] [--type T] [--view V] [--search TEXT]`; `package check` keeps its name and now runs `catalog` with `check:true` (result under `.check`).
- `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge`, `describe-scope` -> `maintenance <command>`.
- New: `view save`, `view remove`.
- `write --id` refuses an explicit `--scope` (old `update` ignored it); a scope inherited from `exec --scope` applies to creations only (DEV-8).
- Retired names fail with exit 1 as unknown subcommands (no aliases). The error names the replacement (`details.replacement`); `memi --help` lists the seven primary commands apart from the rest.

### Control protocol (version 2; protocol 1 peers are refused at hello with `protocol_mismatch`)
- Methods removed: `remember`, `update`, `supersede`, `list`, `scopes`, `package.show`, `package.list`, `package.check`, `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge`, `scope.describe`.
- Methods added: `write`, `query`, `catalog`, `view.save`, `view.remove`, `maintenance.used`, `maintenance.consolidate`, `maintenance.invalidate`, `maintenance.restore`, `maintenance.forget`, `maintenance.purge`, `maintenance.describe_scope`. `package.apply|bind|unbind` are unchanged.
- Fault hook `crash_after_commit:remember` -> `crash_after_commit:write`.
- `query` cursors are a new opaque format; a `list` cursor from before the upgrade is refused with `invalid_argument` (restart paging).

### MCP
- Tools removed: `memory_remember`, `memory_update`, `memory_supersede`, `memory_list`, `memory_scopes`.
- Tools added: `memory_write`, `memory_query`, `memory_view` (admin). `memory_catalog` now also covers scopes and `check`; `memory_package` keeps its actions and is now annotated `destructiveHint: true` (apply replaces a definition, unbind drops a binding), like `memory_view`.
- `agent` toolset is exactly `memory_context`, `memory_recall`, `memory_get`, `memory_write`, `memory_query`, `memory_catalog`, `memory_history`. `memory_used`, `memory_consolidate`, `memory_invalidate`, `memory_restore`, `memory_forget`, `memory_purge`, `memory_describe_scope`, `memory_link`, `memory_stats`, `memory_similar`, `memory_events`, `memory_wait` and the rest are admin only.
- Built-in `reader`: `memory_context`, `memory_recall`, `memory_get`, `memory_query`, `memory_catalog`, `memory_history`. `contributor`: reader plus `memory_write`.

- `consolidate` and `capture` prompts are listed and served only to a session whose profile has `memory_consolidate` / `memory_write`; `write --wait` waits for and reports every item of a `writes` batch (recovery `ids` carries all of them).
- A custom profile that lists a retired tool (`memory_remember`, `memory_update`, `memory_supersede`, `memory_list`, `memory_scopes`) fails configuration with `invalid_config` naming the replacement; the profile is not widened.
- `write`: an item of `writes` containing `writes`, `id` or `supersede` is refused with `invalid_argument` (index in `details`).

### Embedded UI HTTP routes
- `POST /api/list` -> `POST /api/query` (result key `items`); `POST /api/scopes` -> `POST /api/catalog` with `section: "scopes"`. The old routes answer `method_not_found` (DEV-7).

### Output fields
- `query`: `memories` -> `items`; adds `view` (`name`, `revision`, `columns`); items carry `id`, `version`, `scope`, `validation`.
- `write`: adds `result` (`created|updated|formalized|superseded|reused|unchanged`) and, for `supersede`, `previous`; `update` and `supersede` results no longer have their own shapes.
- `catalog` replaces `package.show` (`memory_types` -> `types`, `entities`, `relations`, `kinds` stay) and `package.list` (`packages` entries gain `views`).
- Events: new `view.changed` (content-free: scope, name, revision, action).
