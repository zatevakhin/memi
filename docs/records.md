# Records

A memory has a public UUIDv7 ID, raw text, a summary, and exactly one scope. Scopes are opaque and, apart from the read patterns below, match exactly. For example, `notes:work` is just a name; it is not interpreted as a path or namespace. A missing scope uses `--scope`, `MEMI_SCOPE`, the configured `default_scope`, or `global` in that order. The server creates a scope on its first write.

The scope arguments of the reads `recall`, `context`, `similar`, `list` and `stats` also accept patterns, with the syntax of the scope allowlist: `*` matches every scope, and a value ending in `*` matches every scope starting with the text before it, so `--scope 'fleet:*'` selects `fleet:a` and `fleet:b` but not `fleet`. Quote patterns in a shell. Patterns combine with literal scopes as a union. A pattern selects only existing scopes that the access policy allows: it never widens the policy, never fails with `permission_denied`, and a pattern that matches nothing returns an empty result. A disallowed literal scope still fails. Everything else takes scopes literally, a trailing `*` included: writes (`remember --scope 'fleet:*'` creates the scope `fleet:*`), the default scope (`MEMI_SCOPE`, `default_scope`), `export`, `purge`, `wait`, `events`, `sources`, `scopes --prefix` and the `scope` argument of MCP prompts.

These examples assume a running `memi serve`, the `memi` CLI and `jq` on `PATH`, and a fresh `notes:work` scope. Run the blocks in order in the same shell.

```sh
scope=notes:work
preference=$(memi remember --scope "$scope" --kind preference --importance high \
  --topic reviews --key preferred-review-size 'Prefer small pull requests' | jq -er '.memory.id')
fact=$(memi remember --scope "$scope" --kind fact 'Reviews use two approvals' | jq -er '.memory.id')
memi get --no-touch "$preference" "$fact"
memi list --scope "$scope" --topic reviews --order oldest
```

Kinds are `note` (default), `fact`, `preference`, `procedure`, `event`, and `insight`. Only consolidation creates insights. Exact duplicate text in a scope is folded unless `--allow-duplicate` is used. A folded remember reports requested field changes in `differences` but does not apply them. A key is scoped and remains bound until its memory is purged.

`update` changes a record in place and keeps the previous version; pass `--expected-version` for optimistic concurrency. Pin a memory to highlight it in context. A memory starts `live`. Use `supersede` to replace an incorrect memory with a corrected one and retain a link to the original. Use `invalidate` when there is no replacement and `restore` to make an invalidated memory live again. `inactive` is reserved for managed sources. The other retention states are `forgotten` (reversible) and `expired` (derived from the expiry time). Non-live memories do not appear in default listings.

```sh
memi update "$preference" --pin --expected-version 1
memi history "$preference"
memi invalidate "$fact" --reason 'Check the review policy'
memi restore "$fact"
```

Links are directed, and `get` shows incoming and outgoing links. `derived_from` and `supersedes` are reserved. Consolidation checks all source IDs atomically: each must be live and in the insight's scope, which defaults to the sources' common scope. It creates one insight with `derived_from` links and marks sources as consolidated without deleting them. Insights can themselves be sources of later consolidations.

```sh
memi link add "$preference" "$fact" --relation related
insight=$(memi consolidate --source "$preference" --source "$fact" \
  --summary 'Review process' --insight 'Submit small changes for two approvals' \
  --key review-process | jq -er '.memory.id')
memi get --no-touch "$insight"
memi list --scope "$scope" --unconsolidated --order oldest
memi stats --scope "$scope"
```

`stats` counts forgotten memories only in `states.forgotten`; `total`, the kind counts, `unconsolidated`, `insights`, `pinned`, `never_used` and embedding coverage leave them out (also in `memi embeddings status`, `memi server status` and `memi doctor`), so `total` is the sum of the other states. `scopes` lists only scopes holding a memory that is not forgotten, and `stats` leaves such a forgotten-only scope out of its per-scope counts unless you name it, as in `memi stats --scope old`. Its memories stay reachable with `memi list --scope old --state forgotten` and `memi get --include-forgotten <id>`.

Usage records accesses (`get`) and explicit uses (`used`). Recall appearances, when recorded, count toward activation only if enabled in the server configuration. Usage is buffered, including in read-only mode; it does not change `version`, `updated_at`, or the change feed. `--no-touch` makes a probe passive, and `list` and `stats` are always passive. Stale listings help choose records to revisit; they never remove anything.

```sh
memi get "$fact"
memi used "$insight"
memi list --scope "$scope" --order last_used
memi list --scope "$scope" --stale 90d
```
