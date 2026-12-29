## ADDED Requirements

### Requirement: Plain JSONL is the all-level backup

`memi export` and `memory_export` SHALL include every allowed scope regardless of read defaults. No selectors means the existing format 4 backup, not a byte copy. Preserve the existing `--include-forgotten` and `--include-vectors` options. Write `privacy` on each scope row. Plain import restores all supplied levels under existing permissions. Never replay the event log, usage from reading the file or executable definitions as actions.

#### Scenario: An ordinary read is not a backup
- **WHEN** a store with all levels, expired, inactive, superseded, invalidated and forgotten records is exported with a normal profile or `MEMI_SCOPE` set and imported into a fresh store
- **THEN** all allowed levels, descriptions, non-forgotten states, versions and saved definitions return; repeating with both inclusion flags also carries forgotten rows and compatible vectors, without usage changes, private adoption proof, queued jobs or historical events in the file

#### Scenario: Know what a backup means
- **WHEN** a user reads export and import help, MCP descriptions or the backup guide
- **THEN** each distinguishes all-level defaults, optional forgotten records and vectors, partial files, older readers ignoring privacy, empty-store restore versus merge, destructive replacement of included records, and interrupted imports retaining committed batches

### Requirement: Select transfers deliberately

JSONL export and import SHALL accept optional `privacy` and one literal `scope` via CLI (`--privacy`, `--scope`), protocol and MCP. No privacy argument means all three levels. A supplied level is an inclusive limit on transfers, never widened by naming a scope. Ignore read defaults and profile levels. Reject inherited `exec` selectors rather than silently broadening the transfer. Existing policy and read-only constraints remain binding.

#### Scenario: Select a level or a literal
- **WHEN** `memi export --privacy normal`, `--privacy private` and `--privacy confidential` run on the same unrestricted three-scope fixture
- **THEN** they include one, two and three levels respectively; `--scope diary` alone exports just private `diary`, also with `--privacy private`, but combining it with `--privacy normal` fails before output, naming the conflict

#### Scenario: No accidental expansion or empty replacement
- **WHEN** either transfer receives `--scope 'notes:*'` or `--scope '*'`
- **THEN** it selects only that literal name, never matching children; a missing literal, repeated selector, unknown level, contradictory limit or empty filtered selection exits 1 before writes, a forbidden literal exits 3, and no existing output file changes

#### Scenario: An older server cannot silently ignore the selection
- **WHEN** a CLI or bridge cannot confirm server support for selective transfer
- **THEN** fail a selected transfer, partial-file restore or OKF request before output or mutation with `protocol_mismatch` and upgrade advice. Require advertised support in the control hello or MCP input schema, not merely protocol 2. Old clients ignoring new fields cannot provide this guarantee.

### Requirement: A selection identifies itself without naming omissions

Format and schema 4 headers SHALL add `partial` (true for explicit selection or restricted policy even when all rows fit), `included` and `omitted` counts of distinct allowed scopes by level. Count permitted scopes only. Never reveal denied counts, identifiers, paths or names. The header describes selection, not successful delivery. Missing fields mean unknown coverage.

#### Scenario: A file explains itself
- **WHEN** a normal selection includes two normal scopes and omits one private and two confidential scopes while policy also hides another
- **THEN** the header adds `{"partial":true,"included":{"normal":2},"omitted":{"private":1,"confidential":2}}`; count scopes across the allowed source, not just those with hits. CLI file results and MCP report selection. Import reports input partiality separately from its own included and omitted counts. A legacy header reports unknown coverage.

#### Scenario: No diagnostics inside a stream
- **WHEN** the same snapshot goes to stdout, `--out` and inline `memory_export`
- **THEN** JSONL agrees apart from header time; stdout contains only header and records, no footer, names of omissions or warnings. Send notices to stderr or outside `structuredContent.jsonl`. Ordinary format 4 readers can ignore the added fields but do not enforce them.

### Requirement: Partial transfers close over selected records only

Export and restore SHALL select before emitting dependent rows. Include selected scopes and descriptions, local definitions, eligible records and only their own versions and vectors. Verify snapshot ID and scope. No event rows. Never traverse a relation to add a scope. Require selected relation scope and both endpoints; omit excluded optional evidence. Do not serialize unprovable purged IDs in subsets.

#### Scenario: Losing evidence cannot strengthen a claim
- **WHEN** a selected insight or typed derivative cites a missing, purged, forgotten-excluded or otherwise omitted premise, or another affected derivative
- **THEN** omit affected dependents transitively from the subset, count them without IDs and preserve intact same-scope derivations and captured versions. Do not revive superseded records when dropping cross-boundary edges. Keep the existing unrestricted purged-source rule for complete backups.

#### Scenario: Scan every output surface
- **WHEN** unique canaries appear only in omitted names, descriptions, terms, IDs, hidden endpoints, evidence, attachments, historical versions, vectors, local scripts, packages, aliases, entities and events
- **THEN** scan raw bytes and decoded values of stdout, stderr, output file and MCP text and structured results, including errors. No canary occurs. Check each vector and snapshot owner, every edge and both positive and negative evidence cases, with forgotten records both included and excluded.

### Requirement: Limit global dependencies of a subset

A subset SHALL include only packages bound to selected scopes, bindings confined to those literal scopes, and entities required by included mentions, projections or retained endpoints. Exclude unrelated curated things. Do not silently widen a binding that cannot be represented literally. Shared package definitions and required global entities travel as units, including source, aliases and attributes. Never run them.

#### Scenario: A shared wildcard must not configure another scope
- **WHEN** a package binds `work:*` across levels, another serves only an omitted scope, and `memi export --privacy normal` selects `work:a` alone
- **THEN** the first package appears once bound only to `work:a`, its needed aliases resolve on restore and the other package and its source are absent. An unrepresentable literal binding fails before output instead of becoming a wildcard. Unrestricted full backups retain original bindings and standalone curated things.

#### Scenario: Content is not redacted
- **WHEN** an included record, version, reference, field, shared definition or Lua source itself contains a copied private phrase or an arbitrary ID
- **THEN** it stays verbatim. Help warns this includes indirect references and inferred text, not just visible titles. A separate positive fixture proves this boundary; the omitted-only canary fixture contains no such copies.

### Requirement: Restore by source and destination scope

`memi import --privacy LEVEL --in FILE` and `memory_import` SHALL select by incoming scope rows, not trust header counts or infer levels from individual records. Also exclude destinations above the limit, even with `replace`. A partial header, explicit selection or restricted policy activates subset protections. No import may delete absent data merely because a file claims full coverage.

#### Scenario: Backup and merge
- **WHEN** an incoming file and a destination contain the same scope at different levels
- **THEN** `--on-conflict skip` keeps the higher explicit level. `--on-conflict replace` uses the incoming explicit level for eligible scopes, refusing any downgrade that would expose retained local records or definitions absent from input. New scopes take the supplied level. Notify live readers on change.

#### Scenario: Missing is not normal on an existing scope
- **WHEN** a format 4 file has no level for a scope
- **THEN** unfiltered import preserves the existing level even under `replace`, defaulting to normal only for new scopes. A level-filtered restore refuses missing labels or undeclared scopes before writes and suggests an isolated restore and classification. Unknown or conflicting declarations fail `invalid_argument` before any write, even beyond row 1,000.

#### Scenario: Filter before mutation
- **WHEN** a complete backup contains all three levels and a destination's `diary` is confidential although the incoming row is normal
- **THEN** `memi import --in backup.jsonl --privacy private --on-conflict replace` skips both incoming confidential scopes and that local destination with separate counts; `--scope diary` with this limit fails instead. No omitted IDs appear in results, events or recovery details.

### Requirement: Replacement cannot damage omitted data

Import SHALL preflight partial input across batches and recheck in each transaction. Neither conflict mode may move an existing ID between scopes, modify excluded rows or infer deletion by absence. Keep ordinary within-selection identity, skip, replace and validation checks. Refuse unsafe conflicts rather than silently rewriting history or widening a package. Never bind a child to an unrelated local owner.

#### Scenario: A local ID is not a fallback
- **WHEN** a selected ID exists in an omitted scope or a version, vector, relation or evidence ID in a subset has no eligible input owner, even across a batch boundary
- **THEN** refuse cross-scope ID collisions and unmatched children with exit 3, not a local fallback. Drop intentionally excluded children without looking up omitted IDs locally. Retain normal skip/replay for identical included records. If a scope changes level mid-import, stop before committing a now-ineligible batch and report prior progress.

#### Scenario: Compare the destination before and after
- **WHEN** partial restore encounters shared entity aliases, different package code, broader local bindings, incoming links from an omitted scope or a locally unique current identity
- **THEN** reuse only compatible dependencies. Refuse unsafe changes with exit 3, preserving omitted records, versions, reference ownership, usage, vectors, duplicate pairs, bindings, projections, links and evidence baselines in both modes. No global pruning or reindex may change them. Refuse subset replacements losing local history or evidence absent from the selection.

### Requirement: Fail visibly within existing transfer bounds

Transfers SHALL respect 5 MiB inline JSONL, 8 MiB protocol frames including envelopes, batches of at most 1,000 rows and existing deadlines. No silent truncation, unbounded new ID reports or one-frame scope manifests. Fail with the violated limit and a practical remedy. Preflight selection metadata before writes; completed batches remain committed on later failure.

#### Scenario: Preserve the previous file and report partial progress
- **WHEN** `--out` is interrupted or fails to flush, an inline transfer exceeds its budget, or row 1,001 fails after the first batch committed
- **THEN** replace `--out` only after successful close of a private sibling file; preserve any existing file on failure. Reject oversized inline calls before output or writes and recommend the CLI. After a later batch fails report `recovery.committed`. Interruption exits 4. Redirection can truncate before memi starts; only successful streams are backups.

### Requirement: OKF publication needs a deliberate level

The CLI SHALL require one explicit literal scope and explicit `--privacy` at least as high as a non-normal target. Check the level from the scoped export snapshot before publishing. Do not inherit a read default. Never refresh or prune from an omitted scope or failed stream. OKF is a public copy without privacy enforcement, not a backup.

#### Scenario: Refuse accidental publication
- **WHEN** `memi export --format okf --scope diary --out ./site` targets a confidential scope, with no level or with `--privacy private`
- **THEN** exit 1 before writing, explain `--privacy confidential` and the disclosure risk, and leave the directory and manifest unchanged. With that explicit level and permission publish current pages with a warning; ordinary scopes need no extra flag.

### Requirement: Write authority is unchanged

Privacy SHALL NOT redirect writes or restrict their validation, sync or maintenance. Do not expose otherwise omitted neighbours through response decorations or conflict diagnostics.

#### Scenario: Write and maintain deliberately
- **WHEN** a confidential scope receives a write, a managed sync, a consolidation or a maintenance request
- **THEN** ordinary scope checks, same-scope evidence and duplicate handling still apply, writes are not diverted, and the new records and insights stay out of broad reads below confidential
