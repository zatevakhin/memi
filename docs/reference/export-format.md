# Export format (version 4)

`memi export` writes a store, or some scopes of it, as text: one JSON object per line. `memi import` reads it. This handwritten file, `notes.jsonl`, uses an older header with unknown coverage:

```jsonl
{"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2025-01-01T00:00:00Z"}
{"type":"scope","name":"notes","created_at":"2025-01-01T00:00:00Z"}
{"type":"memory","id":"01940000-0000-7000-8000-000000000001","scope":"notes","kind":"preference","text":"Use short, focused commits.","entities":["person:alex"],"created_at":"2025-01-01T00:00:00Z"}
{"type":"relation","from":{"memory":"01940000-0000-7000-8000-000000000001"},"to":{"entity":"person:alex"},"relation":"about","created_at":"2025-01-01T00:00:00Z"}
```

```sh
memi import --in notes.jsonl
```

Without `--in`, it reads standard input: `your-converter | memi import`.

[`docs/demo/memories.jsonl`](../demo/memories.jsonl) is a larger example.

## Export

Without selectors, JSONL includes all allowed scopes at all [privacy levels](records.md#scope-privacy), independent of read defaults. Neither `MEMI_SCOPE` nor an MCP profile's default scope or read level narrows it.

| Option | Effect |
| --- | --- |
| `--out FILE` | Stages a private sibling file and replaces the destination only after successful close |
| `--scope NAME` | One literal scope, even if the name contains `*`; never a pattern |
| `--privacy LEVEL` | Include scopes up to `normal`, `private`, or `confidential`; the default includes all levels |
| `--include-forgotten` | Also forgotten records |
| `--include-vectors` | Also the embeddings |

When combined, the named scope must fit the privacy limit. Missing or forbidden literals, repeated selectors, contradictory or empty filtered selections fail before output. In `memi exec`, put export selectors on the line itself; JSONL export refuses inherited selectors. Only export takes selectors. Upgrade older peers that cannot confirm support; protocol version 2 alone is not enough.

`partial` is true if export had an explicit selector or restricted policy, even if every allowed scope fits. `included` and `omitted` count distinct allowed scopes by level; denied scopes are not counted or named. Missing header fields mean unknown coverage. File output and MCP report selection outside the stream as well. The header does not prove successful delivery. Standard output contains JSONL only; notices go to stderr (or outside `structuredContent.jsonl` in MCP). Shell redirection can truncate the destination before memi starts. Keep only successful streams as backups.

Keep the file as safe as the store. It holds record text, metadata and history, but no event log or runtime caches. A subset keeps only selected records and their dependencies: links cannot pull in another scope, derivations can be dropped when premises are missing, and package bindings are confined to selected literal scopes. Required shared definitions and things travel as units. **Selection is not redaction:** included text, inferred content, history, metadata, indirect references and Lua source can mention anything. memi 0.5.0 and older ignore privacy; older format 4 readers can ignore the added fields and do not enforce their safeguards.

## Publish as OKF Markdown

**Publish only what others may read.** OKF export does not redact names, machines, places or authored text. Review the folder before sharing it.

```sh
memi export --format okf --scope reading --out ./published
```

This publishes only live records in the explicitly named scope. For a scope above normal, pass explicit `--privacy` at least as high as its level. A missing or lower level leaves the publication unchanged; a successful higher-level publication warns that it is a public copy without privacy enforcement. Open `published/index.md` to browse memories and shared things by type. The folder goes on the client even when connected to a remote server. It is not a backup or an input for `memi import`: use JSONL to restore records, history and packages.

Keep `.memi-pages.json` with the folder. It lets the next export retain paths, preserve the root index frontmatter and update or remove only unchanged files written by memi. Unrelated files such as a README or license are left alone. Exit 3 means the publication could not be refreshed safely; check the reported paths for obsolete content that remains public. Keep personal notes outside generated pages, and do not edit the file list.

## Write a converter

To bring in data from another program, write such a file. You need no access to memi's database.

- One JSON object per line, and one header at the start. Use a JSON library for the texts.
- IDs of records are UUIDs. Give the same record the same ID each time. memi itself writes UUIDv7 in lowercase; do the same.
- Times are RFC 3339. memi keeps them as they are, so write them in UTC, always with the same precision.
- Keep this order: `header`, `package`, `binding`, `scope`, `saved_view`, `entity`, then each `memory` with its `version` and `vectors`, then `relation`. Put owners before dependents. For partial files, a local ID alone cannot stand in for a missing in-file owner.

Import reads only version 4 with schema 4. It refuses other files with `invalid_argument` before it writes anything. `expires_at_source` distinguishes a manual end or explicit no-end choice from a type-derived end. An older record with a date but no source marker is manual; an absent date alone does not establish a manual override. `cleanup_started_at`, `forgotten_by` and `cleanup_embedding_dropped` carry retention state. Forgetting remains reversible; a plain export still omits forgotten rows. A merge keeps the destination settings; for a selective backup, differences only in valid length limits do not make a local definition incompatible.

## Lines

| `type` | Fields |
| --- | --- |
| `header` | `format` (`memi-export`), `version` (4), `schema` (4), `exported_at`; additive coverage fields `partial`, `included`, `omitted` |
| `package` | `definition` (what `memi package apply` reads), `version` (from 1); optional `created_at`, `updated_at`. Never `core`. |
| `binding` | `package`, `pattern`; optional `created_at` |
| `scope` | `name`, `created_at`; exported `privacy` (`normal`, `private`, `confidential`); optional `description`, `updated_at` (else `created_at`). A record also creates its scope. |
| `saved_view` | `scope`, `name`, `definition`, `revision` (from 1), `created_at`, `updated_at`. Creates the scope if needed. |
| `entity` | `key`; optional `id`, `curated` (default true), `name`, `aliases` (as `type:alias`), `description`, `metadata`, `created_at`, `updated_at` |
| `memory` | `id`, `scope`, `text`, `created_at`, and the [optional fields](#fields-of-a-record) |
| `version` | An earlier version: `id`, `version`, `snapshot` (the whole record as it was, with the same ID and version), `replaced_at` |
| `relation` | `from`, `to` (`{"memory": ID}` or `{"entity": KEY}`), `relation`, `created_at`; optional `role`, `since`, `until`, `evidence`, `scope` |
| `vectors` | `id`, `embedding` (`model`, `dims`, `fingerprint`), `chunks`; optional `chunk_chars`, `truncated` |

- An export holds the things its records and relations name. An unrestricted, unselected export also holds every curated one and keeps the original package bindings.
- A relation with a record has the scope of that record. One between two things needs `scope`.
- A `derived_from` relation may name a source that was purged, in an unrestricted, unselected backup. Its `source_version` (from 1) says which version of the source was used; without it, that is unknown.
- In `vectors`, each chunk is a list of `dims` finite numbers, in the order of the text. Copy these lines only from a memi export with the same model.

### Fields of a record

All of them are optional.

| Field | Value | Default |
| --- | --- | --- |
| `kind` | A kind that is defined for the scope | `note` |
| `summary` | Text | Made from `text` |
| `summary_defaulted` | Whether it was made from `text` | |
| `source` | Text | `import` |
| `topics`, `entities`, `connections` | Lists of texts | Empty |
| `metadata` | Object | Empty |
| `importance` | 0 to 1 | 0.5 |
| `pinned` | `true` or `false` | `false` |
| `recorded_by`, `observed_at` | Text; RFC 3339 | None |
| `origin` | `user`, `observed`, `inferred`, `imported` | None |
| `change_reason` | `changed`, `correction`, `refinement` | None |
| `references` | List of `locator` and optional `description` | Empty |
| `state` | `live`, `superseded`, `invalidated`, `inactive`, `forgotten`, or `expired` with `expires_at` | `live` |
| `version` | Whole number from 1 | 1 |
| `updated_at` | RFC 3339 | `created_at` |
| `status_reason`, `status_before_forget` | Text or null | null |
| `consolidated_at`, `expires_at`, `invalidated_at`, `forgotten_at` | RFC 3339 or null | null |
| `idempotency_key` | Text or null | null |
| `managed` | For synced documents: an object with `source`, `layer`, `key`. Leave it out in your own files. | null |
| `managed_fingerprint` | Text, for synced documents. Leave it out too. | null |
| `usage` | `access_count`, `use_count`, `recall_count`, `last_accessed_at`, `last_used_at`, `last_recalled_at` | Zero |

Records with a type also have:

| Field | Value |
| --- | --- |
| `memory_type` | The name of the type. (`type` already says what sort of line it is.) |
| `fields` | The valid values |
| `validation` | `status`, and `issues` with `field`, `code`, `reason` and the rejected value |
| `rendered_text`, `definition_revision` | The text made from the fields; the version of the package at the last write |
| `authority`, `authority_locator` | `local` or `external`, and where |
| `explicit_entities` | Mentions that do not come from a field |

With a type, `text` may be empty. Without one, `memory_type` is null, there are no fields, and `validation.status` is `untyped`. A `snapshot` looks like a record from `memi get`: its type is in `type`, not in `memory_type`. The support of an insight is not in the file; memi works it out again.

## Import

```text
memi import --in FILE [--on-conflict skip|replace] [--wait 30s]
```

Import processes the whole file under ordinary permissions and validation, with no scope or privacy selectors. It reports the file's coverage as supplied; `partial` is not an instruction to filter or delete. A faithful restore starts with an empty store; otherwise the import merges. The CLI stages input through EOF before any writes to check scope declarations and raw line bounds. Invalid or inconsistent declarations fail before the first batch. An in-limit line can still fail validation when its batch is processed.

Import commits batches of up to 1,000 rows and reports `imported`, `skipped`, `replaced`, `historical`, `committed`, `rejected` and `packages_differ`. `historical` counts noncurrent memories inserted or replaced, not their versions or relations.

| When an ID, relation or view exists | |
| --- | --- |
| `--on-conflict skip` (default) | The one in the store stays |
| `--on-conflict replace` | The one in the file replaces the included record, relation or view where allowed; omitted data is not deleted |

Both modes keep the higher scope privacy level and report lower incoming levels in `retained_privacy`. An absent level keeps an existing scope's level and defaults to `normal` only for a new scope. To lower a level deliberately, use `memi maintenance describe-scope SCOPE --privacy normal`.

A partial restore cannot move an ID across scopes or attach a dependent to an unrelated local owner. It reuses compatible shared definitions and refuses to overwrite shared names or packages, widen bindings or discard unsupplied local history or evidence. A new client refuses `partial: true` before mutation if the peer lacks partial-restore safeguards.

- If an import breaks off, what was saved stays. Run the same command again: `skip` keeps what is there and adds the versions and vectors that are missing. Use `replace` only if the file should win over changes made here since then. `recovery.committed` says how far it came. Interruption exits with 4.
- Vectors are kept only if model, length and templates are the same here. Otherwise live records are embedded again, if there is a service. `--wait 30s` waits for that.
- With `skip`, the version an insight was made from is unknown if your store keeps another copy of the source, or of that earlier version. With `replace`, an insight that is not in the file keeps its link to the version only if the source has the same version and content in both.
- The MCP admin profile has `memory_export` and `memory_import`. Both hold the file as text in the field `jsonl`, up to 5 MiB. Transfers also observe request deadlines and 8 MiB protocol frames including envelopes. Use the CLI for files too large to send inline; keep individual rows within frame limits.

### Packages

- A package that is missing is created with its version. The same one is skipped. A different one stays as it is and is named in `packages_differ`. Bindings are added.
- A partial restore can add a new thing and its aliases together if its ID and names are free and it changes no stored mention resolution. Checks use the type's case rules and include earlier incoming names, unresolved mentions, and hidden and forgotten records. A conflict does not identify those records.
- A compatible existing thing keeps its local aliases. If the file supplies a new alias for it, import refuses the change. Correct an incorrect mapping in the file, or deliberately use `memi entity alias` for an intended addition before retrying.
- Packages, bindings and curated things (with a name, a description, metadata or aliases) need a session that may use every scope.
- Things without care that nothing names at the end, for example because their record was refused, are removed.

### Refused records

Current memories and relations without a historical memory endpoint must follow the packages of their scope. Import keeps historical memories, their versions and their explicit relations even if the current vocabulary would refuse them. Scope and structural checks still apply.

A record that violates the applicable vocabulary is left out, the rest is imported, and `memi import` exits with 3. `rejected` has `{record, id, rule, value, suggestion}`. Correct it in the file and import again.

| Rule | Means |
| --- | --- |
| The rules of [`memi package check`](packages.md#check) | An entity or a relation is not allowed |
| `type_unknown`, `kind_unknown`, `field_invalid` | The type, kind or a value is not defined here |
| `conflict` | Another live record already has the identity of this one; `value` is its ID |
| `end_rejected`, `end_not_found` | An end of a relation was refused or does not exist |
| `evidence_not_found` | The evidence does not exist |
| `relation_reserved` | A package or relation uses `mentions` or `near_duplicate`, or a package defines `supersedes` or `derived_from` |
| `alias_conflict` | The alias belongs to another thing |
| `permission_denied` | You may not write there |

A record is refused together with its versions and vectors. A line that is broken (JSON, ID, time or a field of the wrong sort) stops its batch with `invalid_argument`.

### Records with a type

For current memories:

- `fields` may hold only fields of the type, with valid values. A thing must be of a type the field accepts, and is stored in its normal form. `explicit_entities` follow the same rules as `entities`.
- The mentions of a record are its explicit ones, then those from its fields, each once.
- `rendered_text`, mentions from fields, derived relations and the identity are worked out again and not taken from the file.
- Import never merges two IDs or moves an identity, not even with `replace`. On a `conflict`, change the file, or hand over the identity with `memi write --supersede <owner> TEXT --type T --fields JSON`, and import again.
- Giving a type to a synced record fails with `managed_by_source`, unless you force it.
