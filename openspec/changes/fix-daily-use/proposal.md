# Fix daily-use rough edges

## Why

Text edits can leave stale summaries, restarts can keep stale settings, and a backup can lose records that are no longer current. Server commands also leave users guessing which machine they are targeting or where to open the web UI.

## What Changes

1. Editing untyped text refreshes its automatic summary without replacing an authored one.
2. Restart reads today's settings and environment and keeps only server flags explicitly supplied before, unless replaced by a new flag.
3. Import into an empty store preserves exported historical records and their relations and reports how many historical memories it imported.
4. Local-only server commands explain which remote address was selected, where it came from, and how to start a local server instead.
5. `server start` tells users where to open the web UI or how to enable it, without changing its JSON output.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `memory-records` and `typed-memory`: automatic summaries follow edits.
- `memory-server`: restart precedence and lifecycle diagnostics.
- `memory-sync`: complete backup import with current-record validation unchanged.

## Impact

No change to the export format, store schema, UI write access, or context behavior.
