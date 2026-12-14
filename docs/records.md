# Records

A memory has a public UUIDv7 ID, raw text, a summary, and exactly one scope. Scopes are opaque and, apart from the read patterns below, match exactly. For example, `notes:work` is just a name; it is not interpreted as a path or namespace. A missing scope uses `--scope`, `MEMI_SCOPE`, the configured `default_scope`, or `global` in that order. The server creates a scope on its first write.

The scope arguments of the reads `recall`, `context`, `similar`, `query` and `stats` also accept patterns, with the syntax of the scope allowlist: `*` matches every scope, and a value ending in `*` matches every scope starting with the text before it, so `--scope 'fleet:*'` selects `fleet:a` and `fleet:b` but not `fleet`. Quote patterns in a shell. Patterns combine with literal scopes as a union. A pattern selects only existing scopes that the access policy allows: it never widens the policy, never fails with `permission_denied`, and a pattern that matches nothing returns an empty result. A disallowed literal scope still fails. Everything else takes scopes literally, a trailing `*` included: writes (`write --scope 'fleet:*'` creates the scope `fleet:*`), the default scope (`MEMI_SCOPE`, `default_scope`), `export`, `maintenance purge`, `wait`, `events`, `sources`, `catalog --scopes --prefix` and the `scope` argument of MCP prompts.

These examples assume a running `memi serve`, the `memi` CLI and `jq` on `PATH`, and a fresh `notes:work` scope. Run the blocks in order in the same shell.

```sh
scope=notes:work
preference=$(memi write --scope "$scope" --kind preference --importance high \
  --topic reviews --key preferred-review-size 'Prefer small pull requests' | jq -er '.memory.id')
fact=$(memi write --scope "$scope" --kind fact 'Reviews use two approvals' | jq -er '.memory.id')
memi get --no-touch "$preference" "$fact"
memi query --scope "$scope" --topic reviews --order oldest
```

Kinds are open. The built-in `core` package supplies `note` (default), `fact`, `preference`, `procedure`, `event` and `insight`, and a bound package can add more with a description alone (`memi write --kind intention "Visit the coast"`); a kind that no bound package defines is refused. A kind describes meaning, a *type* describes optional fields and behavior, and a record may have a kind without a type. Typed records (`--type`, `--fields`, `--evidence`, and `{"writes":[...]}` batches) are described in [packages](packages.md#typed-writes), and [formalization](formalization.md) shows how an agent can add structure to existing notes. A memory carries `type` (null when untyped), `fields`, `validation` (`untyped`, `complete` or `incomplete`, with `issues`), `rendered_text` and `authority`. Only consolidation creates insights: a creating or replacing `write` refuses `--kind insight`, and a patching `write --id` cannot change a kind to or from `insight`. Superseding an insight without `--kind` keeps its kind, and the replacement reaches the original's `derived_from` sources through its `supersedes` link. Exact duplicate text in a scope is folded unless `--allow-duplicate` is used. A folded write reports requested field changes in `differences` but does not apply them. A key is scoped and remains bound until its memory is purged.

`write --id ID` changes a record in place and keeps the previous version; pass `--expected-version` for optimistic concurrency. `write --id ID --entity` and `--topic` replace the whole list: repeat the option for every value to keep, as in `memi write --id <id> --topic reviews --topic process`. Pin a memory to highlight it in context. A memory starts `live`. Use `write --supersede ID TEXT` to replace an incorrect memory with a corrected one and retain a link to the original. The replacement copies every field the call does not set (kind, importance, topics, entities, source, connections, metadata and pinned) from the old memory, but not its expiry; its summary follows the new text unless `--summary` is given. Use `maintenance invalidate` when there is no replacement and `maintenance restore` to make an invalidated memory live again. `inactive` is reserved for managed sources. The other retention states are `forgotten` (reversible) and `expired` (derived from the expiry time). Non-live memories do not appear in default listings.

```sh
memi write --id "$preference" --pin --expected-version 1
memi history "$preference"
memi maintenance invalidate "$fact" --reason 'Check the review policy'
memi maintenance restore "$fact"
```

Links are directed, and `get` shows incoming and outgoing links. A link may also join a memory and a thing, or two things (entities, written as `type:key`), with a role, validity and an evidence memory; `get` lists those in `relations`, and `memi graph` reads the neighbourhood of a memory or thing (see [relations and the graph](packages.md#relations)). `derived_from` and `supersedes` are reserved. Consolidation checks all source IDs atomically: each must be live and in the insight's scope, which defaults to the sources' common scope. It creates one insight with `derived_from` links and marks sources as consolidated without deleting them. Insights can themselves be sources of later consolidations.

```sh
memi link add "$preference" "$fact" --relation related
insight=$(memi maintenance consolidate --source "$preference" --source "$fact" \
  --summary 'Review process' --insight 'Submit small changes for two approvals' \
  --key review-process | jq -er '.memory.id')
memi get --no-touch "$insight"
memi query --scope "$scope" --unconsolidated --order oldest
memi stats --scope "$scope"
```

`stats` counts forgotten memories only in `states.forgotten`; `total`, the kind counts, `unconsolidated`, `insights`, `pinned`, `never_used` and embedding coverage leave them out (also in `memi embeddings status`, `memi server status` and `memi doctor`), so `total` is the sum of the other states. `memi catalog --scopes` (`memory_catalog` with `section:"scopes"`) lists only scopes holding a live memory. `memi catalog --scopes --all` (`all: true`) also lists scopes whose memories are all superseded, invalidated, expired or inactive, with `live` 0, but never a scope holding only forgotten memories. `stats` leaves such a forgotten-only scope out of its per-scope counts unless you name it, as in `memi stats --scope old`. Memories of an unlisted scope stay reachable by naming the scope or the memory, as in `memi query --scope old --state forgotten` and `memi get --include-forgotten <id>`.

`query` takes a union of scopes: repeat `--scope` (`scopes` in `memory_query` and the protocol; a `scope` field is refused). `query`, `recall` and `context` report `searched_scopes`, the sorted scopes they searched after defaults, patterns and the policy, and `warnings`. When no scope was named and none of the default scopes holds a live memory, the read succeeds with a `default_scopes_empty` warning naming them. With `--text`, the memory rows are followed by a `searched: <scopes>` line and one `warning: <code>: <message>` line per warning.

Usage records accesses (`get`) and explicit uses (`maintenance used`). Recall appearances, when recorded, count toward activation only if enabled in the server configuration. Usage is buffered, including in read-only mode; it does not change `version`, `updated_at`, or the change feed. `--no-touch` makes a probe passive, and `query` and `stats` are always passive. Stale listings help choose records to revisit; they never remove anything.

```sh
memi get "$fact"
memi maintenance used "$insight"
memi query --scope "$scope" --order last_used
memi query --scope "$scope" --stale 90d
```

## Provenance and evidence

`write` and `maintenance consolidate` accept `--recorded-by`, `--origin` and `--observed-at` (`recorded_by`, `origin` and `observed_at` in MCP). The recorder is an assertion, not an authenticated identity. Origin is `user`, `observed`, `inferred` or `imported`; observation time is RFC 3339 and independent of creation time. These fields do not replace `source`. An edit keeps unspecified attribution, and history preserves the prior values. A replacement starts with fresh attribution and references; `--change-reason changed|correction|refinement` explains why the assertion was replaced.

Use `--references '[{"locator":"notes/manual.md","description":"Service manual"}]'` to attach evidence to any memory, or remember a short note with one attachment as a bookmark. Locators are opaque: memi never resolves or fetches them. Omitting references on a patch preserves them; `--references '[]'` clears them. `memi query --reference notes/manual.md` matches the exact locator within the usual scope and state filters. `memi maintenance describe-scope <name> --description <text>` (admin `memory_describe_scope`) describes an existing scope; an empty description clears it.

`get`, `query` and `recall` show support on insights: `supported` when visible evidence is live and unchanged, `unsupported` when no visible source is live, or `needs_review` otherwise. A pin, tag or usage change alone does not invalidate evidence. Insights with questionable support are still searchable, but briefings exclude them even when pinned and report the exclusion. Use `memi query --needs-review` (MCP `needs_review: true`) to review affected insights without changing them.

## Packages and schema migration

Entity types, relation types, kinds and memory types are defined by packages: the built-in `core`, which applies to every scope, and packages an admin applies and binds to scope patterns with `memi package apply|bind|unbind`. `memi catalog --scope <scope>` (`memory_catalog`) shows the rules in effect for a scope, and `memi package check` lists stored entity strings and relations that break them, with the closest valid form. Every write that sets entities (`write`, `maintenance consolidate --entity`, sources sync) checks them against the rules of its scope and stores their canonical form: `memi write --scope global --entity mr:demo!1 "x"` fails with `invalid_argument` naming `entity_type_unknown` while no package defining `mr` is bound to `global`, and the error's `recovery.suggestions` holds the closest valid form of each refused value. A write checks only what it sets, so old entity strings never block a pin, a summary change or a supersede. Each canonical key is an entity with an `id`, created by the first write that names it; an admin curates names and aliases with `memi entity add|set|alias|unalias|remove`, and `memi entity list|show` find entities with their counts in allowed scopes. `--entity` filters match an entity's key and aliases without stemming, and `--entity-type T` matches memories mentioning an entity of type T. Read-only mode refuses package and entity changes with `read_only`. Links are stored as relations: `get` still returns memory-to-memory links as `links.outgoing` and `links.incoming` with the same fields. Packages need store schema 4; a newer server migrates an older store at start, after writing one `memi.db.schema<N>-<UTC time>.bak` copy of the original beside it, and existing records stay untyped. The migration is a one-way door: rehearse it on a copy and keep the backup to roll back (see [the upgrade guide](deploy.md#upgrade-to-store-schema-4)). See [packages](packages.md) for definitions, bindings, writing entities, aliases and curation, check, narrowing, the migration, rollback and the rehearsal.

## Batches

`memi exec --in FILE` (or standard input) runs several commands over one connection. Each line is one CLI command without the leading `memi`, shell-quoted as on a command line; blank lines and lines starting with `#` are skipped. Global options such as `--scope` given to `exec` apply to lines without their own. The output is NDJSON: one result per command, with its `line` number, then a `{"type":"done",...}` line with the `succeeded` and `failed` counts. `--stop-on-error` stops at the first failure. Standard input (`-`), `--follow` and server commands are refused inside a batch. This batch writes two memories:

<!-- tested: batch -->
```sh
cat > batch.txt <<'EOF'
# Write two facts in one connection.
write --scope notes:batch --kind fact 'Builds run on every push'
write --scope notes:batch --kind fact --topic reviews "Reviews need one approval"
EOF
memi exec --in batch.txt
```
