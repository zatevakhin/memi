# Choose what a broad read includes

**Ordinary agent.** An admin has set `memi maintenance describe-scope diary --privacy private`.

```sh
memi --text query --scope '*' --order newest --limit 5
# 1 private scope and 1 confidential scope not searched.
# Use --privacy private or --privacy confidential only if the task needs them.
memi recall --scope diary "travel plans"     # just this scope
memi query --scope '*' --privacy private    # normal and private
```

**Private MCP profile.** Set `privacy = "private"` under `[mcp.profiles.notes]`. `memory_query` with `{"scopes":["*"]}` includes normal and private. Add `"privacy":"confidential"` for all levels or `"privacy":"normal"` for fewer. The next request is private again. Profile `scopes` remain a hard limit.

**Web page.** Open Privacy beside the theme choice. Check Show private for this tab, or click the omission notice to include what it lists. The button highlights while either box is checked. Selecting one scope affects only that selection.

## What you see

Defaults count as named; permissions alone do not. For multi-scope reads the default is request, then profile, then normal. No lasting CLI setting: `--privacy` affects one command. `memi maintenance describe-scope diary --privacy normal` clears the stored level.

This prevents accidents, not access. The boxes keep nobody out. Put authentication at the proxy. Content copied into an ordinary scope remains visible. Older versions through 0.5.0 ignore levels.

| Read | Rule |
| --- | --- |
| Recall, latest, query, similar, context, MCP prompts | Filter before ranking. No other change to start briefing selection or budget. |
| Scope lists, catalog, MCP resources | Allowed names and levels visible; details, counts and definitions only when included. Scope URIs name scopes. |
| Get, history, record URI, graph root by ID | Open that record, not its neighbours. Suppress excluded links, evidence, replacements and duplicates without placeholders. |
| Things, graph, suggestions | Filter before traversal and counts. Keep independently described things. |
| Views, Lua and nested reads | Outer selection and level can only narrow. |
| Stats, health, sources, checks, wait | Filter record counts and errors. Store size, server settings and worker health remain operational facts. |
| Events, Activity | Recheck levels during replay and delivery. Already delivered events cannot be recalled. |
| All UI pages, including Home, Map and entity pages | Send the tab level. Label higher-level records and scopes. A reload retains it; new and duplicated tabs start normal. |
| Writes, validation, maintenance | Existing permissions and effects. No widening from error details. |
| JSONL backup and restore | All levels unless explicitly filtered. Never inherit a profile or default scope as a selection. |
| OKF publication | One explicit scope. Above normal, require explicit `--privacy` at least that high. |

## Transferring knowledge

```sh
memi export --out backup.jsonl                  # all levels
memi export --privacy private --out subset.jsonl
memi import --privacy normal --in backup.jsonl
```

Complete means every allowed scope. Add `--include-forgotten` for forgotten records and `--include-vectors` for stored vectors. No event log or runtime caches. Restore into an empty store for a faithful copy. Import merges; `--on-conflict replace` is destructive for included IDs.

Transfers keep the existing literal scope syntax; no pattern expansion. A name alone selects that scope at any level. An explicit lower limit conflicts rather than silently exporting more or restoring less. Keep partial files private: text, history, metadata, locators, shared definitions and Lua can mention anything.

## Agreed exceptions

- DEV-5: Ctrl-C before follow completion leaves omission counts unknown. Resume from the last delivered cursor, or the start. Lowering a scope meanwhile can reveal skipped events beyond it.
- DEV-7: Web-only `exclude_scopes`, `get.scopes` and `query.pin` narrow results or identify restored choices. They never raise privacy or bypass policy.
- DEV-14: Web Graph `memories` and overview record `scope` reuse each response's filtered snapshot.

## Implementation boundaries

- Resolve levels in one snapshot after permission and binding checks. Store non-normal levels by scope ID as for `local_references`. No upstream knowledge-layer code copied or adapted.
- Plan before streaming: `src/ops/transfer.rs` currently emits the header before selecting scopes and includes global packages and curated things. Use the same selection for both transports. Verify new peer support before trusting filters.
- Stage the input inventory across batches, not just the first 1,000 rows. Keep bounded membership indexes, spill privately when needed and clean up on cancellation. In `src/ops/transfer/import.rs`, recheck owners before each commit. Guard deletions, evidence resets, binding expansion and global reindex or pruning. Fail on unsafe replacement.
- Missing levels cannot safely drive selective restore. Restore old files unfiltered in isolation first. A partial header identifies a selection; it cannot detect every truncated or edited file.
- One release. Estimate: 500-750 backend/CLI lines for reads, 650-1,000 more for transfers, 200-350 for the UI, excluding tests and docs. Selective restore is the largest uncertainty.
