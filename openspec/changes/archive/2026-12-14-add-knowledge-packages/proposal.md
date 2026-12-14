# 1. Add knowledge packages and typed memories

## Why

Agents can recall a promise today, but two agents may disagree about where its due date lives, and a later edit can leave stale prose in search. Let a person start with a note, add structure when useful and keep the original evidence. All domains share one store and entity identities.

## What Changes

- **Breaking:** packages replace vocabularies. The embedded `core` package supplies the familiar kinds, entities and relations through the same definition format as local packages. Other packages can add kinds without requiring fields.
- Add optional typed fields, scoped identity, partial writes, validation issues, deterministic rendering, role-specific relations and evidence. A batch can capture a conversation and several independently editable claims together.
- Automatically upgrade schema 3 to 4, preserving existing records as untyped. Separately document optional external-agent formalization. No owner-specific data or workflow is required.

## Non-goals

No package inheritance, registry, scripts, plugins, model inference, ingestion, scheduler, branch system, general graph schema or mandatory typing. No compatibility shims or old export reader.

## Capabilities

### New Capabilities

- `typed-memory`: fields, behavior, validation, writes, evidence and formalization.

### Modified Capabilities

- `memory-vocabularies`: replace the definition system with composable packages in the existing capability slot.
- `memory-records`: open kinds, optional prose for typed records and duplicate semantics.
- `memory-server`: transactional schema 4 upgrade and recovery.
- `memory-sync`: current-format transfer and source boundaries.

## Impact

First of three linked drafts. Read `design.md` for review examples. `simplify-knowledge-access` owns public command replacement, catalog, queries and views; `browse-structured-knowledge` consumes the two contracts. Build the first two together before releasing a breaking client/server pair. SQLite, FTS5, sqlite-vec, existing embedding HTTP endpoint, control JSON-RPC, CLI, MCP, change feed, embedded UI consumers and JSONL are affected. No new external service or foreign database. Preserve scopes, read-only policy and passive reads.
