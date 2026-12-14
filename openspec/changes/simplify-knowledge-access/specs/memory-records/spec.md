## MODIFIED Requirements

### Requirement: Remember stores a memory

A targetless `memi write` SHALL accept authored text and existing optional fields (summary, source, kind, entities, topics, connections, importance, pinned, ttl or expires_at, metadata, provenance and references). Typed writes follow typed-memory. Return after durable commit, with `created:true` on creation. Untyped summary defaults to text truncated to 200 characters with ellipsis, source to surface (`cli` or `mcp:<client>`).

#### Scenario: Minimal remember
- **WHEN** `memi write "The staging database is Postgres 16"` runs
- **THEN** exit is 0, `ok` and `created` are true, importance is 0.5, kind is `note` and summary equals text

#### Scenario: Long text gets a truncated summary
- **WHEN** a 500-character untyped body is written without a summary
- **THEN** its summary is the first 200 characters followed by an ellipsis

#### Scenario: Text from standard input
- **WHEN** `memi write -` runs with text on standard input
- **THEN** the stored text equals standard input with its trailing newline removed

### Requirement: Update changes a memory in place

`memi write --id <id>` SHALL patch an existing memory except its scope. It SHALL NOT change a kind to or from reserved `insight`. Every change SHALL increment `version`, set `updated_at` and retain history. Changed embedding inputs SHALL return to `pending`. A mismatched `expected_version` SHALL fail with `conflict` and change nothing. Structured patches and formalization follow typed-memory.

#### Scenario: Text change requires re-embedding
- **WHEN** a patch changes an embedded version 1 body's text
- **THEN** version is 2 and `embedding.state` is `pending`

#### Scenario: Importance change keeps the embedding
- **WHEN** only importance is updated on an embedded record
- **THEN** `embedding.state` stays `embedded`

#### Scenario: Stale version is refused
- **WHEN** `memi write --id <id> --expected-version 1 --summary y` targets version 2
- **THEN** exit is 3 with `conflict` and the memory is unchanged

### Requirement: Supersede replaces a memory with a corrected one

`memi write --supersede <id>` SHALL create a new live memory linked by `supersedes`, mark the old one superseded, and return `memory` and `previous`. Inherit omitted scope, kind, importance, topics, explicit entities, source, connections, metadata and pin. Do not copy expiry, attribution, references or change reason. For typed replacements inherit the type and unchanged fields, revalidate in the target scope and regenerate derived content. Respect `expected_version`.

#### Scenario: Fact is corrected
- **WHEN** `memi write --supersede <old> "User lives in Paris"` replaces "User lives in Berlin"
- **THEN** the new ID points to the still-readable old ID, whose state is `superseded`

#### Scenario: Superseded memory cannot be superseded again
- **WHEN** `memory_write` targets an already superseded ID for replacement
- **THEN** the result is `invalid_state` naming the visible successor and no second replacement is created

#### Scenario: Replacement inherits unset fields
- **WHEN** a pinned fact with topics, entities, metadata and expiry is replaced with new text and importance 0.3
- **THEN** pin, kind, topics, explicit entities and metadata survive, expiry is null, summary follows the new text and importance is 0.3

#### Scenario: Supersede keeps legacy entities
- **WHEN** a replacement omits explicit entities on a migrated note containing `Node1`
- **THEN** the unchanged legacy string is retained without revalidation

### Requirement: List filters and pages memories

`memi query` and `memory_query` SHALL replace list. Preserve scopes, kind, topic, entity, entity type, created dates, consolidation, pinned, state, source, managed source, text, staleness, references, support and duplicate filters. Search the union of `scopes` once; reject singular `scope`. Default to the literal default scope, live records, newest first. Support oldest and last_used. Return flat `items`, `searched_scopes`, warnings and `next_cursor` with limit 1 to 100, default 20.

#### Scenario: Unconsolidated memories, oldest first
- **WHEN** one of three notes has been consolidated and `memi query --unconsolidated --order oldest` runs
- **THEN** the two unconsolidated notes are returned in creation order

#### Scenario: Cursor pages through results
- **WHEN** 30 records match `memi query --limit 20` and a second call uses `next_cursor`
- **THEN** the pages contain 30 unique IDs and the second has no next cursor

#### Scenario: List takes the union of several scopes
- **WHEN** `memi query --scope a --scope b` and `memory_query` with `{"scopes":["a","b"]}` run
- **THEN** both return only matching records from those scopes, newest first, once each

#### Scenario: Single scope field is refused
- **WHEN** `memory_query` receives `{"scope":"a"}`
- **THEN** the result is `invalid_argument` naming `scopes`
