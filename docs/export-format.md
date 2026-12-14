# memi JSONL export format (version 3)

`memi export --scope notes --out notes.jsonl` writes a portable UTF-8 dump. Omit `--out` to stream JSONL to stdout, and omit `--scope` to export every allowed scope. Use `--include-forgotten` to include forgotten memories and `--include-vectors` to include stored vectors. Treat the dump as sensitive: it contains the selected memories' text, metadata and history, and the vocabularies, entities and relations they use. It contains no local SQLite row IDs or server credentials.

`memi import` reads only this format: version 4 with schema 4. A file with another version or schema, such as a version 2 export of an older memi, is refused with `invalid_argument` before anything is written. There is no conversion of older exports.

## Writing a converter

Write one JSON object per line, starting with exactly one header. Use canonical lowercase UUIDv7 strings for public memory IDs. Keep referenced IDs stable across runs. Use RFC 3339 UTC timestamps; for timestamps you generate, use a consistent precision. Escape text with a JSON encoder instead of interpolating it into strings. The CLI accepts stdin or `--in FILE`, so no memi database access is needed in a converter.

```jsonl
{"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2025-01-01T00:00:00Z"}
{"type":"scope","name":"notes","created_at":"2025-01-01T00:00:00Z"}
{"type":"memory","id":"01940000-0000-7000-8000-000000000001","scope":"notes","kind":"preference","text":"Use short, focused commits.","entities":["person:alex"],"created_at":"2025-01-01T00:00:00Z"}
{"type":"relation","from":{"memory":"01940000-0000-7000-8000-000000000001"},"to":{"entity":"person:alex"},"relation":"about","created_at":"2025-01-01T00:00:00Z"}
```

```sh
memi import --in notes.jsonl
```

An export writes its records in this order: `header`, `vocabulary`, `binding`, `scope`, `entity`, then each `memory` followed by its `version` and `vectors` records, then `relation`. A converter should keep that order: a record may only refer to what an earlier record or the store already holds.

| Record `type` | Fields |
| --- | --- |
| `header` | `format: "memi-export"`, `version: 3`, `schema: 3`, `exported_at`. Any other format, version or schema is refused before any writes. |
| `vocabulary` | `definition` (the object `memi vocab apply` reads: `name`, `description`, `types`, `relations`), `version` (positive integer), optional `created_at` and `updated_at`. Never `core`. |
| `binding` | `vocabulary`, `pattern` (a scope or a prefix ending in `*`), optional `created_at`. |
| `scope` | `name`, `created_at`; optional `description` (null when unset) and `updated_at` (defaults to `created_at`). Place scope records before their memories. A memory also creates its scope if there is no scope record. |
| `entity` | `key` (`type:key`), optional `id` (UUID), `curated` (default true), `name`, `aliases` (`type:alias` strings), `description`, `metadata` (object), `created_at`, `updated_at`. An export holds every entity its memories and relations reference, and every curated entity when no scope is selected. |
| `memory` | Required: `id`, `scope`, `text`, `created_at`. Optional fields are listed below. |
| `version` | `id` of a previously listed memory, `version` (positive integer), `snapshot` (the complete public memory object from that version), and `replaced_at`. The snapshot's `id` and `version` must match the record. |
| `relation` | `from` and `to`, each `{"memory": "<id>"}` or `{"entity": "<type:key>"}`; `relation`; `created_at`; optional `role`, `since` and `until` (RFC 3339 time or `YYYY-MM-DD`), `evidence` (a memory ID), and `scope`. A relation with a memory end has that memory's scope; a relation between two entities needs `scope`. A `derived_from` relation can refer to a purged source in an unrestricted store. Its optional positive `source_version` records the evidence revision at consolidation; omission means the baseline is unknown. |
| `vectors` | `id` of a previously listed memory, `embedding` with `model`, `dims`, and `fingerprint`, and `chunks` in positional order, each an array of `dims` finite floats. Optional `chunk_chars` and `truncated` describe the original chunking. Copy these records from a memi export, not from another embedding space. |

Optional `memory` fields:

- Content: `kind` (`note` by default, or `fact`, `preference`, `procedure`, `event`, `insight`), `summary` (derived from `text` when omitted), `summary_defaulted` (true when derived), `source` (`import` by default for hand-written records), `topics`, `entities` and `connections` (string arrays, default empty), `metadata` (object, default empty), `importance` (number from 0 to 1, default 0.5), and `pinned` (default false).
- Evidence: optional `recorded_by`, `origin` (`user`, `observed`, `inferred` or `imported`), RFC 3339 `observed_at`, `change_reason` (`changed`, `correction` or `refinement`), and ordered `references` (`locator` and optional `description`). These can also appear in version snapshots. Computed insight support is not stored in JSONL; it is evaluated after import.
- Lifecycle: `state` (`live` by default, or `superseded`, `invalidated`, `inactive`, `forgotten`, `expired`), `version` (positive integer, default 1), `updated_at` (defaults to `created_at`), and nullable `status_reason`, `status_before_forget`, `consolidated_at`, `expires_at`, `invalidated_at` and `forgotten_at`. `expired` requires `expires_at`.
- Identity and usage: nullable `idempotency_key`, nullable `managed` (`source`, `layer`, `key`) and `managed_fingerprint`. Omit managed fields for ordinary imports. `usage` defaults to zero counters; if supplied, use `access_count`, `use_count`, `recall_count`, and nullable `last_accessed_at`, `last_used_at`, `last_recalled_at`.

## Vocabularies on import

Import applies the vocabulary rules of the write paths. A vocabulary that does not exist is created with its version; an identical one is skipped; a different one is left unchanged and listed in `vocabularies_differ`. Bindings are added. An entity record creates a missing entity with its ID and aliases; an existing entity is left unchanged. Vocabulary, binding and curated entity changes (a record with a name, description, metadata or aliases is curated) need a session whose scope policy allows every scope. Uncurated entities that nothing references once the last batch is committed, such as those of refused memories, are removed.

Each memory's `entities` must follow the vocabularies in effect for its scope, and each relation must be one they define, with allowed ends and role. A record that breaks them is refused and the rest is imported: the result lists it in `rejected` as `{record, id, rule, value, suggestion}`, and `memi import` exits 3. A refused memory is refused with its versions and vectors, and a relation to it is refused with rule `end_rejected`. Other rules are those of `memi vocab check`, and `relation_reserved` (a vocabulary that defines, or a relation record named, `mentions` or `near_duplicate`; vocabularies also may not define `supersedes` or `derived_from`), `end_not_found`, `evidence_not_found`, `alias_conflict` and `permission_denied`. Fix a refused record in the file and import it again. Malformed records (invalid JSON, IDs, timestamps or fields) still fail the batch with `invalid_argument`.

## Conflict handling and embeddings

`memi import` commits batches of up to 1,000 records. It reports `imported`, `skipped`, `replaced`, `committed`, `rejected` and `vocabularies_differ`. The default `--on-conflict skip` keeps existing memory IDs and relations unchanged. Use `--on-conflict replace` to restore the exported version of those memories and relations instead. An imported derivation has an unknown baseline if skip retained a different local premise or different evidence at the cited historical revision. Replacing a premise without importing its derivation preserves a local baseline only if it points to the same current version and evidence in both copies. Earlier committed batches survive an interrupted or failed import; check `recovery.committed` before resuming. If an interruption split a memory and its dependent version or vector records across batches, use `replace` to restore those records as well.

Import keeps vectors only if the destination's model, dimension and template fingerprint match. Without matching vectors, live memories are queued when an embedding endpoint is configured. Use `--wait 30s` to wait for the committed batches' embeddings, or omit `--wait` to return without waiting for the endpoint.

The admin MCP profile supports `memory_export` and `memory_import` with the same format as inline `jsonl`, up to 5 MiB. Use the CLI for larger dumps.
