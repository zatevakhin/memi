## MODIFIED Requirements

### Requirement: Export writes portable JSONL

`memi export` SHALL stream `memi-export` NDJSON format 4, export time and schema 4, then package, binding, scope, saved definition (`saved_view` carrying a view or operation definition), curated entity, memory, version and explicit relation data for the selection. Preserve IDs, timestamps, lifecycle, management, provenance, references, evidence baselines, claims, fields, issues, definition categories, source and revisions. Exclude built-in core, paths to script files, bytecode and recomputable projections. Include forgotten records and configured vectors only by their existing flags.

#### Scenario: Export round-trips through import
- **WHEN** an unrestricted store with a scope description, saved view, typed records, incomplete fields, old attachments and an insight with an edited source is exported, imported into a fresh store and exported again
- **THEN** the exports agree apart from header time, projections appear once, the saved view runs and the restored insight still needs review

#### Scenario: Export to standard output or a file
- **WHEN** `memi export --scope s > a.jsonl` and `memi export --scope s --out b.jsonl` run
- **THEN** both streams are equal apart from header time and contain no data from disallowed scopes

#### Scenario: Export holds vocabularies, entities and relations
- **WHEN** software is bound to `project:*`, a memory in `project:a` mentions a curated host with an alias and explicitly links to it, and `memi export --scope project:a` runs
- **THEN** the header has version 4 and schema 4, with software package and binding, the host and alias, a relation naming its key, and no legacy vocabulary or link record

#### Scenario: Source survives without an interpreter
- **WHEN** a store with local and package views and operations is opened and exported by a build without `lua`, then imported by a build with execution enabled
- **THEN** definitions, inline source, revisions and bindings round-trip without any evaluation or external files; the stored operations remain writes, and only explicit invocation produces their effects
