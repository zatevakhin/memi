# Show what an agent would receive

## Why

A healthy store can still deliver a poor briefing. A person should be able to inspect exactly what would be returned for a task, understand why a record was included and trace a questionable claim without influencing the next agent's ranking.

## What Changes

- Add a passive Context preview beside Recall, served by the same operation as CLI and MCP.
- Put questionable conclusions, recent corrections and evidence ahead of maintenance counts. Keep server diagnostics available.
- Reuse shared detail, Graph and Memories for attribution, references, related evidence and a readable entity view. Keep existing routes, Map, Activity and Recall explanations.

## Non-goals

No writes, operator controls, raw session logs, recording agent queries, automatic resource fetching, graph layout rewrite or new database schema.

## Capabilities

### Modified Capabilities

- `memory-ui`: read-only context endpoint, briefing preview, actionable overview, record lineage and entity exploration.

## Impact

Iteration 4 follows `improve-agent-retrieval`, `add-memory-provenance` and `improve-memory-relationships`. Extends the optional embedded UI and its HTTP allowlist with `POST /api/context`. Uses existing catalog reads, event feed and configured query embedding endpoint through the server. No browser connection to an embedding service, external reference or foreign database.
