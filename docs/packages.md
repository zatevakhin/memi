# Packages

A package is a named, versioned set of definitions for one store: entity types, relation types, memory kinds and memory types. It is data (a JSON, YAML or TOML file), never code, and it only applies to the scopes it is bound to. All packages share one store, one set of scopes and one set of entities, so `person:alex` is the same Alex in every domain. Nothing requires a package: plain text with `memi write` works without one.

Entities are written as `<type>:<key>`, such as `person:alex` or `mr:webapp!61`. A type has a name, an optional anchored key pattern (`^...$`, matched with the `regex` crate in linear time), a case rule (`lower` lowercases the key, `exact` keeps it), a description and up to five examples that must pass its rules. A relation type has a name, the allowed `from` and `to` ends (`memory`, `entity` for any type, or type names), a description, an optional `inverse` label for the incoming direction and an optional closed list of `roles`. Names are unique per category across the store (entity types, relations, kinds and memory types), so packages never disagree about a name; a kind and a memory type may share a name. `supersedes`, `derived_from`, `mentions` and `near_duplicate` are reserved.

A package file has `name`, `description` and any of `entities`, `relations`, `kinds` and `types`; the starter files in [`packages/`](packages/) (TOML) show each section. The documented starters (`software`, `personal`, `infrastructure`, `commitments`) are not built in: apply the ones you want, or your own.

## Core

The built-in package `core` applies to every scope. It is embedded data in the same format as a local package, and it cannot be changed, bound, unbound or exported; `memi catalog --package core` shows it. Its kinds are `note`, `fact`, `preference`, `procedure`, `event` and `insight` (reserved for consolidation). Its entity types are `person`, `org`, `host`, `device` and `project` (a lowercase slug such as `alex` or `node1`), `place` (a slug that may nest with `/`, such as `de/berlin`) and `event` (a date with an optional slug, such as `2026-12-06-launch`). Its relations are `about`, `part_of`, `related`, `contradicts`, `elaborates`, `depends_on`, `owned_by`, `member_of`, `happened_at`, `located_at`, and the reserved `supersedes` and `derived_from`.

## Defining and binding

Every other package is data, changed only by admin operations in a session whose scope policy allows every scope; a restricted session gets `permission_denied`. The MCP tool for changes is `memory_package`, in the `admin` toolset only; agents read definitions with `memory_catalog`. A read-only server refuses changes with `read_only`.

```sh
memi package apply --in docs/packages/software.toml
memi package bind software 'project:*'
memi catalog --scope project:demo
memi catalog
```

`memi package apply --in FILE` reads the file in the CLI, so a relative path is resolved where the command runs. The format follows the extension: `.json`, `.yaml` or `.yml`, and `.toml`; each is read into the same definition, so the same package from any of them gives the same stored definition and version (a second apply reports `changed` false). Any other extension is refused with an error that names the supported ones, the content is never sniffed and there is no standard-input form. A syntax error names the file, the format and the line and column. TOML has no null, so write an absent value by leaving the key out; an unquoted TOML date such as `2026-01-02` is read as the string `"2026-01-02"`. The control protocol, MCP, export and the store carry the definition as JSON. Apply is declarative: the stored definition becomes the file's, and anything missing from the file is removed, if no stored data uses it. Applying the same definition again is a no-op (`changed` false, the same `version`). Each change of a definition increments the package's `version` and is kept in its history; binding and unbinding are recorded without changing the version. Every change appends a `package.changed` event with the package, version and action, never the definition. A file is checked as a whole before anything is stored: an unknown field type, a default outside an enum, a duplicate name, a type whose kind no package defines or a malformed `derive` rule is refused with the path of the problem and nothing changes.

`memi package bind <package> <pattern>` binds a package to an exact scope, `*`, or `prefix*`, with the scope policy's syntax. The rules in effect for a scope are `core` plus the union of every package bound to a matching pattern, with no inheritance, overriding or separate identity spaces. A binding does not need the scope to exist, and binding twice is a no-op. Software, for example, supplies the `agent` entity type; a field that accepts `person` or `agent` works with `person` alone and leaves an `agent` value as an unresolved issue until a package that supplies it is bound.

## Kinds, types and fields

A **kind** classifies a memory by meaning and needs only a description: a package that defines `intention` lets `memi write --kind intention "Visit the coast"` work in its bound scopes, with no fields and no schema. Writing a kind that no bound package defines fails with `invalid_argument`. `insight` is created only by consolidation.

A **memory type** adds optional structure to a kind. It names a `kind`, a `description`, a `behavior` and named scalar `fields`. A field has a `type` (`string`, `integer`, `number`, `boolean`, `enum` with `values`, `date` as `YYYY-MM-DD`, `datetime` as RFC 3339, or `entity` with `accepts` alternatives), an optional `description`, `required` flag and `default`. Strings are not coerced to numbers, and there are no expressions or inheritance. Defaults apply to new records, never to historical ones.

- `record` (the default): every write creates an independent memory, even when the text and fields are identical.
- `event`: like `record` for a thing that happened; an idempotency key suppresses retries.
- `current`: at most one live memory per literal scope, type and `identity` (a nonempty ordered list of required scalar fields). A matching create is refused with `conflict` and the owner's ID, version and fields, unless the type declares `on_match: patch`, in which case the supplied fields patch the owner. A version guard (`expected_version`) always wins over that setting. Entity values are matched by canonical key, so an alias finds the same owner.

`derive` rules (`{"from": "person", "relation": "works_at", "to": "employer"}`) project a declared relation between two entity fields of live records. Derived relations are not written by anyone: they appear in `memi get` as `derived_relations` and in `memi graph` as edges with `supported_by`, one supporting memory ID per contributing record, so changing or forgetting one record removes only its own contribution and never a hand-written link.

## Typed writes

Typed records are written through the ordinary write operations (`memi write`, `memory_write`) and changed through `memi write --id`, `memory_write` with `id`:

```sh
memi write --scope fleet:home --type machine --fields '{"host":"host:desk","ram_gb":64,"os":"NixOS"}' "Primary development machine."
memi write --id <id> --expected-version 1 --fields '{"ram_gb":128}'
memi write --in write.json     # one JSON object, or {"scope": ..., "writes": [...]}
```

`type` supplies the kind and the field rules; `fields` are validated against it; `text` is the only authored body and is optional when fields are supplied. An unknown type, a field the type does not declare (a typo such as `statuz`) or a kind that conflicts with the type fails before anything is written and names the offending value and how to list what is active (`memi catalog --scope S`). A declared field with a wrong value is not an error: the record is stored with `validation.status` `incomplete`, the bad input stays visible under `validation.issues` (field, code, reason and rejected value) and is never used as a fact, as an identity, as a mention or as a relation. A required field without a value is an issue too. Supplying a valid value later clears the issue on the same ID. A patch merges `fields` by name, clears a field on explicit `null` (an empty date stays unknown) and cannot erase a valid value with an invalid one. Each change advances the version, and history keeps the previous data, issues, rendering and definition revision.

Validation is judged against the definition in effect when a record is read, so a package that adds a required field makes older records `incomplete` without writing new versions; patch them one by one, or list them with `memi package check` (`memory_catalog` with `check:true`), which reports each field issue (`kind` `field`). `rendered_text` is a deterministic description built from the valid fields (in name order) and the authored text; search, snippets, briefings and embedding inputs use it, so changing `ram_gb` from 64 to 128 never leaves the old value in the current description.

`evidence` lists live memory IDs of the same scope. Each link keeps the captured version and uses the same support rules as insights (`support` and `derived_from` in `get`, `query` and `recall`: a source that was edited, forgotten or purged makes the record `needs_review` or `unsupported`, and such a record is left out of briefings) without marking the source consolidated or changing its kind. `writes` commits several items in one literal scope as one transaction; `as` labels an item and `$label` in a later item's `evidence` refers to it. A failing item aborts the batch with its index and nothing is written, including events, entities and idempotency keys. `memi exec` stays a separate, non-atomic stream.

`authority` is `local` by default. `external` with an `authority_locator` naming one of the record's `references` records that another system owns the fact. It is only a label: memi never contacts that system, and a reference alone never makes a record external. To give an existing owner of a key to a replacement, use `memi write --supersede <id> TEXT --type T --fields JSON`: the old record releases its key and the replacement takes it in one transaction. As with any supersede, the replacement inherits the topics, connections, importance, pin, metadata, source and explicit mentions the call does not set; its kind comes from its type. A restore, reactivation, edit, import or key completion that would create a second live owner of a key is refused with `conflict`.

## Reading the rules

`memi catalog [--scope S]` (the MCP tool `memory_catalog`) returns the types and relations in effect for a literal scope, default the default scope, each naming its package, and the packages in effect with their versions and bindings. `memi catalog --package V` returns V's definition in the `apply` format with its `version`, `updated_at` and `bindings`. `memi catalog` lists every vocabulary with its version, bindings and counts.

Under a restricted scope policy, `catalog --scope S` of a scope outside the policy fails with `permission_denied`, and every read lists only the bindings that can match an allowed scope (a binding to `home:a` or `home:*` is hidden from a session allowed only `work:*`; `*` stays). The rules in effect for an allowed scope are the same either way.

## Writing entities

Every write that sets entities checks them against the rules in effect for its scope: `write` (create, patch and replace), `maintenance consolidate --entity`, the same operations over the protocol and MCP, `exec` batches, and the frontmatter `entities` of synced sources. A write checks only what it sets, so a memory whose stored entities predate the rules can still be pinned, patched without `--entity`, invalidated or superseded (the replacement keeps the old strings). A string is resolved in this order: it needs a `type:` part (else `entity_untyped`), the type must be in effect for the scope (else `entity_type_unknown`), the key is cased by the type's rule, an alias of the type is replaced by its entity's canonical key, and anything else must match the type's pattern (else `entity_key_invalid`). The stored and returned string is the canonical key: `MR:WebApp!61` is stored as `mr:webapp!61`, and `path:src/Main.rs` (an `exact` type) keeps its case. Two strings with the same canonical key are stored once.

A violation fails the whole write with `invalid_argument` and writes nothing; the check runs before the idempotency and duplicate lookups. The message names the first violation, its rule, type and vocabulary, and the closest valid form when there is one:

```text
entity `decision:101` breaks `entity_key_invalid` of type `decision` (package `workspace`); expected key pattern `^[0-9]{4}$`; closest valid form `decision:0101`
```

`details.violations` lists every violation with `field`, `index`, `value`, `rule`, the type and package, and its `suggestion`, or the type's `examples` when there is none. `recovery.suggestions` maps each value to its closest valid form, and `recovery.package` names the `memi catalog --scope` command for the scope. The closest valid form is computed from the rules and from entities the session may see: an untyped `Node1` suggests the visible entity whose key or alias without its type equals it ignoring case (`host:node1`; several matches are listed as `candidates`), an unknown type suggests a type in effect within two edits, and an invalid key suggests the key cased and without whitespace when that passes. An entity known only from scopes outside the session's policy is never suggested. Sources sync skips a document whose entities break the rules with an error diagnostic naming the file and the rule; its memory keeps its previous version, and the sync exits 3.

For `entity_key_invalid`, the message shows the active pattern even if there is
no suggestion. A literal fixed width such as `^[0-9]{4}$` can suggest padding a
short digit-only key with zeros. An alternative such as `^([0-9]{3}|[0-9]{5})$`
does not choose a width. Inspect the suggestion and retry explicitly; memi does
not apply the correction or store any part of the rejected write.

## Entities

Each canonical `type:key` is one entity in the store, with a public UUID `id`, whatever scope mentions it. The first write that resolves a new key creates its entity, with no extra call. An entity created this way is uncurated: it has no name, description, metadata or aliases, and it exists only while a memory (in any state) or relation references it; the update or purge that removes its last mention deletes it.

Curation is admin data, like packages: `memi entity add|set|alias|unalias|remove` (the MCP tool `memory_entity`, in the `admin` toolset only) set an entity's display name, description, metadata (a JSON object) and aliases, in a session whose policy allows every scope; a read-only server refuses them with `read_only`. `entity add` creates the entity if needed and checks its key against its type in any vocabulary; `entity remove` clears the curated attributes and aliases and deletes the entity when nothing references it. Names, aliases and descriptions are never taken from memory text. Each change appends an `entity.changed` event with the entity's ID and the action, never its key or name; creating and deleting uncurated entities emits no event.

An alias is another key of the same type, cased by the type's rule and not checked against its pattern, such as a short session ID. It may not equal a canonical key or another alias of its type (`invalid_argument`). A write naming an alias stores the canonical key, and adding or removing an alias re-resolves the stored strings equal to it without rewriting the memories or changing their versions, so a legacy short ID becomes findable under its entity:

```sh
memi write --scope project:demo --entity host:node1 'Backups run on node1'
memi entity set host:node1 --name 'Build host' --description 'Runs the nightly builds'
memi entity alias host:node1 host:node1.local
memi write --scope project:demo --entity host:node1.local 'node1 has 2 TB free'
memi query --scope project:demo --entity host:node1.local
memi entity show host:node1
```

`memi entity list [--type T]... [--match TEXT] [--scope PATTERN]... [--limit N] [--cursor C]` lists entities ordered by key; `--match` is a case-insensitive substring of the key, an alias or the name. `memi entity show <key|alias|id>` returns one entity with its description, metadata and its type's definition. Both report `memories`, the count of memories that are not forgotten, and `relations`, counted in allowed scopes only (and in `--scope` when given). An entity is visible when it is curated, mentioned by a memory that is not forgotten in an allowed scope, or an end of a visible relation; an entity mentioned only in scopes outside the session's policy behaves as if it did not exist (`not_found`, absent from lists).

The `--entity` filter of `query` and `recall` matches memories whose stored strings equal the entity's canonical key or one of its aliases; a value that resolves to no entity matches stored strings equal to it ignoring case. Keys are never stemmed: `--entity service:cache` does not match `service:caches`. `--entity-type T` (repeatable, any of) matches memories mentioning an entity of type T. Recall also reads each query token as an entity, a `type:key`, an alias, or a key without its type (`webapp#1286` finds `pr:webapp#1286`), and finds the memories mentioning it, with `entity` in `matched_by`, whatever the full-text tokenizer splits.

## Relations

A relation is a typed, directed edge between two memories, a memory and a thing (an entity), or two things. `memi link add <from> <to> --relation R` (the MCP tool `memory_link`, action `add`) takes at each end a memory ID or an entity: a `type:key`, an alias, or an entity ID. Options:

- `--role ROLE`: one of R's declared roles. Roles are a closed list per relation; the documented software package gives `worked_on` the roles `operator`, `worker` and `reviewer`, so "reviewed" is `worked_on` with role `reviewer`, not a separate relation.
- `--since` and `--until`: validity, each an RFC 3339 time or a `YYYY-MM-DD` date, stored as given; `since` may not be after `until`. Graph and neighbour reads do not filter by them; retrieval leads and qualifications require a link to be current.
- `--evidence ID`: a memory that is not forgotten, in a scope the session may read, that supports the relation.
- `--scope S` (or `MEMI_SCOPE`): the relation's scope when both ends are entities.

A relation lives in the scope of its `from` memory, else of its `to` memory, else in the request's scope, like any write. Its name must be a relation in effect for that scope, each end's kind (`memory`) or type must be listed in the relation's `from` and `to` (`entity` allows any type), and its role must be declared. A violation fails with `invalid_argument` and writes nothing; `details.violations[0].rule` is `relation_unknown`, `relation_end_not_allowed` or `relation_role_not_allowed`, with the relation's package and the ends' kinds, and `recovery.package` names `memi catalog --scope`. An entity end is resolved in the relation's scope like an entity of a memory (its type must be in effect there) and is created by the write that first names it. `supersedes` and `derived_from` are written only by supersede, consolidate and import, and `mentions` and `near_duplicate` are derived edges that no vocabulary may define.

A relation is identified by its ends, relation, role and scope. A relation with a memory end always has that memory's scope, so only a relation between two things can exist once per scope; `link add` and `link remove` act on the relation in the request's scope only, and their result never depends on relations in other scopes. Adding it again with the same `since`, `until` and `evidence` returns `changed` false; with other values it fails with `conflict` and `details` holding the stored `scope`, `since`, `until` and (when visible) `evidence`, and nothing changes. To change a relation, remove it and add it again. `memi link remove <from> <to> --relation R [--role ROLE]` needs no vocabulary, so a relation that no vocabulary defines any more (such as a migrated `split_from` link) can always be removed.

Use matching entities to record a shared mention, not to assert a link. Use
`elaborates` from a live exception to the general rule it qualifies; use
`contradicts` for conflicting claims that need review. Use `supersede` for a
complete replacement. The exception does not revoke the rule:

```sh
memi link add "$exception" "$rule" --relation elaborates
memi --no-touch context --scope demo --scope shared --query 'release procedure'
```

Work history, with the [software package](packages/software.toml) bound to `project:*`:

```sh
memi link add session:01abcdef-0000-4000-8000-000000000001 pr:webapp#1286 --relation worked_on --role worker --since 2026-12-01 --until 2026-12-03 --scope project:webapp
memi link add session:01abcdef-0000-4000-8000-000000000001 "$event" --relation worked_on --role reviewer --since 2026-12-04
memi get "$event"
memi graph session:01abcdef-0000-4000-8000-000000000001
```

`memi get` returns memory-to-memory relations as `links.outgoing` and `links.incoming`, as before, with `role`, `since`, `until` and `evidence` when set, and relations with a thing at the other end in `relations.outgoing` and `relations.incoming`, each with the entity's `id`, `key` and `name`. Its text rendering has one `link:` or `relation:` line per relation with the relation, the direction, the other end's ID or key, and `role=`, `since=`, `until=` and `evidence=` when set.

A relation is visible when its scope and the scope of every memory end that still exists are allowed; evidence is returned only when the evidence memory's scope is allowed. Writing one needs every scope involved to be allowed. `link.added` and `link.removed` events carry the ends' IDs (memory or entity), the relation's scope and `data` `{relation, role}`, never an entity key. Purging a memory deletes its relations, except the `derived_from` links of insights, deletes the entities left unreferenced, and clears it as the evidence of other relations.

## Graph

`memi graph <node> [--depth 1..3] [--relation R]... [--scope PATTERN]... [--include-forgotten]` (the Agent tool `memory_graph`, protocol method `graph`) returns the neighbourhood of a memory or entity, given as a memory ID, an entity ID, a `type:key` or an alias: `{nodes, edges, truncated}`. It walks breadth-first from the node, `depth` hops (default 1), and returns at most 100 nodes; `truncated` is true when more were reachable. Within a hop, typed relations come before `mentions` (a memory to each entity it names) and `near_duplicate` edges, then newest first. `--relation` keeps only the named relations, `mentions` and `near_duplicate` included. `--scope` patterns restrict memory nodes and relation scopes (default: every allowed scope), and forgotten memories appear only with `--include-forgotten`.

The start node comes first. A memory node has `kind` `memory`, `id`, `scope`, `memory_kind`, `state` and `summary`; an entity node has `kind` `entity`, `id`, `key` and `name`, and the start entity also has `aliases`, `description`, `metadata` and the `memories` and `relations` counts of `entity show`. An edge has `from`, `to` and `relation`, a typed relation's `scope`, and `role`, `since`, `until`, `evidence` and `similarity` when set. Only visible nodes and edges are returned; an entity the session may not see is `not_found` like an unknown key, and a memory ID fails like `memi get` with that ID. The graph records no usage. Its text rendering has one `node` line per node and one `edge` line per edge.

Every `recall` result and `query` item carries `neighbours`, a summary of its visible relations in both directions: `total`, `counts.out` and `counts.in` per relation, and `first`, at most five entries (outgoing first, then by relation name, then newest), each with `relation`, `direction` (`out` or `in`), `role` and the other end as a node shaped as above. Mentions and near-duplicates are not counted, nor relations to forgotten memories or to memories and relation scopes the session may not read. A memory without relations has `{"total":0,"counts":{"out":{},"in":{}},"first":[]}`. Use `memi graph` or `memi get` to inspect these relations, including historical links. See [relationship follow-ups](retrieval.md#relationship-follow-ups) for recall leads and qualification warnings.

## Check

`memi package check [--scope PATTERN]... [--name V] [--limit N]` (`memory_catalog`, action `check`) lists every stored entity string of a memory that is not forgotten, and every relation, that breaks the rules in effect for its scope, with its scope, value, rule and, where one exists, the closest valid form in `suggestion`. Rules are `entity_untyped`, `entity_type_unknown`, `entity_key_invalid`, `entity_not_canonical` (it resolves, but is stored in another form, such as `mr:WebApp!61` for `mr:webapp!61`), `relation_unknown`, `relation_end_not_allowed` and `relation_role_not_allowed`. The result has `total`, `counts` per rule and at most `limit` items (default 100, at most 1000). Only scopes the session may read are checked. With `--name V`, check evaluates as if V were also bound to the selected scopes, which tries a binding before making it:

```sh
memi package check --name software --scope 'project:*'
```

## Narrowing

Adding is always allowed: a new type, relation, end, role or example, a changed description or inverse label, a removed pattern. A narrowing (removing a type, relation, end, role or binding, or adding or changing a pattern or case rule) applies only when no stored data would newly break. Otherwise it fails with `invalid_state`, writes nothing, and lists the first 100 breaking items in `details.violations` with the `total`. Stored data is never rewritten by a vocabulary change; data that was already listed by `check` does not block a narrowing.

## Schema 2 migration

Schema 2 introduced vocabularies (now packages). When the current `memi serve` upgrades a schema 1 store, the schema 2 conversion creates vocabulary (now package), entity and relation tables, moves links into relations (a link whose two ends are both unknown is dropped), lowercases the entity filter index instead of stemming it and resolves stored strings under `core`. The log reports relations moved and dropped, entities created and strings left unresolved. Strings that do not resolve are kept and listed by `memi package check`; applying or binding a vocabulary later re-resolves them.

The conversion now runs within the transaction that finishes at schema 4. See [the upgrade guide](deploy.md#upgrade-to-store-schema-4) for backups, failure handling and recovery.

### Rehearsal on a copy

Rehearse on a copy of your store before you restart on the new binary. The rehearsal needs the `sqlite3` shell and the new `memi`, the version you are upgrading to, first on `PATH`: `rehearse` runs whatever `memi` `PATH` finds, and only the new binary migrates the copy as the restart will migrate your store. Get it without restarting your server in one of two ways:

- Install the new version as you usually do. Your running server keeps the old binary until it restarts, so leave it running until the rehearsal is clean; anything that would start a stopped server (`memi mcp --start-server`, a service manager) would start the new binary on your live store.
- Or build it to a path and put that path first on `PATH` in the shell that runs the block, for example `nix build --out-link /tmp/memi-new` in a memi checkout, then `PATH=/tmp/memi-new/bin:$PATH`.

`memi version` shows which binary the shell finds. The rehearsal reads your store once, to copy it, and never writes to it. Your store is the path that `memi config show` reports as `server.db.value` while your server runs. Set `store` to that path, list your own vocabulary files and bindings after the software example, and run the block from the root of a memi checkout (for `docs/packages/software.toml`) or adjust that path:

<!-- tested: rehearsal -->
```sh
store=/path/to/memi.db
rehearsal=$(mktemp -d)
sqlite3 "$store" ".backup '$rehearsal/memi.db'"
rehearse() { env -i PATH="$PATH" MEMI_HOME="$rehearsal" MEMI_HTTP=false memi "$@"; }
rehearse server start
ls "$rehearsal"/memi.db.schema1-*.bak
grep -E 'store (backed up|migrated)' "$rehearsal/state/server.log"
rehearse package apply --in docs/packages/software.toml
rehearse package bind software 'project:*'
# Your own packages and bindings, for example:
rehearse package apply --in workspace.json
rehearse package bind workspace 'work:*'
rehearse package check --limit 1000 | tee "$rehearsal/check.json"
rehearse server stop
```

Why each step is safe:

- `sqlite3 .backup` makes a consistent copy even while your server is running, and only reads the store.
- `rehearse` runs `memi` with an empty environment except `PATH`, the temporary `MEMI_HOME` and `MEMI_HTTP=false`. `MEMI_DB`, `MEMI_SOCKET`, `MEMI_CONFIG`, `MEMI_HTTP_PORT`, `MEMI_MCP_TOKEN`, `MEMI_API_TOKEN` and every other `MEMI_*` variable in your shell are dropped, so they cannot point the rehearsal at your live store, socket, configuration or ports. The temporary home has no configuration file, and `MEMI_HTTP=false` turns off the HTTP listener, so the rehearsal server opens no TCP port and listens only on `$rehearsal/run/memi.sock` (and its MCP socket beside it).

What to read:

- `ls` shows the `memi.db.schema1-<UTC time>.bak` copy the migration wrote beside the rehearsal store. On a store already at schema 2 nothing is migrated: there is no `.bak` and no `store migrated` line.
- The `store migrated` log line gives `relations_moved`, `relations_dropped`, `entities_created` and `strings_unresolved`.
- `check.json` holds the `package check` result: `total` (0 when every stored string and relation follows the rules), `counts` per rule, and one item per breaking value with its `scope`, `value`, `rule` and, where one exists, the closest valid form in `suggestion`. Fix them on the live store after the upgrade with `memi write --id --entity` and `memi link`, add aliases with `memi entity alias`, or adjust your vocabularies and rehearse again.

`rm -rf "$rehearsal"` removes the rehearsal. When it is clean, stop the old server, start the new one on the live store, and apply and bind the same packages right away.
