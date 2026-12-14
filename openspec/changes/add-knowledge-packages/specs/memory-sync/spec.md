## MODIFIED Requirements

### Requirement: Export writes portable JSONL

`memi export` SHALL stream `memi-export` NDJSON format 4, export time and schema 4, then package, binding, scope, saved view, curated entity, memory, version and explicit relation data for the selection. Preserve IDs, timestamps, lifecycle, management, provenance, references, evidence baselines, claims, fields, issues and definition revisions. Exclude built-in core and recomputable projections. Include forgotten records and configured vectors only by their existing flags.

#### Scenario: Export round-trips through import
- **WHEN** an unrestricted store with a scope description, saved view, typed records, incomplete fields, old attachments and an insight with an edited source is exported, imported into a fresh store and exported again
- **THEN** the exports agree apart from header time, projections appear once, the saved view runs and the restored insight still needs review

#### Scenario: Export to standard output or a file
- **WHEN** `memi export --scope s > a.jsonl` and `memi export --scope s --out b.jsonl` run
- **THEN** both streams are equal apart from header time and contain no data from disallowed scopes

#### Scenario: Export holds vocabularies, entities and relations
- **WHEN** software is bound to `project:*`, a memory in `project:a` mentions a curated host with an alias and explicitly links to it, and `memi export --scope project:a` runs
- **THEN** the header has version 4 and schema 4, with software package and binding, the host and alias, a relation naming its key, and no legacy vocabulary or link record

## ADDED Requirements

### Requirement: Transfers and managed records keep their ownership boundaries

Import SHALL accept only the current format and schema, apply definition checks before dependent writes, validate current identities and report rejected records without silently merging or replacing owners. Existing skip/replace policy by public ID SHALL remain. Ordinary Markdown sync SHALL NOT infer fields from prose or metadata. Direct formalization SHALL obey managed-source restrictions.

#### Scenario: Restore does not reassign an identity
- **WHEN** an imported record would claim an identity already held by a different live ID
- **THEN** the item is rejected with a conflict even under replacement by ID and the existing owner stays unchanged

#### Scenario: A synced document remains authoritative
- **WHEN** a managed note contains apparent inventory data and an agent tries to type the note directly without the existing management override
- **THEN** the write fails with `managed_by_source` and the agent can instead record an independent assertion citing the original
