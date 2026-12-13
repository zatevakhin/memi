# Improve agent retrieval

## Why

A new agent can search an empty `global` scope while the answer exists elsewhere. An established agent can get a briefing made entirely of shared pins, or a pinned deployment note above the answer to a database question. Fix the read path before changing the store.

## What Changes

- **Breaking behavior:** unconfigured `recall` and `context` discover across allowed scopes. Explicit selections, configured defaults, catalog reads and writes keep their boundaries.
- Rank by evidence before preference. Stop treating edits and inspections as successful uses. Give task matches space before unrelated standing instructions.
- Report omissions, degraded signals and unapplied writes even to text-only clients. Fix repeated rows at cursor boundaries.
- Offer passive `reader` and compact `contributor` MCP profiles alongside existing profiles. Document a repeatable, manual quality check.

## Non-goals

No schema change, reindex, model change, automatic ingestion, evaluation service, private corpus, UI redesign or removal of existing tools.

## Capabilities

### Modified Capabilities

- `memory-retrieval`: discovery, scoring, activation, task briefings and evaluation guidance.
- `memory-records`: scope defaults and stable paging.
- `memory-mcp`: profiles, instructions and outcomes visible in text.

## Impact

Iteration 1, independently deployable on schema 2. Affects CLI, control JSON-RPC, MCP tools, prompts and resources, and callers of recall including the UI. Uses existing SQLite FTS5/sqlite-vec and optional OpenAI-compatible `POST /embeddings`; no new endpoints or databases. Review results on a fixed sample before picking ranking constants or starting the schema upgrade.
