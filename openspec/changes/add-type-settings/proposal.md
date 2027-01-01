# Four optional settings for a record type

## Why

A temporary note should not need a date on every write. A kept promise can leave ordinary search and still explain what happened. Packages can describe these differences without teaching memi any particular way of working.

## What Changes

- `expire` says when a live record expires. `forget` says when to forget an expired record and whether to drop its embedding when forgotten. Those two choices are independent.
- `limits` warns or refuses above character counts for `summary` and declared string fields. `embed = false` skips embeddings for the whole type.
- Existing records participate too. Preview the effect before changing retention. Keep manual dates, pins, evidence, history, privacy and restore. Add one opt-in temporary note package without changing existing defaults.
- Replace just the existing clean-up promise in the README with this line:

- **It does not clean up on its own.** Nothing goes away because it is old or unused, unless you said how long to keep it. What was replaced stays, so you can see what changed.

Keep "It takes things as they come" unchanged.

## Non-goals

No automatic purge, new command, tool, expression language, scheduler, model or dependency. No edits to existing starter packages, compatibility shims or change to embedding block sizes.

## Capabilities

### Modified Capabilities

- `memory-vocabularies`: settings, catalog, checks and confirmation.
- `typed-memory`: summary and string limits.
- `memory-retention`: expiry, forgetting and restore.
- `memory-retrieval`: support after expiry.
- `embedding-pipeline`: indexing, dropping and restoring embeddings.
- `memory-sync`: backup, merge and rollback.
- `memory-ui`: read-only explanations in a separate change.

## Impact

Five pull requests after privacy levels, with embedding work after #29. Existing CLI, socket, HTTP `/api`, MCP over HTTP and stdio, Lua writes, JSONL, Activity and `/ui/api`. HTTP `POST <base>/embeddings` and local inference see eligible inputs only. SQLite, FTS5 and sqlite-vec stay. No new endpoint, external service or foreign database.
