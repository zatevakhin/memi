# Add memory provenance and external references

## Why

A shared memory can be the original record or a lead to evidence elsewhere. Agents need to distinguish a user statement from an inference, a correction from a change in circumstances, and a supported conclusion from one based on outdated evidence.

## What Changes

- Add optional attribution, origin, observation time, replacement reason, scope descriptions and references to external resources. Use a normal note for a standalone bookmark.
- Capture which evidence supported an insight. Show support problems to agents and exclude questionable insights from automatic briefings without deleting history.
- Upgrade the SQLite store to schema 3 with a pre-upgrade backup and one transaction. Keep a single current transfer format.

## Non-goals

No extraction, fetching, file hosting, inferred attribution, automatic correction, confidence scoring, background consolidation or older export support. No required agent identity or project integration.

## Capabilities

### Modified Capabilities

- `memory-records`: authorship, evidence, reference lookup and scope descriptions.
- `memory-retrieval`: support status for insights and agent-facing warnings.
- `memory-events`: scope description events without content.
- `memory-server`: schema 3 upgrade guarantees.
- `memory-sync`: current-format round trips.

## Impact

Iteration 2 follows `improve-agent-retrieval`. Affects the SQLite store, CLI, JSON-RPC, MCP tools/resources and current JSONL transfer. Existing embedding endpoint and UI read API remain in place. No external resource access or foreign database. Older binaries cannot open the upgraded store; deploy separately from ranking changes.
