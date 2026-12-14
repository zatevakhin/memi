# 2. Simplify knowledge access

## Why

Agents should not reconstruct a due-date query, perform a graph write or read every installed schema each time they make a promise. They need a small interface to discover definitions, retrieve complete sets, reuse named views and patch one record without clobbering another agent's edits.

## What Changes

- **Breaking:** switch to control protocol 2 and seven primary commands/tools: context, recall, get, write, query, catalog and history. Reader exposes six. No legacy aliases or per-package tools.
- Distinguish exact, paged queries from ranked recall. Discover and run parameterized package and locally saved views through the same query operation.
- Consolidate the CLI and administrative surfaces. Ship a replacement map, agent skill and generic formalization instructions with the release.

## Non-goals

No SQL, expression language, joins, arbitrary graph traversal, saved executable logic, semantic query planner, per-user account system or backward compatibility layer. Existing semantic retrieval remains independent of structured query execution.

## Capabilities

### New Capabilities

- `knowledge-query`: discovery, typed filters, stable ordering, reusable views and authority boundaries.

### Modified Capabilities

- `memory-cli`: command replacement, write envelope, errors and upgrade instructions.
- `memory-mcp`: profiles, tool parity, discoverability, outputs, prompts and skill.
- `memory-records`: patch, replacement and exact list semantics under write/query.

## Impact

Requires `add-knowledge-packages`; release together. Uses its schema 4 definitions and saved views. Breaks CLI invocations, control JSON-RPC method names, MCP tool lists and custom profile configuration. Update the embedded UI's current read bindings at cutover even if the richer browser follows later. No changes to the MCP transport standard, SQLite ownership or embedding HTTP API; exact queries and catalog require no endpoint. No new external service or database.
