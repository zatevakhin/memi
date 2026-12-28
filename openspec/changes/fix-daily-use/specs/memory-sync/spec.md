## MODIFIED Requirements

### Requirement: Import restores an export

`import` SHALL read an export from standard input or from `--in FILE`, and send it through the connection in batches. It SHALL accept only the current format version and schema, refusing others with `invalid_argument` before writing. It SHALL keep IDs and timestamps. For an ID that already exists, `on_conflict` SHALL decide: `skip`, the default, or `replace`. The result SHALL count memories imported, skipped and replaced, report the number of noncurrent memories successfully imported as `historical`, and list in `rejected` each record refused by the vocabularies.

Import into an empty store SHALL preserve all exported noncurrent memories (superseded, invalidated, inactive, forgotten and expired), their version snapshots, and their exported explicit relations, including legacy untyped entity keys on memories and relation endpoints. Current vocabulary rules SHALL NOT discard this historical data. Scope and structural checks, current-record validation and identity ownership SHALL remain unchanged. A subsequent restore SHALL have the same outcome as on the original store under the same conditions, including any refusal.

#### Scenario: Historical memories survive a backup round trip
- **WHEN** a store with each noncurrent state, version snapshots, legacy untyped entity keys and explicit relations touching historical records is exported (including forgotten records), imported into an empty store and exported again with the same selection
- **THEN** the import counts the noncurrent memories with none rejected, the exports agree apart from header time and documented vector or projection behavior, and restoring a forgotten or invalidated record has the same outcome in each store

#### Scenario: Re-import skips existing memories
- **WHEN** the same export is imported twice
- **THEN** the second result reports every memory as skipped, and no memory is duplicated

#### Scenario: Older export format is refused
- **WHEN** an export with header format version 1 and schema 1, holding a memory and a `link` record, is imported
- **THEN** memi exits 1 with error code `invalid_argument` naming the version, and `memi stats` shows no new memory

#### Scenario: Violating records are refused
- **WHEN** an export holds a current memory with entity `Node1`, a valid memory, and a relation from the first to the second, and is imported
- **THEN** the valid memory is imported, `rejected` lists the first memory with `entity_untyped` and the relation with `end_rejected`, and memi exits 3
