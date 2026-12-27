# 2. Save Luau views and transactional operations

## Why

A good one-off query or multi-record edit should be reusable by name. Callers should not need the interpreter, its source file or authoring permission to ask the same question next week.

## What Changes

- Save a tested program as a scope-local view or operation, or include it in a package. Persist source, not paths or bytecode. Support inline source and CLI-resolved files.
- Discover and inspect definitions through catalog. Invoke a read-only view with query and a named transaction with write. Retain the seven everyday tools, without one tool per definition.
- Let views and operations call visible views. Share execution limits and the transaction; reject cycles and calls to operations from scripts.
- Keep definitions portable through export and import, even without the runtime. Display computed results through the existing read-only UI.

## Non-goals

No separate publication queue, executable lifecycle hooks, scheduled execution, mutation chaining, dependency installer, script editor, custom UI widgets, new storage engine or domain-specific helpers. No legacy export support work.

## Capabilities

### Modified Capabilities

- `knowledge-query`: two implementations of a named view, local operations, source discovery and composition.
- `memory-vocabularies`: optional package scripts and client-side file resolution.
- `memory-cli`: invoke operations through write without ambiguous targets.
- `memory-mcp`: named operations and computed values on the existing tools.
- `memory-sync`: preserve source and revisions without executing definitions.
- `memory-ui`: passive display of arbitrary computed JSON and availability.

## Impact

Requires `add-luau-runtime`. Uses existing SQLite schema 4 definition storage, JSONL, CLI, control JSON-RPC on the socket and `/api`, MCP HTTP and stdio, existing `/ui/api/catalog` and `/ui/api/query`, and content-free events. Only read-mode retrieval may use the existing configured OpenAI-compatible embedding endpoint. No new HTTP route, external file service, foreign database or external interpreter.
