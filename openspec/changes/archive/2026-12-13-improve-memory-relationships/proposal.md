# Make relationships useful during retrieval

## Why

Agents already mention the same people, machines and projects across memories. Their shared keys can lead to useful evidence without the agent maintaining a graph. A qualifying exception also needs to follow the original rule without replacing it entirely.

## What Changes

- Offer short, explainable follow-up leads on request using existing links and shared entities. Keep direct results distinct from leads.
- Surface explicit, current amendments and conflicts during recall and task briefing without requiring an extra graph call.
- Suggest deterministic fixes for simple vocabulary format mistakes. Keep invalid writes atomic and rejected.

## Non-goals

No graph query language, schema change, new mandatory relations, automatic link creation, inferred contradictions, graph score boost, entity extraction or general pattern repair engine.

## Capabilities

### Modified Capabilities

- `memory-graph`: qualifiers and supporting leads using existing entities and links.
- `memory-vocabularies`: actionable suggestions without silent rewriting.

## Impact

Iteration 3 follows `improve-agent-retrieval` and `add-memory-provenance`. Uses existing SQLite schema 3, CLI, JSON-RPC, MCP `memory_link`, `memory_recall`, `memory_context` and vocabulary errors. No new tools, service, external API or foreign database. Before implementation, compare representative lookups with and without leads using the iteration 1 guide.
