## MODIFIED Requirements

### Requirement: Export writes portable JSONL

`export` SHALL write NDJSON with a `memi-export` header, format version 3, export time and schema 3, then vocabulary, binding, scope, curated entity, memory, version and relation records of the selected scopes. Preserve IDs, timestamps, lifecycle fields, managed keys, descriptions, attribution, change reasons, attachments and derivation baselines. Include forgotten memories only with `include_forgotten` and vectors with their embedding configuration only with `include_vectors`.

#### Scenario: Export round-trips through import
- **WHEN** a scope with a description, an attributed fact, historical and current attachments, and an insight with an edited source is exported, imported into a fresh store and exported again
- **THEN** both exports are equal apart from header time and the restored insight still needs review

#### Scenario: Export to standard output or a file
- **WHEN** `memi export --scope s > a.jsonl` and `memi export --scope s --out b.jsonl` run
- **THEN** both streams are equal apart from header time

#### Scenario: Export holds vocabularies, entities and relations
- **WHEN** `software` is bound to `project:*`, `host:node1` is curated with an alias, a memory in `project:a` mentions it and has an `about` relation to it, and `memi export --scope project:a` runs
- **THEN** the header has version 3 and schema 3, there are vocabulary and binding records for `software`, an entity record with the alias, a relation naming the entity by key and no link record
