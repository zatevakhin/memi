# memory-records Specification

## Purpose
Defines memi's record model and lifecycle: caller-chosen scopes, stable public IDs, versioned
updates, supersession, invalidation and restoration. Records support fetching and listing (with a
literal text filter), pinning, typed links and consolidation into insights, with usage tracking,
statistics, scope access policy and read-only mode. Reads accept scope patterns (`*`, `prefix*`)
that stay within the access policy. Forgotten memories count only in the statistics' `forgotten`
state count, and scopes holding only forgotten memories are left out of the scope list.

## Requirements

### Requirement: Every memory belongs to one scope

Every memory SHALL belong to exactly one scope: a non-empty UTF-8 string of at most 512 bytes with no control characters. Scopes SHALL remain opaque, matched exactly and created by the first write. The literal default for a write SHALL be `--scope`, else `MEMI_SCOPE`, else the configured `default_scope`, else `global`. Only `recall` and `context` gain the unconfigured discovery fallback in memory-retrieval; other operations SHALL retain their existing defaults.

#### Scenario: Default scope is used when none is given
- **WHEN** `memi write "Prefers dark mode"` runs with no scope or configured default
- **THEN** it writes to `global`, even when other scopes exist

#### Scenario: Environment selects the default scope
- **WHEN** `memi write "Uses tokio"` runs with `MEMI_SCOPE=project:demo`
- **THEN** the returned memory has `scope` `project:demo`

#### Scenario: Invalid scope is rejected
- **WHEN** `memi write --scope "" "x"` runs
- **THEN** it exits 1 with `invalid_argument` and stores nothing

#### Scenario: Scopes are opaque
- **WHEN** `memi write --scope ./app "x"` and `memi write --scope @here "y"` run
- **THEN** both names are stored literally without path resolution

### Requirement: Memories have stable public IDs

Each memory SHALL get a public ID when it is created: a UUIDv7 string that is never reused. Every input and output SHALL identify memories by that ID only. Internal row identifiers SHALL never appear in any output.

#### Scenario: Remember returns a public ID
- **WHEN** a memory is remembered
- **THEN** the result's `memory.id` is a UUIDv7 string, and `memi get <id>` returns the same memory

#### Scenario: Outputs carry no row identifiers
- **WHEN** any memory is returned by `remember`, `get`, `list`, `recall` or `export`
- **THEN** it identifies the memory by `id` only, and has no numeric row identifier field

### Requirement: Memories have one JSON representation

Full memory JSON SHALL include `id`, `scope`, `kind`, `summary`, `text`, `source`, `entities`, `topics`, `connections`, `importance`, `pinned`, `state`, `version`, `metadata`, `managed`, `embedding`, `usage`, `type`, `fields`, `validation`, `rendered_text` and `authority`. Existing attribution, references and timestamps remain; timestamps are RFC 3339 UTC or null. Typed records SHALL identify their package revision. Compact results MAY omit bodies.

#### Scenario: Fields are present on a fresh memory
- **WHEN** `memi write "Deploys run on Fridays"` succeeds
- **THEN** kind is `note`, state `live`, version 1, pinned false, consolidated time null, creation time present, usage zero, type null, fields empty and validation `untyped`

#### Scenario: State reflects the lifecycle
- **WHEN** a memory has been invalidated
- **THEN** `memi get <id>` shows state `invalidated` and non-null `invalidated_at` independently of validation

### Requirement: Remember stores a memory

`remember` SHALL store a text with these optional fields: `summary`, `source`, `kind`, `entities`, `topics`, `connections`, `importance`, `pinned`, `ttl` or `expires_at`, and `metadata`. It SHALL return after the memory is durably committed, with `created` true. The default summary SHALL be the text cut to 200 characters with an ellipsis, and the default source SHALL name the surface (`cli` or `mcp:<client>`).

#### Scenario: Minimal remember
- **WHEN** `memi write "The staging database is Postgres 16"` runs
- **THEN** it exits 0 with `ok` true and `created` true, and the memory has `importance` 0.5, `kind` `note`, and `summary` equal to the text

#### Scenario: Long text gets a truncated summary
- **WHEN** a 500-character text is remembered without a summary
- **THEN** the summary is the first 200 characters followed by an ellipsis

#### Scenario: Text from standard input
- **WHEN** `memi write -` runs with a text on standard input
- **THEN** the stored text equals standard input with its trailing newline removed

### Requirement: Remember validates its input

`memi write` SHALL reject empty untyped text, excess content (default 256 KiB), importance outside 0 to 1, unknown or reserved creation kinds, more than 32 topics or entities, terms longer than 128 characters, non-object metadata or metadata larger than 16 KiB, and invalid explicit entities. No item commits on a hard failure. Missing and malformed declared field values follow typed-memory instead.

#### Scenario: Importance out of range
- **WHEN** `memi write --importance 1.5 "x"` runs
- **THEN** it exits 1 with `invalid_argument` and no record is added

#### Scenario: Insight kind is reserved
- **WHEN** `memi write --kind insight "x"` runs outside consolidation
- **THEN** it exits 1 with `invalid_argument` naming `kind`

#### Scenario: Entity outside the vocabulary is rejected
- **WHEN** `memi write --scope global --entity mr:demo!1 "x"` runs without an active `mr` definition
- **THEN** it exits 1 with `entity_type_unknown` and writes nothing

### Requirement: Memory kinds classify memories

`kind` SHALL be a kind active in the literal write scope, default `note` for free text and the declared kind for typed records. Kinds MAY exist without a corresponding type. Core `insight` creation remains reserved for consolidation. Query, recall and stats SHALL handle installed kinds without a fixed client enumeration. Evidence, not an arbitrary custom kind name, determines derived support.

#### Scenario: Kind is stored and filterable
- **WHEN** a preference and a default note are written
- **THEN** `memi query --kind preference` returns only the former

#### Scenario: Add meaning without a schema
- **WHEN** a package defines `intention` and `memi write --kind intention "Visit the coast"` runs in a bound scope
- **THEN** it stores an untyped intention, appears in its kind count and remains searchable alongside plain notes; unbound writes reject the unknown kind

### Requirement: Importance accepts named levels

Importance SHALL accept a number from 0.0 to 1.0 or a named level, case-insensitive:
- `trivial` or `lowest`: 0.1;
- `low` or `minor`: 0.3;
- `normal`, `medium` or `moderate`: 0.5;
- `high` or `major`: 0.8;
- `critical`, `highest` or `urgent`: 1.0.

#### Scenario: Named level is normalized
- **WHEN** `memi write --importance High "Never force-push main"` runs
- **THEN** the stored memory has `importance` 0.8

### Requirement: Idempotency keys make remember repeatable

When `remember` has an `idempotency_key` and the same scope already has a memory with that key, memi SHALL store nothing and SHALL return the existing memory with `created` false. `content_matches` SHALL tell whether the new text equals the stored text. A key SHALL stay bound until its memory is purged.

#### Scenario: Repeated key returns the existing memory
- **WHEN** `memi write --key standup:2026-12-04 "Shipped search"` runs twice in the same scope
- **THEN** the second call returns the first memory's `id` with `created` false and `content_matches` true, and only one memory exists

#### Scenario: Same key in another scope is independent
- **WHEN** the same key is used in scopes `a` and `b`
- **THEN** two memories exist, one in each scope

### Requirement: Exact duplicates are not stored twice

An untyped create whose trimmed text matches a live untyped memory in the same scope SHALL reuse it with `created:false`, `reason:exact_duplicate` and `differences`, unless `allow_duplicate` is set. Typed creates SHALL use their declared behavior, not text equality. Explicit retry keys take precedence over either rule.

#### Scenario: Duplicate text is folded
- **WHEN** `memi write "Uses pnpm"` runs twice in one scope
- **THEN** the second reports the original ID, `created:false`, `exact_duplicate` and empty differences

#### Scenario: Duplicates can be forced
- **WHEN** the second call adds `--allow-duplicate`
- **THEN** a second record is created

### Requirement: Folded duplicates report what was not applied

A remember folded as `exact_duplicate` SHALL include `differences`: every requested field whose value differs from the stored memory, with stored and requested values. Compare summary, kind, source, topics, entities, connections, importance, pinned, expiry, metadata, recorded_by, origin, observed_at and references. Memi SHALL NOT merge values on its own.

#### Scenario: Ignored fields are reported
- **WHEN** `memi write --importance 0.5 "Uses pnpm"` runs, then `memi write --importance high --topic tooling "Uses pnpm"`
- **THEN** the second result has `created` false and differences for importance (0.5 versus 0.8) and topic `tooling`; the stored memory is unchanged

#### Scenario: A second agent offers new evidence
- **WHEN** another recorder remembers the same text with a new reference
- **THEN** the response reports the differing recorder and attachments without overwriting the first assertion

### Requirement: Get returns memories by ID

`get` SHALL return the memories for up to 100 IDs, each with its outgoing and incoming links, its relations to things and its embedding state. Unknown IDs SHALL be listed in `missing`. A request for a single unknown ID SHALL fail with `not_found`. Forgotten memories SHALL be returned only with `include_forgotten`. With `_meta.no_touch`, `memi get --no-touch`, or the optional boolean `no_touch` that `memory_get` advertises, `get` SHALL return the same data without recording access.

#### Scenario: Batch get reports missing IDs
- **WHEN** `memi get <known-id> <unknown-id>` runs
- **THEN** it exits 0 with one memory in `memories` and `<unknown-id>` in `missing`

#### Scenario: Single unknown ID is an error
- **WHEN** `memi get <unknown-id>` runs
- **THEN** memi exits 3 with error code `not_found`

#### Scenario: No-touch get works across surfaces
- **WHEN** the same known memory is read through the control protocol with `_meta.no_touch: true`, `memi get --no-touch <id>` and `memory_get` with `no_touch: true`
- **THEN** the same record is returned each time, `tools/list` shows `no_touch` as an optional boolean input of `memory_get`, and the access count and last-access timestamp stay unchanged after the usage flush, whereas a default `get` records access

### Requirement: Usage is tracked per memory

Each memory SHALL carry `usage`: `access_count` and `last_accessed_at` (fetched by `get` or by reading its resource), `use_count` and `last_used_at` (marked by `used`), and `recall_count` and `last_recalled_at` (returned by recall). A recorded use SHALL be visible within 5 seconds.

#### Scenario: Get records an access
- **WHEN** `memi get <id>` runs twice, and `memi get --no-touch <id>` runs 5 seconds later
- **THEN** the last result shows `access_count` 2 and a `last_accessed_at` within the last 10 seconds

### Requirement: Usage recording is passive

`list`, `stats`, `export`, context briefings and requests with `no_touch` SHALL record no usage. Usage SHALL be recorded in read-only mode too. Usage changes SHALL not change `version` or `updated_at`, and SHALL emit no events.

#### Scenario: Usage does not version a memory
- **WHEN** `memi get <id>` and `memi maintenance used <id>` run on a memory at version 1
- **THEN** the memory is still at version 1 with the same `updated_at`, and no event was appended

#### Scenario: Listing records nothing
- **WHEN** `memi query` returns a memory 10 times
- **THEN** its `usage` counts all stay 0

### Requirement: Agents can mark memories as used

`used` SHALL take 1 to 100 memory IDs and record one explicit use for each: it increments `use_count` and sets `last_used_at`. It SHALL change nothing else. Unknown IDs SHALL be listed in `missing`. A request whose IDs are all unknown SHALL fail with `not_found`.

#### Scenario: Marking memories used
- **WHEN** `memi maintenance used <a> <b> <unknown>` runs
- **THEN** it exits 0, `<a>` and `<b>` each have `use_count` 1, `<unknown>` is listed in `missing`, and neither memory's `version` changed

### Requirement: List filters and pages memories

`list` SHALL filter memories by any combination of scopes, kind, topics, entities, entity types, `since`, `until`, consolidation, pinned, state, source and managed source. `scopes` (repeatable `--scope`) SHALL be a union, each searched once, as in recall; a `scope` field SHALL fail with `invalid_argument`. Results SHALL be newest first, or by `order` `oldest` or `last_used`. `limit` SHALL be 1 to 100 (default 20), paged by `next_cursor`. By default only live memories SHALL be listed.

#### Scenario: Unconsolidated memories, oldest first
- **WHEN** three memories are remembered, one of them is consolidated, and `memi query --unconsolidated --order oldest` runs
- **THEN** the two unconsolidated memories are returned in creation order

#### Scenario: Cursor pages through results
- **WHEN** 30 memories exist and `memi query --limit 20` runs, then again with the returned `next_cursor`
- **THEN** the two pages together contain all 30 memories once, and the second page has no `next_cursor`

#### Scenario: List takes the union of several scopes
- **WHEN** scopes `project:demo`, `fleet:a` and `global` each hold one memory, and `memi query --scope project:demo --scope fleet:a` and `memory_query` with `{"scopes":["project:demo","fleet:a"]}` run
- **THEN** both return the memories of `project:demo` and `fleet:a`, newest first, each once, and not the one of `global`

#### Scenario: Single scope field is refused
- **WHEN** `memory_query` is called with `{"scope":"project:demo"}`
- **THEN** the call fails with error code `invalid_argument` naming `scopes`

### Requirement: Stale memories can be listed

A memory's last use SHALL be the latest of its creation, last update, last access and last explicit use; recall appearances count only when `recall_counts_as_use` is set. `list --stale <duration>` SHALL return the memories whose last use is older than that duration. `list --order last_used` SHALL order by last use, most recent first.

#### Scenario: Stale memories
- **WHEN** a memory was created 120 days ago and never touched, another was created 120 days ago and fetched yesterday, and `memi query --stale 90d` runs
- **THEN** only the first memory is returned

### Requirement: Topic and entity filters match normalized terms

memi SHALL store topics and entities as given, entities in canonical form. It SHALL match topics by a normalized form: lowercased, then stemmed with the English Snowball stemmer. A topic filter value SHALL match any stored topic with the same normalized form. Entity filters SHALL match as memory-graph specifies, without stemming. A list of filter values SHALL match memories having at least one of them.

#### Scenario: Inflected filter matches
- **WHEN** a memory has topic `Configuration` and `memi query --topic configuring` runs
- **THEN** the memory is returned, still with topic `Configuration`

### Requirement: Update changes a memory in place

`update` SHALL change any field that remember accepts, except the scope, and `kind` SHALL never become or stop being `insight`. Every change SHALL increment `version` and set `updated_at`. A change to the text or summary SHALL put the memory's embedding back to `pending`. When `expected_version` is given and differs from the stored version, `update` SHALL fail with `conflict` and change nothing.

#### Scenario: Text change requires re-embedding
- **WHEN** `memi write --id <id> "Staging is Postgres 17"` runs on a memory at version 1
- **THEN** the memory has `version` 2, the new text, and `embedding.state` `pending`

#### Scenario: Importance change keeps the embedding
- **WHEN** only `--importance 0.9` is updated on an embedded memory
- **THEN** `embedding.state` stays `embedded`

#### Scenario: Stale version is refused
- **WHEN** `memi write --id <id> --expected-version 1 --summary "y"` runs on a memory at version 2
- **THEN** memi exits 3 with error code `conflict`, and the memory is unchanged

### Requirement: History keeps previous versions

Before every update, memi SHALL save the memory's previous version. `history` SHALL return all saved versions, newest first. Each version SHALL have its version number, the fields it had, and the time it was replaced. Purging a memory SHALL delete its history.

#### Scenario: History shows the previous text
- **WHEN** a memory's text changes from "A" to "B" and `memi history <id>` runs
- **THEN** the result contains version 1 with text "A", and the current memory has version 2 with text "B"

### Requirement: Supersede replaces a memory with a corrected one

`supersede <id>` SHALL create a new memory, in the old memory's scope unless given, from the same fields as remember. Kind, importance, topics, entities, source, connections, metadata and pinned that the call does not set SHALL be copied from the old memory, unchecked by the vocabularies; `expires_at` SHALL not be copied; the summary follows the new text unless given. It SHALL link the new memory to the old with `supersedes`, mark the old `superseded`, readable by `get`, and return both.

#### Scenario: Fact is corrected
- **WHEN** `memi write --supersede <old> "User lives in Paris"` runs on the memory "User lives in Berlin"
- **THEN** a new live memory exists with a `supersedes` link to `<old>`, and `<old>` has `state` `superseded`

#### Scenario: Superseded memory cannot be superseded again
- **WHEN** `memi write --supersede <old>` runs a second time
- **THEN** memi exits 3 with error code `invalid_state`, naming the memory that superseded it

#### Scenario: Replacement inherits unset fields
- **WHEN** `<old>` "User lives in Berlin" has kind `fact`, importance 0.8, topic `housing`, entity `person:alex`, source `chat`, a connection, metadata `{"k":"v"}`, pinned true and an `expires_at`, and `memi write --supersede <old> --importance 0.3 "User lives in Paris"` runs
- **THEN** the new memory has kind `fact`, importance 0.3, topic `housing`, entity `person:alex`, source `chat`, the same connection, metadata `{"k":"v"}`, pinned true, `expires_at` null and summary "User lives in Paris"

#### Scenario: Supersede keeps legacy entities
- **WHEN** a migrated memory still has the entity `Node1`, and `memi write --supersede <id> "x"` runs
- **THEN** memi exits 0, and the new memory has the entity `Node1`

### Requirement: Invalidate marks a memory as no longer true

`invalidate` SHALL set `state` `invalidated` and `invalidated_at` on up to 100 live memories, with an optional reason, without creating a replacement. `restore` SHALL return an invalidated memory to `live` and clear `invalidated_at`.

#### Scenario: Invalidate and restore
- **WHEN** `memi maintenance invalidate <id> --reason "API removed"` runs, then `memi maintenance restore <id>`
- **THEN** after the first command the memory has `state` `invalidated` and the reason, and after the second it has `state` `live`

### Requirement: Pinned memories are marked for always-on context

A memory SHALL be pinned by setting `pinned` true when remembering or updating it. Pinning SHALL change no other field. Context briefings and ranking use the pin, as specified by memory-retrieval.

#### Scenario: Pin through update
- **WHEN** `memi write --id <id> --pin` runs
- **THEN** the memory has `pinned` true and an incremented `version`

### Requirement: Links connect memories

`link add <from> <to> --relation <r>` SHALL create a directed link between two memories, or a relation with an entity end as memory-graph specifies. `<r>` SHALL be a relation in effect for the link's scope (memory-vocabularies). The relations `derived_from` and `supersedes` SHALL be created only by consolidate, supersede and import. Adding an existing link SHALL be a no-op, and `link remove` SHALL delete one.

#### Scenario: Link appears on both ends
- **WHEN** `memi link add <a> <b> --relation contradicts` runs
- **THEN** `memi get <a>` lists an outgoing `contradicts` link to `<b>`, and `memi get <b>` lists the incoming link from `<a>`

#### Scenario: Reserved relation is refused
- **WHEN** `memi link add <a> <b> --relation derived_from` runs
- **THEN** memi exits 1 with error code `invalid_argument`

#### Scenario: Link keeps its shape after the migration
- **WHEN** a schema 1 store with a `related` link from `<a>` to `<b>` is migrated and `memi get <a>` runs
- **THEN** `links.outgoing` holds one item with `from` `<a>`, `to` `<b>`, `relation` `related` and the original `created_at`

### Requirement: Consolidate creates an insight from source memories

`consolidate` SHALL take 1 to 100 source IDs, a `summary` and an `insight`, plus optional `connections`, `topics`, `entities`, `importance` and `pinned`. It SHALL create an `insight` memory whose text is the insight. It SHALL link that memory to each source with relation `derived_from`. It SHALL set `consolidated_at` on each source that had none.

#### Scenario: Consolidation marks sources
- **WHEN** `memi maintenance consolidate --source <a> --source <b> --summary "Prefs" --insight "User prefers terse output"` runs
- **THEN** a memory with `kind` `insight` exists with `derived_from` links to `<a>` and `<b>`, and both sources have a non-null `consolidated_at`

#### Scenario: Insights can be consolidated again
- **WHEN** two insights are given as sources to a further consolidation
- **THEN** the new insight links to both with `derived_from`

### Requirement: Idempotency keys make consolidate repeatable

When `consolidate` has an `idempotency_key` and the target scope already has an insight with that key, memi SHALL create nothing and SHALL return the existing insight with `created` false.

#### Scenario: Retried consolidation
- **WHEN** `memi maintenance consolidate --key weekly-1 --source <a> --source <b> --summary s --insight i` runs twice
- **THEN** the second call returns the first insight's `id` with `created` false, and only one insight exists

### Requirement: Consolidation is atomic and checked

Every source of a consolidation SHALL exist, be live, and be in the insight's scope. The insight's scope is the sources' common scope unless one is given. When any source fails these checks, consolidate SHALL fail with `invalid_argument`, list each offending ID and why, and write nothing.

#### Scenario: Unknown source aborts the consolidation
- **WHEN** `memi maintenance consolidate --source <a> --source <unknown> --summary s --insight i` runs
- **THEN** memi exits 1 naming `<unknown>` as `not_found`, no insight is created, and `<a>` stays unconsolidated

#### Scenario: Sources from another scope are refused
- **WHEN** the sources belong to scopes `a` and `b`
- **THEN** consolidate fails with `invalid_argument` naming the scope mismatch, and writes nothing

### Requirement: Statistics describe each scope

`stats` SHALL return totals and per-scope counts for one scope, a scope pattern, or every scope:
- memories per state and per kind;
- unconsolidated memories, insights and pinned memories;
- the latest memory and insight times;
- embedding coverage: embedded, pending and failed;
- memories never accessed or marked used.

Forgotten memories SHALL count only in the `forgotten` state count. A scope with no memory but forgotten ones SHALL be left out of the per-scope counts unless named literally.

#### Scenario: Scope counts
- **WHEN** a scope holds three live notes, two of them consolidated into one insight, and `memi stats --scope s` runs
- **THEN** the result reports 4 live memories, 1 unconsolidated, 1 insight, and a `latest_insight_at` equal to the insight's `created_at`

#### Scenario: Forgotten memories count only as forgotten
- **WHEN** scope `s` holds two embedded live notes and one embedded, pinned, never-used fact that is then forgotten, and `memi stats` runs
- **THEN** the totals and `s` report `total` 2, `states.forgotten` 1, `kinds.note` 2, `kinds.fact` 0, `unconsolidated` 2, `pinned` 0, `never_used` 2 and `embedding.embedded` 2

#### Scenario: Forgotten-only scope is left out
- **WHEN** scope `old` holds three memories, all forgotten, scope `s` holds one live memory, and `memi stats` runs
- **THEN** `scopes` has `s` and not `old`, and the totals report `states.forgotten` 3 and `total` 1

#### Scenario: Named forgotten-only scope still reports
- **WHEN** the same store is queried with `memi stats --scope old`
- **THEN** `scopes` has `old` with `states.forgotten` 3 and `total` 0

### Requirement: Scopes can be listed

`scopes` SHALL list every scope that holds at least one live memory, optionally only those with a given prefix. With `all` (`--all`), it SHALL also list scopes whose memories are all superseded, invalidated, expired or inactive, but never a scope holding only forgotten memories. Each scope SHALL have its live memory count and the time of its last change. Memories of an unlisted scope SHALL stay reachable by naming the scope or the memory.

#### Scenario: Prefix filter
- **WHEN** scopes `project:/a`, `project:/b` and `global` exist and `memi catalog --scopes --prefix project:` runs
- **THEN** exactly the two project scopes are returned, each with its count

#### Scenario: Forgotten-only scope is hidden
- **WHEN** scope `old` holds only forgotten memories, scope `kept` holds only superseded ones, and `memi catalog --scopes --all` runs
- **THEN** `kept` is listed with `live` 0 and `old` is not listed, while `memi query --scope old --state forgotten` still returns the memories of `old`

#### Scenario: Scope without live memories is hidden
- **WHEN** scope `kept` holds only superseded memories, scope `s` holds one live memory, and `memi catalog --scopes` and `memory_catalog` with `{}` and with `{"all":true}` run
- **THEN** the first two list `s` and not `kept`, and the third lists both, `kept` with `live` 0, and equals `memi catalog --scopes --all`

### Requirement: An access policy restricts scopes

When the configuration or server flags set allowed scope patterns (an exact scope, or a prefix ending in `*`), every operation that reads or writes a scope outside them SHALL fail with `permission_denied`. It SHALL disclose nothing about that scope. Listings SHALL omit disallowed scopes. An operation that falls back to a default set of scopes SHALL skip its disallowed members (memory-retrieval).

#### Scenario: Disallowed scope is refused
- **WHEN** the policy allows `project:*` and `memi recall --scope global "x"` runs
- **THEN** memi exits 3 with error code `permission_denied`

#### Scenario: Listings hide disallowed scopes
- **WHEN** the same policy applies and `memi catalog --scopes` runs
- **THEN** `global` is not listed

### Requirement: Read-only mode refuses mutations

Read-only mode applies to the whole server when set by its configuration or `memi serve --read-only`, and to one MCP session when set by its profile. In read-only mode, every operation that would change stored memories, links, relations, sources, vocabularies or entities SHALL fail with `read_only`. Reading operations, `used` and usage recording SHALL work unchanged.

#### Scenario: Remember in read-only mode
- **WHEN** read-only mode is configured and `memi write "x"` runs
- **THEN** memi exits 3 with error code `read_only`, and nothing is stored

#### Scenario: Vocabulary and entity changes in read-only mode
- **WHEN** read-only mode is configured and `memi vocab bind software 'project:*'`, `memi entity set host:node1 --name Node1` and `memi vocab show` run
- **THEN** the first two exit 3 with error code `read_only` and change nothing, and the third exits 0

### Requirement: Reads accept scope patterns

The scope arguments of `recall`, `context`, `similar`, `list` and `stats` SHALL accept patterns: `*` matches every scope, and a value ending in `*` matches every scope that starts with the text before the `*`. A pattern SHALL select the existing scopes it matches, and SHALL combine with literal scopes as a union, each scope searched once. A request whose scopes select none SHALL succeed with empty results and SHALL NOT fall back to the default scope.

#### Scenario: Prefix pattern in recall
- **WHEN** scopes `fleet`, `fleet:a`, `fleet:b` and `project:x` each hold a memory matching "backup", and `memi recall --scope 'fleet:*' "backup"` runs
- **THEN** memi exits 0, and results come from `fleet:a` and `fleet:b` only

#### Scenario: Pattern combined with a literal scope
- **WHEN** the same store is searched with `memi recall --scope 'fleet:*' --scope fleet --scope fleet:a "backup"`
- **THEN** results come from `fleet`, `fleet:a` and `fleet:b`, and each memory appears once

#### Scenario: Pattern in list and stats
- **WHEN** `memi query --scope 'fleet:*'` and `memi stats --scope 'fleet:*'` run on the same store
- **THEN** the list holds the live memories of `fleet:a` and `fleet:b` newest first, and the stats `scopes` map has exactly `fleet:a` and `fleet:b`, with totals equal to their sum

#### Scenario: Pattern in context and similar
- **WHEN** the memories are embedded, and `memi context --scope 'fleet:*'` and `memi similar --query "backup" --scope 'fleet:*'` run
- **THEN** every briefing item and every similar result has scope `fleet:a` or `fleet:b`

#### Scenario: Pattern that matches nothing
- **WHEN** the default scope holds memories, and `memi recall --scope 'nope:*' "backup"`, `memi query --scope 'nope:*'` and `memi stats --scope 'nope:*'` run
- **THEN** each exits 0, with no results, an empty `memories` list, and a zero `total` with an empty `scopes` map

#### Scenario: Patterns work over MCP
- **WHEN** an MCP client calls `memory_recall` with `{"scopes":["fleet:*"],"query":"backup"}` and `memory_query` with `{"scopes":["fleet:*"]}`, and `memi recall --scope 'fleet:*' "backup"` and `memi query --scope 'fleet:*'` run on the same store
- **THEN** each tool's `structuredContent` lists the same memory IDs as the matching CLI JSON output

### Requirement: Scope patterns stay inside the access policy

A pattern SHALL select only scopes that the access policy allows, including the narrowing of an MCP profile. A pattern SHALL never fail with `permission_denied`, and its result SHALL be the same whether or not disallowed scopes match it. A literal scope outside the policy SHALL still fail with `permission_denied`, also when combined with patterns.

#### Scenario: Pattern under a narrowing policy
- **WHEN** the policy allows `fleet:a` and `project:*`, scopes `fleet:a`, `fleet:b` and `project:x` hold matching memories, and `memi recall --scope '*' "backup"` runs
- **THEN** memi exits 0, and results come from `fleet:a` and `project:x` only

#### Scenario: Pattern discloses no disallowed scope
- **WHEN** the policy allows `work:*`, and `memi stats --scope 'home:*'` runs once with a memory in scope `home:a` and once on a store without it
- **THEN** both runs exit 0 with the same result: a zero `total` and an empty `scopes` map

#### Scenario: Disallowed literal scope beside a pattern
- **WHEN** the policy allows `work:*` and `memi recall --scope 'work:*' --scope global "x"` runs
- **THEN** memi exits 3 with error code `permission_denied`

#### Scenario: Profile narrows a pattern
- **WHEN** the server has no policy, a configured profile `notes` allows `notes:*`, scopes `notes:a` and `work:a` hold matching memories, and a session with that profile calls `memory_recall` with `{"scopes":["*"],"query":"x"}`
- **THEN** the call succeeds, and every result has scope `notes:a`

### Requirement: Scopes are literal outside read arguments

Only the arguments named in "Reads accept scope patterns" SHALL be patterns. The scope of every write, the default scope (from `MEMI_SCOPE`, `default_scope`, an MCP profile, or a request's `default_scope`), the `scope` argument of MCP prompts, and the scopes of `export`, `purge`, `wait`, `events`, `sources` and `scopes --prefix` SHALL be literal: a trailing `*` there SHALL be part of the scope name.

#### Scenario: Writes take scopes literally
- **WHEN** scope `fleet:a` holds one memory and `memi write --scope 'fleet:*' "x"` runs
- **THEN** the new memory has scope `fleet:*` exactly, and `fleet:a` still holds one memory

#### Scenario: Default scope is literal
- **WHEN** scope `fleet:a` holds a memory matching "backup", and `memi query` and `memi recall "backup"` run with `MEMI_SCOPE='fleet:*'`
- **THEN** both exit 0, and neither returns the memory of `fleet:a`

#### Scenario: Prompt scope is literal
- **WHEN** scope `fleet:a` holds an unconsolidated memory matching "backup", and an MCP client gets prompt `recall_answer` with `{"question":"backup","scope":"fleet:*"}` and prompt `consolidate` with `{"scope":"fleet:*"}`
- **THEN** both calls succeed, and neither message contains the ID of the memory of `fleet:a`

### Requirement: List can filter by literal text

`memi query --text-contains <text>` and `memory_query` with `text_contains` SHALL match a literal substring of the summary or text, folding ASCII case. The `list` request SHALL accept the same `text_contains` field. The predicate SHALL combine with all other filters before sorting and cursor paging; omitting it SHALL leave results unchanged.

#### Scenario: Literal text narrows the ordered list before paging
- **WHEN** a scope contains both matching and nonmatching records, and `memi query --text-contains 'a_b%' --limit 1` is paged with its cursor
- **THEN** only records with the literal substring (including `A_B%`) in summary or text are returned, in order, even when the newest records do not match

### Requirement: Reads report the scopes they searched

`list`, `recall` and `context` results SHALL carry `searched_scopes`, the sorted scopes searched after defaults, patterns and policy, and `warnings`. When no scope was named and no searched scope holds a live memory, `warnings` SHALL hold a `default_scopes_empty` item naming them, and the read SHALL succeed. The text rendering SHALL end with `searched: ` and the names joined by `, `, then a line `warning: <code>: <message>` per warning.

#### Scenario: Searched scopes are reported
- **WHEN** scopes `fleet:a` and `fleet:b` hold memories matching "backup", and `memi query --scope 'fleet:*'`, `memi recall --scope 'fleet:*' "backup"` and `memi context --scope 'fleet:*'` run, each also with `--text`
- **THEN** each JSON result has `searched_scopes` `["fleet:a","fleet:b"]` and empty `warnings`, and each text output ends with the line `searched: fleet:a, fleet:b`

#### Scenario: Empty default scopes warn
- **WHEN** no `MEMI_SCOPE` or default scope is configured, `global` holds no memory, `project:demo` holds one, and `memi query` and `memory_query` with `{}` run
- **THEN** both succeed with empty `memories`, `searched_scopes` `["global"]` and a `warnings` item with code `default_scopes_empty`, and `memi --text list` ends with `searched: global` and a `warning: default_scopes_empty:` line

### Requirement: Cursor boundaries preserve the stored order

For an unchanged result set, following `next_cursor` through `memi query` or `memory_query` SHALL yield each matching ID exactly once, in the same order as an unpaged result, including ties and imported RFC 3339 values with differing fractional precision.

#### Scenario: Imported submicrosecond boundary
- **WHEN** two matching records share `2025-01-01T00:00:00.123456789Z`, another has `.1234567Z` at that second, and callers page with limit 1 for `newest`, `oldest` and `last_used`
- **THEN** each traversal terminates after three rows, with all three IDs distinct and in the requested order

### Requirement: Attribution follows the assertion

`memi write`, `memi write --id`, `memi write --supersede` and `memi maintenance consolidate` and their MCP tools SHALL accept optional `--recorded-by` (opaque nonempty string), `--origin` (`user`, `observed`, `inferred`, `imported`) and RFC 3339 `--observed-at`. JSON uses `recorded_by`, `origin`, `observed_at`. Memory JSON, version snapshots and full `get` text SHALL expose supplied values separately from `source` and creation time. Unset attribution SHALL remain unknown.

#### Scenario: An agent records a user's statement
- **WHEN** `memory_write` stores a preference with `recorded_by:"agent:a"`, `origin:"user"` and an observation time before insertion
- **THEN** `memi get <id> --text` distinguishes the recorder, origin and both times, and the same facts appear in `memory_get` structured content

#### Scenario: Invalid provenance writes nothing
- **WHEN** an unsupported origin or malformed observation time is supplied
- **THEN** the operation fails with `invalid_argument` without changing the memory, its history or events

### Requirement: Supersession explains why knowledge changed

`memi write --supersede` and `memory_write` SHALL accept optional `--change-reason` (`change_reason`) of `changed`, `correction` or `refinement`. The replacement SHALL expose it in JSON and `get` text. Unset reason, new attribution and new references SHALL NOT be copied from the old record. The original, its links and existing inheritance rules for legacy fields SHALL be preserved.

#### Scenario: A correction does not invent an author
- **WHEN** `memi write --supersede <id> --change-reason correction "The service uses port 9001"` corrects an attributed fact with a reference
- **THEN** the replacement links to the old ID, reports `correction`, has unknown recorder and no references, and the old record retains its evidence

#### Scenario: A move is not a correction
- **WHEN** `memory_write` with `change_reason:"changed"` replaces an earlier location
- **THEN** the old location remains readable as superseded and the replacement says `changed` rather than `correction`

### Requirement: References attach to any memory

The four assertion writes SHALL accept `references`, an ordered array of objects with a nonblank opaque `locator` and optional `description`, via CLI `--references` JSON or MCP. Omission on update SHALL preserve attachments; a supplied array replaces them, including `[]` to clear. Memory JSON and full `get` text SHALL show attachments in order. Memi SHALL NOT read, resolve, execute or fetch a locator.

#### Scenario: Bookmark without another object type
- **WHEN** `memi write --references '[{"locator":"archive://manuals/a","description":"Service manual"}]' "Manual for the workshop pump"` runs
- **THEN** a linkable note is returned, `memory_get` shows its attachment and no resource is fetched

#### Scenario: Edits retain historical evidence
- **WHEN** `memory_write` changes a fact's attribution and clears its references with the current `expected_version`
- **THEN** history preserves the original references and recorder, the current version advances without re-embedding, and retrying against the stale version fails with `conflict`

#### Scenario: Invalid attachment rejects a whole batch of attachments
- **WHEN** one attachment is valid and another locator is blank in a single `memory_write` request
- **THEN** `invalid_argument` is returned and no memory or attachment is created

### Requirement: References can be found without crossing scope boundaries

`memi query --reference <locator>` and `memory_query` with `reference` SHALL select memories containing that exact locator under the normal scope, state and paging rules. Descriptions SHALL belong to individual attachments. Purge SHALL remove a record's attachments and their history without losing evidence on any other record.

#### Scenario: Shared and relative references
- **WHEN** two notes in `a` and one in `b` refer to `notes/manual.md` with distinct descriptions and `memi query --scope a --reference notes/manual.md` runs
- **THEN** only the two `a` notes appear with their own descriptions; purging one leaves the other findable and reveals nothing from `b`

### Requirement: Scopes have optional descriptions

`memi maintenance describe-scope <name> --description <text>` and admin `memory_describe_scope` with `name` and `description` SHALL set an existing literal scope's description, with an empty string clearing it. `memi catalog --scopes` and `memory_catalog` SHALL include `description` or null for visible scopes without changing selection or counts. Scope policy and read-only restrictions SHALL apply.

#### Scenario: Discover what a scope contains
- **WHEN** an admin sets the description of `docs` to "Service manuals" and then clears it
- **THEN** `memory_catalog` reports that text and then null; neither change creates a memory

#### Scenario: Scope description is not a scope creator
- **WHEN** an admin describes an unknown allowed scope or attempts a change on a read-only server
- **THEN** the calls fail with `not_found` and `read_only` respectively, and no scope is created

### Requirement: Ownership is distinct from evidence

`authority` SHALL default to `local`. An explicit `external` assertion SHALL identify its authoritative locator in `references`. Other attachments alone SHALL NOT confer external authority. Results SHALL distinguish a stored observation from verification of external state. Writing or querying such a memory SHALL NOT fetch or modify any resource or override managed-source protections.

#### Scenario: A bookmark is not a synchronized task
- **WHEN** one local promise has a supporting reference and another is recorded with `authority:"external"` and `authority_locator` naming an attached issue
- **THEN** only the second is marked externally authoritative in query and get, and neither write triggers any remote access
