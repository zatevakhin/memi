# Change feed

Every change in the store is an event. `memi events` reads them in order; `memi events --follow` waits for new ones. Use it to let something happen when an agent has written.

## Threshold watcher

This script wakes an agent after every ten new records in `myapp`. It needs `memi`, `jq` and `agentctl` on `PATH`. `agentctl` stands for a client that sends a prompt to a session of your agent; set `SESSION_ID` for it.

```sh
while out=$(memi --quiet events --follow ${cursor:+--since "$cursor"} --scope myapp \
             --kind memory.created --until-count 10 --timeout 0); do
  cursor=$(printf '%s\n' "$out" | tail -n1 | jq -er '.next_since')
  agentctl --quiet prompt "$SESSION_ID" \
    'Run a memory consolidation cycle with the memi consolidate prompt for scope myapp.' || break
done
```

Without `cursor` it starts with what happens from now on. To go on after a restart, save `cursor` after each prompt that worked and set it again.

## Reading

A page reports `next_since`. Give it as `--since` to get the next page. `--kind` and `--scope` skip other events, and the position still moves on.

- An event holds public IDs, the scope and what was done. It never holds the text or summary of a record.
- Reading or using a record makes no event.
- A change is always saved before its event can be seen.

| Event | Scope | `data` |
| --- | --- | --- |
| `package.changed` | None | `{package, version, action}`, never the definition |
| `scope.updated` | The scope whose description changed | Empty, and no IDs |
| `entity.changed` | None | The ID of the entity and the action, never its key or name |
| `link.added`, `link.removed` | The scope of the relation | `{relation, role}`, with the IDs of both ends |
| `import.completed` | One event for each scope and batch of an import | Empty, with the IDs of the records |

Changes of a record's origin or references are ordinary record events, without the values.

## Following

`--follow` writes one JSON object per line, as things happen.

| Option | Effect |
| --- | --- |
| No `--since` | Starts with the next event |
| `--since CURSOR` | First what happened since then, then what is new |
| `--until-count N` | Ends after N events that match |
| `--timeout 10m` | Ends after this time; default 120 seconds, `0` for never |

The last line has `type` `done`, a `reason` and `next_since`:

| `reason` | What to do | Exit code |
| --- | --- | --- |
| `count` | The number was reached | 0 |
| `timeout` | Go on with `next_since` | 4 if a number was asked for and not reached, else 0 |
| `server_stopping` | Go on when the server is back | 2 |
| `lagged` | You read too slowly. Go on with `next_since`. | 3 |

A position that is older than what is kept fails with `cursor_expired`. Read what is still there with `memi events` without `--since`, page by page, and follow from the last `next_since`. (`--follow` without `--since` would skip it.) Older changes are gone; look into the store for those.

The feed keeps 30 days and at most 100,000 events; [change that](settings.md#the-server) under `[events]`.
