# Change feed

`memi events` reads durable changes in sequence order. A page reports `next_since`; pass that value as `--since` for the next page. Kind and scope filters skip nonmatching events while advancing the cursor. Events carry public IDs, scope, and operation metadata, not memory text or summaries. Usage is passive and does not produce events. Vocabulary changes append `vocabulary.changed` events with no scope and `data` `{vocabulary, version, action}`, never the definition. A changed scope description emits `scope.updated` with the scope name, no IDs and empty `data`. Attribution and attachment edits use normal memory events without copying evidence values.

`memi events --follow` emits NDJSON as events arrive. Without `--since` it starts at the current tail; give a cursor to receive both backlog and new events. `--until-count` counts matching events only. `--timeout` defaults to 120 seconds; use `--timeout 0` for an indefinite follow. The final `done` line gives a reason and `next_since`. A timeout exits 4 if a requested count was not reached, otherwise 0. Server shutdown gives `server_stopping` and exit 2. On `lagged`, resume with the last cursor; on `cursor_expired`, reconcile against the current store and resume without a cursor, starting from the oldest kept event. The configured `[events]` retention defaults to `retention_days = 30`, `max_events = 100000`.

## Threshold watcher

Set `SESSION_ID` for `agentctl`, an agent client that sends a prompt to a session. Leave `cursor` unset to start at the current tail, or set it to the last sequence processed to resume. With `memi`, `jq`, and `agentctl` on `PATH`, this script wakes an agent after each ten new memories in `myapp`:

```sh
while out=$(memi --quiet events --follow ${cursor:+--since "$cursor"} --scope myapp \
             --kind memory.created --until-count 10 --timeout 0); do
  cursor=$(printf '%s\n' "$out" | tail -n1 | jq -er '.next_since')
  agentctl --quiet prompt "$SESSION_ID" \
    'Run a memory consolidation cycle with the memi consolidate prompt for scope myapp.' || break
done
```

For a long-running watcher, persist `cursor` after a successful prompt if you need to resume across restarts. Memory changes always commit before an event becomes visible.
