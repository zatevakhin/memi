## MODIFIED Requirements

### Requirement: Memory kinds classify memories

`kind` SHALL be a kind active in the literal write scope, default `note` for free text and the declared kind for typed records. Kinds MAY exist without a corresponding type. Core `insight` creation remains reserved for consolidation. Query, recall and stats SHALL handle installed kinds without a fixed client enumeration. Evidence, not an arbitrary custom kind name, determines derived support.

#### Scenario: Kind is stored and filterable
- **WHEN** a preference and a default note are written
- **THEN** `memi query --kind preference` returns only the former

#### Scenario: Add meaning without a schema
- **WHEN** a package defines `intention` and `memi write --kind intention "Visit the coast"` runs in a bound scope
- **THEN** it stores an untyped intention, appears in its kind count and remains searchable alongside plain notes; unbound writes reject the unknown kind

### Requirement: Memories have one JSON representation

Full memory JSON SHALL include `id`, `scope`, `kind`, `summary`, `text`, `source`, `entities`, `topics`, `connections`, `importance`, `pinned`, `state`, `version`, `metadata`, `managed`, `embedding`, `usage`, `type`, `fields`, `validation`, `rendered_text` and `authority`. Existing attribution, references and timestamps remain; timestamps are RFC 3339 UTC or null. Typed records SHALL identify their package revision. Compact results MAY omit bodies.

#### Scenario: Fields are present on a fresh memory
- **WHEN** `memi write "Deploys run on Fridays"` succeeds
- **THEN** kind is `note`, state `live`, version 1, pinned false, consolidated time null, creation time present, usage zero, type null, fields empty and validation `untyped`

#### Scenario: State reflects the lifecycle
- **WHEN** a memory has been invalidated
- **THEN** `memi get <id>` shows state `invalidated` and non-null `invalidated_at` independently of validation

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

### Requirement: Exact duplicates are not stored twice

An untyped create whose trimmed text matches a live untyped memory in the same scope SHALL reuse it with `created:false`, `reason:exact_duplicate` and `differences`, unless `allow_duplicate` is set. Typed creates SHALL use their declared behavior, not text equality. Explicit retry keys take precedence over either rule.

#### Scenario: Duplicate text is folded
- **WHEN** `memi write "Uses pnpm"` runs twice in one scope
- **THEN** the second reports the original ID, `created:false`, `exact_duplicate` and empty differences

#### Scenario: Duplicates can be forced
- **WHEN** the second call adds `--allow-duplicate`
- **THEN** a second record is created

## ADDED Requirements

### Requirement: Ownership is distinct from evidence

`authority` SHALL default to `local`. An explicit `external` assertion SHALL identify its authoritative locator in `references`. Other attachments alone SHALL NOT confer external authority. Results SHALL distinguish a stored observation from verification of external state. Writing or querying such a memory SHALL NOT fetch or modify any resource or override managed-source protections.

#### Scenario: A bookmark is not a synchronized task
- **WHEN** one local promise has a supporting reference and another is recorded with `authority:"external"` and `authority_locator` naming an attached issue
- **THEN** only the second is marked externally authoritative in query and get, and neither write triggers any remote access
