## MODIFIED Requirements

### Requirement: Invalid documents are reported without stopping the sync

A document that cannot be read or parsed, that has neither body nor `content`, or whose frontmatter `entities` break the vocabularies in effect, SHALL be skipped with an error diagnostic naming its file and, for entities, the rule. A document with an unsupported importance SHALL be synced with importance 0.5 and a warning. Every other document SHALL still be synced. The exit status SHALL be 0 when no document was skipped, and 3 otherwise.

#### Scenario: One broken file
- **WHEN** a directory holds two valid documents and one with unterminated frontmatter
- **THEN** both valid documents are synced, the result lists an error diagnostic for the broken file, and memi exits 3

#### Scenario: Unsupported importance
- **WHEN** a document has `importance: sky-high`
- **THEN** its memory has importance 0.5, and the result has a warning naming the file and value

#### Scenario: Document with an invalid entity
- **WHEN** `style.md` was synced, then is edited to have `entities: [Node1]` and the directory is synced again
- **THEN** the result has an error diagnostic naming `style.md` and `entity_untyped`, its memory keeps its previous version and stays live, and memi exits 3

### Requirement: Export writes portable JSONL

`export` SHALL write NDJSON: a header with format `memi-export`, format version 2, export time and schema version, then one record per vocabulary, binding, scope, curated entity, memory, version and relation of the selected scopes. Records SHALL keep IDs, timestamps, lifecycle fields and managed-source keys. It SHALL include forgotten memories only with `include_forgotten`, and vectors only with `include_vectors`, with the embedding configuration that made them.

#### Scenario: Export round-trips through import
- **WHEN** a scope is exported, a new store imports the file, and both stores are exported again
- **THEN** the two exports are equal apart from their header time

#### Scenario: Export to standard output or a file
- **WHEN** `memi export --scope s > a.jsonl` runs, then `memi export --scope s --out b.jsonl`
- **THEN** both are streamed from the server and written by the CLI, and the two files are equal apart from their header time

#### Scenario: Export holds vocabularies, entities and relations
- **WHEN** `software` is bound to `project:*`, `host:node1` is curated with an alias, a memory in `project:a` mentions it and has an `about` relation to it, and `memi export --scope project:a` runs
- **THEN** the file has header version 2 and schema 2, `vocabulary` and `binding` records for `software`, an `entity` record for `host:node1` with its alias, a `relation` record naming the entity by key, and no `link` record

### Requirement: Import restores an export

`import` SHALL read an export from standard input or from `--in FILE`, and send it through the connection in batches. It SHALL accept only the current format version and schema, refusing others with `invalid_argument` before writing. It SHALL keep IDs and timestamps. For an ID that already exists, `on_conflict` SHALL decide: `skip`, the default, or `replace`. The result SHALL count memories imported, skipped and replaced, and list in `rejected` each record refused by the vocabularies.

#### Scenario: Re-import skips existing memories
- **WHEN** the same export is imported twice
- **THEN** the second result reports every memory as skipped, and no memory is duplicated

#### Scenario: Older export format is refused
- **WHEN** an export with header format version 1 and schema 1, holding a memory and a `link` record, is imported
- **THEN** memi exits 1 with error code `invalid_argument` naming the version, and `memi stats` shows no new memory

#### Scenario: Violating records are refused
- **WHEN** an export holds a memory with entity `Node1`, a valid memory, and a relation from the first to the second, and is imported
- **THEN** the valid memory is imported, `rejected` lists the first memory with `entity_untyped` and the relation with `end_rejected`, and memi exits 3
