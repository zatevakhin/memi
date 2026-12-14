# 3. Browse structured and free-form knowledge together

## Why

A human should be able to inspect the same promises, deadlines and evidence that an agent uses. A new package should yield a useful table immediately, not require custom front-end code. Missing information must be distinguishable from a conflicting claim or an inactive record.

## What Changes

- Add a discoverable Views page for package-provided and local questions with typed controls, stable paged tables and links to the existing detail panel.
- Keep ordinary Memories, Recall, Context, Activity, Map and Graph usable without installing packages. Show dynamic kinds, definitions, authored versus generated content, derived edges and evidence.
- Give incomplete records their own review path, separate from insight support. Replace retired list and scope HTTP reads with passive query and catalog.

## Non-goals

No writes, package editing, inline task completion, scriptable dashboards, package-supplied HTML, calendar or client-side query engine. No new schema or tracking of user searches.

## Capabilities

### Modified Capabilities

- `memory-ui`: passive query/catalog, package discovery, saved views, record detail, evidence and review navigation.

## Impact

Requires `add-knowledge-packages` and `simplify-knowledge-access`. Ship the minimum HTTP and existing-client route switch with change 2; the richer views follow on the same contract. Affects embedded assets and optional HTTP API (`POST /api/query`, `POST /api/catalog`); consumes existing server results and SSE. No new transport, foreign database, direct database access, remote fetching or embedding endpoint dependencies.
