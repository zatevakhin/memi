# memory-sync Specification

## Purpose
memi reconciles Markdown directories as managed memories and transfers memories in bulk through
portable JSONL export and import.

## Requirements

### Requirement: A Markdown directory syncs as managed memories

`sources sync <dir> --source <name>` SHALL treat each `*.md` file under `<dir>`, recursively, as one managed memory in the target scope. Hidden files and directories are skipped. The memory's source key SHALL be `<name>:<layer>:<id>`. `<layer>` is given with `--layer` (default `workspace`). `<id>` is the frontmatter `id`, else the path relative to `<dir>` without `.md`, trimmed and lowercased. The fingerprint SHALL be the SHA-256 of the file's bytes.

#### Scenario: First sync creates memories
- **WHEN** `<dir>` holds `style.md` and `infra/db.md`, and `memi sources sync <dir> --source agentdocs --scope myapp` runs
- **THEN** two memories are created in scope `myapp` with source keys `agentdocs:workspace:style` and `agentdocs:workspace:infra/db`, and the result reports `created` 2

#### Scenario: Frontmatter ID is normalized
- **WHEN** a document `notes.md` has frontmatter `id: " Style "` and is synced with `--source agentdocs`
- **THEN** its source key is `agentdocs:workspace:style`

### Requirement: Frontmatter maps onto memory fields

A document's text SHALL be its body. When the body is empty, its text SHALL be its frontmatter `content`. The frontmatter SHALL map onto memory fields:
- `title` becomes the summary; without a title, the summary is the first 120 characters of the text, with whitespace collapsed and an ellipsis when cut;
- `tags` become topics;
- `importance` (a named level or a number), `kind`, `entities` and `pinned` set those fields.

Every other frontmatter key SHALL be kept in `metadata`.

#### Scenario: Fields from frontmatter
- **WHEN** a document has frontmatter `title: DB access`, `tags: [db, security]`, `importance: high`, `owner: ops`, and a body
- **THEN** its memory has summary "DB access", topics `db` and `security`, importance 0.8, metadata `{"owner":"ops"}`, and the body as text

### Requirement: Sync reconciles by key and fingerprint

For every document, sync SHALL do exactly one thing:
- create a managed memory when no memory has the key;
- leave the memory untouched when the fingerprint is unchanged;
- update the memory in place when the fingerprint changed: it keeps its ID, takes a new version, has its embedding and consolidation reset, and stores the new fingerprint;
- reactivate a deactivated memory under the same ID.

#### Scenario: Unchanged resync writes nothing
- **WHEN** the same directory is synced twice with no file change
- **THEN** the second result reports `unchanged` equal to the number of files, and no memory's `version` changes

#### Scenario: Edited document updates in place
- **WHEN** `style.md` is edited and synced again
- **THEN** its memory keeps its ID, has an incremented `version` and the new text, and is unconsolidated and `pending`

### Requirement: Removed and disabled documents are deactivated

Sync SHALL deactivate each managed memory of the same source name, layer and scope whose document is missing or has `enabled: false`, except as limited by Removals wait for a complete scan. A deactivated memory SHALL have `state` `inactive`: it is kept for reactivation and left out of recall and default listings. The result SHALL list each deactivated ID with its reason, `removed` or `disabled`.

#### Scenario: Deleted file is deactivated, then reactivated
- **WHEN** `style.md` is deleted and the directory is synced, then the file is restored and synced again
- **THEN** the first sync reports its memory deactivated with reason `removed`, and the second reports it `reactivated` under the same ID

#### Scenario: Layers do not deactivate each other
- **WHEN** `~/.agents/memories` is synced with `--source agentdocs --layer global --scope s`, then `.agents/memories` with `--source agentdocs --layer workspace --scope s`
- **THEN** the memories of both layers are live, and the second sync deactivates none of the first sync's memories

### Requirement: Removals wait for a complete scan

A sync that skipped a document whose key is unknown, because the document (or a directory holding it) could not be read or parsed, SHALL deactivate nothing as `removed` in that run, since the skipped document may own any missing key. It SHALL still deactivate documents with `enabled: false`, and still report the broken file in its diagnostics and exit status.

#### Scenario: Broken file defers removals
- **WHEN** `style.md` and `keep.md` were synced, then `style.md` is deleted, `keep.md` gets `enabled: false`, a `bad.md` with unterminated frontmatter is added, and the directory is synced
- **THEN** only `keep.md`'s memory is deactivated, with reason `disabled`, `style.md`'s memory stays live, the result lists an error diagnostic for `bad.md`, and memi exits 3; after `bad.md` is removed, the next sync deactivates `style.md`'s memory with reason `removed`

### Requirement: Sync touches only its own source

Sync SHALL never create, change or deactivate a memory that is not managed by the same source name and layer in the same scope. This includes memories created by remember, by import, or by another source name or layer.

#### Scenario: User memories survive a sync
- **WHEN** a scope holds a remembered memory and a directory with no files is synced into it with `--source agentdocs`
- **THEN** the remembered memory stays live and unchanged

### Requirement: Managed memories are changed only through their source

`supersede`, `forget`, `invalidate`, and any `update` that changes more than `pinned`, SHALL fail with `managed_by_source` on a managed memory, naming its source key, unless the request sets `force`. A forced change SHALL be overwritten the next time the document's fingerprint changes. Pinning, linking and consolidating managed memories SHALL be allowed.

#### Scenario: Direct edit is refused
- **WHEN** `memi write --id <managed-id> "x"` runs
- **THEN** memi exits 3 with error code `managed_by_source`, and the memory is unchanged

#### Scenario: Pinning is allowed
- **WHEN** `memi write --id <managed-id> --pin` runs, and the document is later edited without a `pinned` key and synced
- **THEN** the memory is pinned after both commands; only a `pinned` key in the frontmatter changes the pin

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

### Requirement: Sync can be previewed

`sources sync --dry-run` SHALL report the creations, updates, reactivations, deactivations and diagnostics that a sync would make, without writing anything. `sources list` SHALL list each source name with its scope, memory counts by state, and last sync time.

#### Scenario: Dry run writes nothing
- **WHEN** `memi sources sync <dir> --source notes --dry-run` reports 3 creations
- **THEN** `memi stats` shows no new memory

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

### Requirement: Imported vectors are reused only for the same configuration

An import with vectors SHALL store them only when they were made by the same model, dimension and templates as the store's embedding configuration. Every other imported live memory SHALL be queued for embedding as `pending`, as the re-embedding reset does. A memory imported in another state is queued when it becomes live again (restore or reactivation).

#### Scenario: Different model re-embeds
- **WHEN** an export with `embeddinggemma-2` vectors at 768 dimensions is imported into a store configured for 256 dimensions
- **THEN** the imported vectors are not stored, and the imported memories are `pending`

### Requirement: Transfers and managed records keep their ownership boundaries

Import SHALL accept only the current format and schema, apply definition checks before dependent writes, validate current identities and report rejected records without silently merging or replacing owners. Existing skip/replace policy by public ID SHALL remain. Ordinary Markdown sync SHALL NOT infer fields from prose or metadata. Direct formalization SHALL obey managed-source restrictions.

#### Scenario: Restore does not reassign an identity
- **WHEN** an imported record would claim an identity already held by a different live ID
- **THEN** the item is rejected with a conflict even under replacement by ID and the existing owner stays unchanged

#### Scenario: A synced document remains authoritative
- **WHEN** a managed note contains apparent inventory data and an agent tries to type the note directly without the existing management override
- **THEN** the write fails with `managed_by_source` and the agent can instead record an independent assertion citing the original
