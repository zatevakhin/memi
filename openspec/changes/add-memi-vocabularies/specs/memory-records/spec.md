## MODIFIED Requirements

### Requirement: Remember validates its input

`remember` SHALL reject the whole request with `invalid_argument` and store nothing in these cases:
- the text is empty or longer than the configured maximum (default 256 KiB);
- importance is outside 0.0 to 1.0;
- `kind` is unknown, or is `insight`;
- there are more than 32 topics or more than 32 entities, or one of them is longer than 128 characters;
- `metadata` is not a JSON object of at most 16 KiB;
- an entity breaks the vocabularies in effect for the scope (memory-vocabularies).

#### Scenario: Importance out of range
- **WHEN** `memi remember --importance 1.5 "x"` runs
- **THEN** memi exits 1 with error code `invalid_argument`, and `memi stats` shows no new memory

#### Scenario: Insight kind is reserved
- **WHEN** `memi remember --kind insight "x"` runs
- **THEN** memi exits 1 with error code `invalid_argument` naming `kind`

#### Scenario: Entity outside the vocabulary is rejected
- **WHEN** `memi remember --scope global --entity mr:demo!1 "x"` runs while no vocabulary defining `mr` is bound to `global`
- **THEN** memi exits 1 with error code `invalid_argument` naming `entity_type_unknown`, and `memi stats` shows no new memory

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

### Requirement: Topic and entity filters match normalized terms

memi SHALL store topics and entities as given, entities in canonical form. It SHALL match topics by a normalized form: lowercased, then stemmed with the English Snowball stemmer. A topic filter value SHALL match any stored topic with the same normalized form. Entity filters SHALL match as memory-graph specifies, without stemming. A list of filter values SHALL match memories having at least one of them.

#### Scenario: Inflected filter matches
- **WHEN** a memory has topic `Configuration` and `memi list --topic configuring` runs
- **THEN** the memory is returned, still with topic `Configuration`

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

### Requirement: Read-only mode refuses mutations

Read-only mode applies to the whole server when set by its configuration or `memi serve --read-only`, and to one MCP session when set by its profile. In read-only mode, every operation that would change stored memories, links, relations, sources, vocabularies or entities SHALL fail with `read_only`. Reading operations, `used` and usage recording SHALL work unchanged.

#### Scenario: Remember in read-only mode
- **WHEN** read-only mode is configured and `memi remember "x"` runs
- **THEN** memi exits 3 with error code `read_only`, and nothing is stored

#### Scenario: Vocabulary and entity changes in read-only mode
- **WHEN** read-only mode is configured and `memi vocab bind software 'project:*'`, `memi entity set host:node1 --name Node1` and `memi vocab show` run
- **THEN** the first two exit 3 with error code `read_only` and change nothing, and the third exits 0

### Requirement: List filters and pages memories

`list` SHALL filter memories by any combination of scopes, kind, topics, entities, entity types, `since`, `until`, consolidation, pinned, state, source and managed source. `scopes` (repeatable `--scope`) SHALL be a union, each searched once, as in recall; a `scope` field SHALL fail with `invalid_argument`. Results SHALL be newest first, or by `order` `oldest` or `last_used`. `limit` SHALL be 1 to 100 (default 20), paged by `next_cursor`. By default only live memories SHALL be listed.

#### Scenario: Unconsolidated memories, oldest first
- **WHEN** three memories are remembered, one of them is consolidated, and `memi list --unconsolidated --order oldest` runs
- **THEN** the two unconsolidated memories are returned in creation order

#### Scenario: Cursor pages through results
- **WHEN** 30 memories exist and `memi list --limit 20` runs, then again with the returned `next_cursor`
- **THEN** the two pages together contain all 30 memories once, and the second page has no `next_cursor`

#### Scenario: List takes the union of several scopes
- **WHEN** scopes `project:demo`, `fleet:a` and `global` each hold one memory, and `memi list --scope project:demo --scope fleet:a` and `memory_list` with `{"scopes":["project:demo","fleet:a"]}` run
- **THEN** both return the memories of `project:demo` and `fleet:a`, newest first, each once, and not the one of `global`

#### Scenario: Single scope field is refused
- **WHEN** `memory_list` is called with `{"scope":"project:demo"}`
- **THEN** the call fails with error code `invalid_argument` naming `scopes`

### Requirement: Supersede replaces a memory with a corrected one

`supersede <id>` SHALL create a new memory, in the old memory's scope unless given, from the same fields as remember. Kind, importance, topics, entities, source, connections, metadata and pinned that the call does not set SHALL be copied from the old memory, unchecked by the vocabularies; `expires_at` SHALL not be copied; the summary follows the new text unless given. It SHALL link the new memory to the old with `supersedes`, mark the old `superseded`, readable by `get`, and return both.

#### Scenario: Fact is corrected
- **WHEN** `memi supersede <old> "User lives in Paris"` runs on the memory "User lives in Berlin"
- **THEN** a new live memory exists with a `supersedes` link to `<old>`, and `<old>` has `state` `superseded`

#### Scenario: Superseded memory cannot be superseded again
- **WHEN** `memi supersede <old>` runs a second time
- **THEN** memi exits 3 with error code `invalid_state`, naming the memory that superseded it

#### Scenario: Replacement inherits unset fields
- **WHEN** `<old>` "User lives in Berlin" has kind `fact`, importance 0.8, topic `housing`, entity `person:alex`, source `chat`, a connection, metadata `{"k":"v"}`, pinned true and an `expires_at`, and `memi supersede <old> --importance 0.3 "User lives in Paris"` runs
- **THEN** the new memory has kind `fact`, importance 0.3, topic `housing`, entity `person:alex`, source `chat`, the same connection, metadata `{"k":"v"}`, pinned true, `expires_at` null and summary "User lives in Paris"

#### Scenario: Supersede keeps legacy entities
- **WHEN** a migrated memory still has the entity `Node1`, and `memi supersede <id> "x"` runs
- **THEN** memi exits 0, and the new memory has the entity `Node1`

### Requirement: Scopes can be listed

`scopes` SHALL list every scope that holds at least one live memory, optionally only those with a given prefix. With `all` (`--all`), it SHALL also list scopes whose memories are all superseded, invalidated, expired or inactive, but never a scope holding only forgotten memories. Each scope SHALL have its live memory count and the time of its last change. Memories of an unlisted scope SHALL stay reachable by naming the scope or the memory.

#### Scenario: Prefix filter
- **WHEN** scopes `project:/a`, `project:/b` and `global` exist and `memi scopes --prefix project:` runs
- **THEN** exactly the two project scopes are returned, each with its count

#### Scenario: Forgotten-only scope is hidden
- **WHEN** scope `old` holds only forgotten memories, scope `kept` holds only superseded ones, and `memi scopes --all` runs
- **THEN** `kept` is listed with `live` 0 and `old` is not listed, while `memi list --scope old --state forgotten` still returns the memories of `old`

#### Scenario: Scope without live memories is hidden
- **WHEN** scope `kept` holds only superseded memories, scope `s` holds one live memory, and `memi scopes` and `memory_scopes` with `{}` and with `{"all":true}` run
- **THEN** the first two list `s` and not `kept`, and the third lists both, `kept` with `live` 0, and equals `memi scopes --all`

### Requirement: Reads accept scope patterns

The scope arguments of `recall`, `context`, `similar`, `list` and `stats` SHALL accept patterns: `*` matches every scope, and a value ending in `*` matches every scope that starts with the text before the `*`. A pattern SHALL select the existing scopes it matches, and SHALL combine with literal scopes as a union, each scope searched once. A request whose scopes select none SHALL succeed with empty results and SHALL NOT fall back to the default scope.

#### Scenario: Prefix pattern in recall
- **WHEN** scopes `fleet`, `fleet:a`, `fleet:b` and `project:x` each hold a memory matching "backup", and `memi recall --scope 'fleet:*' "backup"` runs
- **THEN** memi exits 0, and results come from `fleet:a` and `fleet:b` only

#### Scenario: Pattern combined with a literal scope
- **WHEN** the same store is searched with `memi recall --scope 'fleet:*' --scope fleet --scope fleet:a "backup"`
- **THEN** results come from `fleet`, `fleet:a` and `fleet:b`, and each memory appears once

#### Scenario: Pattern in list and stats
- **WHEN** `memi list --scope 'fleet:*'` and `memi stats --scope 'fleet:*'` run on the same store
- **THEN** the list holds the live memories of `fleet:a` and `fleet:b` newest first, and the stats `scopes` map has exactly `fleet:a` and `fleet:b`, with totals equal to their sum

#### Scenario: Pattern in context and similar
- **WHEN** the memories are embedded, and `memi context --scope 'fleet:*'` and `memi similar --query "backup" --scope 'fleet:*'` run
- **THEN** every briefing item and every similar result has scope `fleet:a` or `fleet:b`

#### Scenario: Pattern that matches nothing
- **WHEN** the default scope holds memories, and `memi recall --scope 'nope:*' "backup"`, `memi list --scope 'nope:*'` and `memi stats --scope 'nope:*'` run
- **THEN** each exits 0, with no results, an empty `memories` list, and a zero `total` with an empty `scopes` map

#### Scenario: Patterns work over MCP
- **WHEN** an MCP client calls `memory_recall` with `{"scopes":["fleet:*"],"query":"backup"}` and `memory_list` with `{"scopes":["fleet:*"]}`, and `memi recall --scope 'fleet:*' "backup"` and `memi list --scope 'fleet:*'` run on the same store
- **THEN** each tool's `structuredContent` lists the same memory IDs as the matching CLI JSON output

## ADDED Requirements

### Requirement: Reads report the scopes they searched

`list`, `recall` and `context` results SHALL carry `searched_scopes`, the sorted scopes searched after defaults, patterns and policy, and `warnings`. When no scope was named and no searched scope holds a live memory, `warnings` SHALL hold a `default_scopes_empty` item naming them, and the read SHALL succeed. The text rendering SHALL end with `searched: ` and the names joined by `, `, then a line `warning: <code>: <message>` per warning.

#### Scenario: Searched scopes are reported
- **WHEN** scopes `fleet:a` and `fleet:b` hold memories matching "backup", and `memi list --scope 'fleet:*'`, `memi recall --scope 'fleet:*' "backup"` and `memi context --scope 'fleet:*'` run, each also with `--text`
- **THEN** each JSON result has `searched_scopes` `["fleet:a","fleet:b"]` and empty `warnings`, and each text output ends with the line `searched: fleet:a, fleet:b`

#### Scenario: Empty default scopes warn
- **WHEN** no `MEMI_SCOPE` or default scope is configured, `global` holds no memory, `project:demo` holds one, and `memi list` and `memory_list` with `{}` run
- **THEN** both succeed with empty `memories`, `searched_scopes` `["global"]` and a `warnings` item with code `default_scopes_empty`, and `memi --text list` ends with `searched: global` and a `warning: default_scopes_empty:` line
