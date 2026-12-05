# memi JSONL export format (version 1)

`memi export --scope notes --out notes.jsonl` writes a portable UTF-8 dump. Omit `--out` to stream JSONL to stdout, and omit `--scope` to export every allowed scope. Use `--include-forgotten` to include forgotten memories and `--include-vectors` to include stored vectors. Treat the dump as sensitive: it contains the selected memories' text, metadata and history. It contains no local SQLite row IDs or server credentials.

## Writing a converter

Write one JSON object per line, starting with exactly one header. Use canonical lowercase UUIDv7 strings for public memory IDs. Keep referenced IDs stable across runs. Use RFC 3339 UTC timestamps; for timestamps you generate, use a consistent precision. Escape text with a JSON encoder instead of interpolating it into strings. The CLI accepts stdin or `--in FILE`, so no memi database access is needed in a converter.

```jsonl
{"type":"header","format":"memi-export","version":1,"schema":1,"exported_at":"2025-01-01T00:00:00Z"}
{"type":"scope","name":"notes","created_at":"2025-01-01T00:00:00Z"}
{"type":"memory","id":"01940000-0000-7000-8000-000000000001","scope":"notes","kind":"preference","text":"Use short, focused commits.","created_at":"2025-01-01T00:00:00Z"}
```

```sh
memi import --in notes.jsonl
```

| Record `type` | Fields |
| --- | --- |
| `header` | `format: "memi-export"`, `version: 1`, `schema: 1`, `exported_at`. Unknown format, version or schema is refused before any writes. |
| `scope` | `name`, `created_at`; optional `updated_at` defaults to `created_at`. Place scope records before their memories. A memory also creates its scope if there is no scope record. |
| `memory` | Required: `id`, `scope`, `text`, `created_at`. Optional fields are listed below. |
| `version` | `id` of a previously listed memory, `version` (positive integer), `snapshot` (the complete public memory object from that version), and `replaced_at`. The snapshot's `id` and `version` must match the record. |
| `link` | `from` and `to` public memory IDs, `relation` (lowercase snake case token), `created_at`. Put links after their memories. A `derived_from` link can refer to a purged source in an unrestricted store. |
| `vectors` | `id` of a previously listed memory, `embedding` with `model`, `dims`, and `fingerprint`, and `chunks` in positional order, each an array of `dims` finite floats. Optional `chunk_chars` and `truncated` describe the original chunking. Copy these records from a memi export, not from another embedding space. |

Optional `memory` fields:

- Content: `kind` (`note` by default, or `fact`, `preference`, `procedure`, `event`, `insight`), `summary` (derived from `text` when omitted), `summary_defaulted` (true when derived), `source` (`import` by default for hand-written records), `topics`, `entities` and `connections` (string arrays, default empty), `metadata` (object, default empty), `importance` (number from 0 to 1, default 0.5), and `pinned` (default false).
- Lifecycle: `state` (`live` by default, or `superseded`, `invalidated`, `inactive`, `forgotten`, `expired`), `version` (positive integer, default 1), `updated_at` (defaults to `created_at`), and nullable `status_reason`, `status_before_forget`, `consolidated_at`, `expires_at`, `invalidated_at` and `forgotten_at`. `expired` requires `expires_at`.
- Identity and usage: nullable `idempotency_key`, nullable `managed` (`source`, `layer`, `key`) and `managed_fingerprint`. Omit managed fields for ordinary imports. `usage` defaults to zero counters; if supplied, use `access_count`, `use_count`, `recall_count`, and nullable `last_accessed_at`, `last_used_at`, `last_recalled_at`.

## Conflict handling and embeddings

`memi import` commits batches of up to 1,000 records. It reports `imported`, `skipped`, `replaced` and `committed`. The default `--on-conflict skip` keeps existing memory IDs unchanged. Use `--on-conflict replace` to restore the exported version of those memories instead. Earlier committed batches survive an interrupted or failed import; check `recovery.committed` before resuming. If an interruption split a memory and its dependent version or vector records across batches, use `replace` to restore those records as well.

Import keeps vectors only if the destination's model, dimension and template fingerprint match. Without matching vectors, live memories are queued when an embedding endpoint is configured. Use `--wait 30s` to wait for the committed batches' embeddings, or omit `--wait` to return without waiting for the endpoint.

The admin MCP profile supports `memory_export` and `memory_import` with the same format as inline `jsonl`, up to 5 MiB. Use the CLI for larger dumps.
