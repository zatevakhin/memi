# Change feed

Every change in the store is an event. `memi events` reads them in order; `memi events --follow` waits for new ones. Use it to let something happen when an agent has written.

## Do something with every new memory

This prints every new memory as it comes, until you stop it. It needs `memi` and `jq`. A replacement is `memory.superseded` and an import `import.completed`, so it does not show those:

```sh
memi --quiet events --follow --kind memory.created --timeout 0 | while read -r event; do
  id=$(printf '%s\n' "$event" | jq -r '.ids[0] // empty')
  [ -z "$id" ] || memi --no-touch get "$id" | jq -r '.memories[0] | "\(.scope): \(.summary)"'
done
```

Any command can stand in place of the last `jq`, for example one that wakes an agent. `--scope myapp` after `--follow` watches one scope only.

The script starts with what happens from now on. To go on after a restart, save the `seq` of the last event you handled, and give it as `--since`.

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
| `memory.forgotten` | One scope per event | `state: forgotten`; automatic clean-up also returns `reason: type_cleanup` and the visible batch `count`, without link IDs or text |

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
| `interrupted` | Ctrl-C before the server completed. Resume with `next_since`. | 4 |

Broad reads use current scope levels, defaulting to `normal`. Raise the read level with `--privacy` or name a literal scope with `--scope`. When the server completes a page or follow, `next_since` advances past skipped events and any privacy omissions are reported together in one warning.

If you press Ctrl-C before server completion, the last line has `complete: false` and `omitted: null` (unknown), with no grouped warning. `next_since` is the last event written, or the starting cursor if none was written. Without `--since`, that is the position captured when follow starts. It can lag behind the server. If a scope's privacy is lowered before you resume, events previously skipped after that cursor can now appear. Resuming from a server completion that already covered those events does not replay them.

A position that is older than what is kept fails with `cursor_expired`. Read what is still there with `memi events` without `--since`, page by page, and follow from the last `next_since`. (`--follow` without `--since` would skip it.) Older changes are gone; look into the store for those.

The feed keeps 30 days and at most 100,000 events; [change that](settings.md#the-server) under `[events]`.
