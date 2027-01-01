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
| Recall, latest, query, similar, context, MCP prompts | Filter candidates before every cut. Keep the start briefing rules and budget. |
| Scope lists, catalog, MCP resources | Allowed names and levels visible; details, counts and definitions only when included. Scope URIs name scopes. |
| Get, history, record URI, graph root by ID | Filter neighbours without placeholders. Direct get gives no omission notice. |
| Things, graph, suggestions | Filter before traversal and counts. Keep independently described things. |
| Views, Lua and nested reads | Outer selection and level can only narrow. |
| Stats, health, sources, checks, wait | Filter record counts and errors. Store size, server settings and worker health remain operational facts. |
| Events, Activity | Recheck levels during replay and delivery. Already delivered events cannot be recalled. |
| All UI pages, including Home, Map and entity pages | Send the tab level. Label higher-level records and scopes. A reload retains it; new and duplicated tabs start normal. |
| Writes, validation, maintenance | Existing permissions and effects. No widening from error details. |
| JSONL backup and restore | Export all allowed levels unless explicitly narrowed. Import the whole file. Neither inherits a read default. |
| OKF publication | One explicit scope. Above normal, require explicit `--privacy` at least that high. |

## Transferring knowledge

```sh
memi export --out backup.jsonl                  # all levels
memi export --privacy private --out subset.jsonl
memi import --in subset.jsonl                   # everything in this file
```

Complete means every allowed scope. Add `--include-forgotten` for forgotten records and `--include-vectors` for stored vectors. No event log or runtime caches. Export takes a literal scope, not a pattern. A name alone selects it at any level; a lower explicit limit conflicts. Even selected text, history, metadata, locators, shared definitions and Lua can mention anything.

Restore into an empty store for a faithful copy. Otherwise import merges. `--on-conflict replace` replaces supplied records, not unrelated data. A partial header describes selection, not completeness. New things may bring aliases unless they collide or change existing mentions. Add aliases to existing things deliberately with `memi entity alias`.

## Not included

Selective import may come later.

## Agreed exceptions

- DEV-5: Ctrl-C before follow completion leaves omission counts unknown. Resume from the last delivered cursor, or the start. Lowering a scope meanwhile can reveal skipped events beyond it.
- DEV-7: Web-only `exclude_scopes`, `get.scopes` and `query.pin` narrow results or identify restored choices. They never raise privacy or bypass policy.
- DEV-14: Web Graph `memories` and overview record `scope` reuse each response's filtered snapshot.
- DEV-15: Import never lowers privacy, even with `replace`. Use `memi maintenance describe-scope SCOPE --privacy normal` deliberately.
- DEV-20: No eligible scope means `not_found`, just like a missing view. An empty result within an eligible scope still succeeds.

## Implementation boundaries

- Resolve levels in one snapshot after permission and binding checks. Store non-normal levels by scope ID as for `local_references`. No upstream knowledge-layer code copied or adapted.
- Document shared search: hidden records take no slots, but their words can change which visible hits qualify.
- Select dependencies before streaming. Verify peer support. Reuse an existing wider binding on partial import.
- Check ownership and shared dependencies on import. Refuse partial files on servers without these safeguards.
- One release. Estimate: 500-750 backend/CLI lines for reads, 550-800 for transfers and 200-350 for the UI, excluding tests and docs.
