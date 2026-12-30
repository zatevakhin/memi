# Keep broad reads appropriate for the task

## Why

The latest records should not bring a confidential note into an unrelated conversation. A reader doing private work should not have to name every private scope. But a routine backup must never silently shrink to what that reader sees.

## What Changes

- One setting, `privacy`: `normal`, `private`, `confidential`. Set an existing scope's level through `memi maintenance describe-scope` or `memory_describe_scope`. Set `normal` to clear it.
- Broad reads include eligible scopes through the request's level, otherwise the MCP profile's level, otherwise `normal`. Exact and default scope choices count. Permissions still apply.
- Keep names and levels discoverable. Explain omissions once, by level. One tab-wide control changes what the reader sees, never the stored levels.
- Plain JSONL export covers all allowed levels. Select less with `--privacy` or one literal `--scope`. Import always takes the whole file, including a partial backup. Refuse accidental publication of a higher-level scope as OKF. Ship all paths together.

## Non-goals

No login, record-level settings, redaction or access control. Use a proxy for authentication. A sensitive note in a normal scope stays visible. memi 0.5.0 and older ignore `privacy`. Keep the README sentence: "Scopes keep order; they are not locks."

## Capabilities

### Modified Capabilities

- `memory-records`: levels, discovery, selection and warnings.
- `memory-mcp`: profile defaults and request overrides.
- `knowledge-query`: saved views, Lua and cursors.
- `memory-events`: replay and live changes.
- `memory-sync`: selective export, whole-file restore and publication.
- `memory-ui`: tab choice, labels and refresh across pages.

## Impact

CLI, socket, HTTP `/api`, MCP over stdio and HTTP, and read-only `/ui/api` including Activity. One SQLite table and additive format 4 header and scope fields. No new service, tool, HTTP route, model request, foreign database or build feature.
