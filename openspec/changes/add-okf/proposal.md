# Keep references and share knowledge with OKF

## Why

Keep our own summary of something outside memi, even if the original disappears. Share a scope as linked Markdown without requiring memi to read it.

## What Changes

1. Add `reference` to core. Publish one scope with `memi export --format okf` from the existing client stream. Ship before sync.
2. `memi sources sync --format okf` keeps references current without overwriting our summaries. Show `[outdated]` when a summary needs review.

No document copies, excerpts, fetching, verification, link import, executable content, new package, tool or filter. OKF import does not restore a store; JSONL does.

## Capabilities
### Modified Capabilities
- `memory-vocabularies`: one built-in kind and type, without shadowing existing names.
- `memory-sync`: publication, managed references, summary ownership and visible changes.

## Impact

Reuse CLI, socket, `/api`, MCP catalog, write, query, recall, context and source sync. `memory_export` and `memory_import` stay JSONL. Normal indexing may send reference fields and our text to the configured embedding service, never the source body. No new HTTP route or foreign database. CI alone downloads the pinned OKF tools.
