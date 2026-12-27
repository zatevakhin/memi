# 1. Compose memi operations with optional Luau

## Why

A caller can already ask for every matching record or the most relevant ones. Combining those answers, computing a total, or checking several records before changing them currently requires an external program and separate requests. Give that program a consistent read or one atomic write without inventing a second query language.

## What Changes

- Add an optional Cargo `lua` feature using `mlua` with Luau, and an independent server opt-in. Run each invocation in a fresh sandbox. No shared script state.
- Allow explicitly authorized callers to evaluate source without installing it. Default to read-only; `--dry-run` previews writes, `--write` commits them. Keep the existing seven everyday tools.
- Reuse existing memi requests, validation and policy. Iterate complete exact results, compose declarative views and return JSON values. Keep endpoint-dependent retrieval outside write transactions.
- Define the execution contract for `add-programmable-views`, which adds saved definitions and calls between views.

## Non-goals

No scheduler, triggers, workflow concepts, embedded models, raw database access, user modules, arbitrary I/O, persistent variables, VM pool, helper library for aggregation or dates, or new identity system. No storage or export change for ad hoc code.

## Capabilities

### New Capabilities

- `luau-runtime`: feature gating, sandbox, data API, transaction boundaries, result and error semantics.

### Modified Capabilities

- `memory-mcp`: explicit ad hoc capabilities and CLI parity without expanding everyday toolsets.

## Impact

Server, CLI and control JSON-RPC on the Unix socket and existing `/api` transport; MCP profiles, tool discovery and structured results via HTTP and stdio. The existing configured OpenAI-compatible `POST /embeddings` may be used by read-only retrieval only. Uses existing SQLite, FTS5, sqlite-vec, change feed and indexing queue. Optional native Luau build on Linux and macOS; no external interpreter, new listener, arbitrary HTTP API or foreign database. No evaluation endpoint on `/ui/api`.
