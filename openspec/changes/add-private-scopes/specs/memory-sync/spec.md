## ADDED Requirements

### Requirement: Plain JSONL is the all-level backup

`memi export` and `memory_export` SHALL include every allowed scope regardless of read defaults. No selectors means the existing format 4 backup, not a byte copy. Preserve the existing `--include-forgotten` and `--include-vectors` options. Write `privacy` on each scope row. Import processes the whole file under existing permissions, even when it came from a selective export. Never replay the event log, usage from reading the file or executable definitions as actions.

#### Scenario: An ordinary read is not a backup
- **WHEN** a store with all levels, expired, inactive, superseded, invalidated and forgotten records is exported with a normal profile or `MEMI_SCOPE` set and imported into a fresh store
- **THEN** all allowed levels, descriptions, non-forgotten states, versions and saved definitions return; repeating with both inclusion flags also carries forgotten rows and compatible vectors, without usage changes, private adoption proof, queued jobs or historical events in the file

#### Scenario: Know what a backup means
- **WHEN** a user reads export and import help, MCP descriptions or the backup guide
- **THEN** each distinguishes all-level defaults, optional forgotten records and vectors, partial files, older readers ignoring privacy, empty-store restore versus merge, destructive replacement of included records, and interrupted imports retaining committed batches. Import help and the backup guide explain that import never lowers privacy and show `memi maintenance describe-scope SCOPE --privacy normal` for a deliberate change.

### Requirement: Select exports deliberately

JSONL export SHALL accept optional `privacy` and one literal `scope` via CLI (`--privacy`, `--scope`), protocol and MCP. No privacy argument means all three levels. A supplied level is an inclusive limit, never widened by naming a scope. Ignore read defaults and profile levels. Reject inherited `exec` selectors rather than silently broadening the export. Existing policy and read-only constraints remain binding.

#### Scenario: Select a level or a literal
- **WHEN** `memi export --privacy normal`, `--privacy private` and `--privacy confidential` run on the same unrestricted three-scope fixture
- **THEN** they include one, two and three levels respectively; `--scope diary` alone exports just private `diary`, also with `--privacy private`, but combining it with `--privacy normal` fails before output, naming the conflict

#### Scenario: No accidental expansion or empty replacement
- **WHEN** export receives `--scope 'notes:*'` or `--scope '*'`
- **THEN** it selects only that literal name, never matching children; a missing literal, repeated selector, unknown level, contradictory limit or empty filtered selection exits 1 before writes, a forbidden literal exits 3, and no existing output file changes

#### Scenario: An older server cannot silently ignore the selection
- **WHEN** a CLI or bridge cannot confirm server support for selective export or OKF publication
- **THEN** fail that request before output with `protocol_mismatch` and upgrade advice. Require advertised support in the control hello or MCP input schema, not merely protocol 2. Old clients ignoring new fields cannot provide this guarantee.

### Requirement: A selection identifies itself without naming omissions

Format and schema 4 headers SHALL add `partial` (true for explicit selection or restricted policy even when all rows fit), `included` and `omitted` counts of distinct allowed scopes by level. Count permitted scopes only. Never reveal denied counts, identifiers, paths or names. The header describes selection, not successful delivery. Missing fields mean unknown coverage.

#### Scenario: A file explains itself
- **WHEN** a normal selection includes two normal scopes and omits one private and two confidential scopes while policy also hides another
- **THEN** the header adds `{"partial":true,"included":{"normal":2},"omitted":{"private":1,"confidential":2}}`; count scopes across the allowed source, not just those with hits. CLI file results and MCP report selection. Import reports the file's partial flag and counts as supplied, not as instructions. A legacy header reports unknown coverage.

#### Scenario: No diagnostics inside a stream
- **WHEN** the same snapshot goes to stdout, `--out` and inline `memory_export`
- **THEN** JSONL agrees apart from header time; stdout contains only header and records, no footer, names of omissions or warnings. Send notices to stderr or outside `structuredContent.jsonl`. Ordinary format 4 readers can ignore the added fields but do not enforce them.

### Requirement: Partial exports close over selected records only

Export SHALL select before emitting dependent rows. Include selected scopes and descriptions, local definitions, eligible records and only their own versions and vectors. Verify snapshot ID and scope. No event rows. Never traverse a relation to add a scope. Require selected relation scope and both endpoints; omit excluded optional evidence. Do not serialize unprovable purged IDs in subsets.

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

### Requirement: Import always takes the whole file

`memi import --in FILE`, control import and `memory_import` SHALL process every supplied row under ordinary policy, validation and conflict rules, independent of read defaults. No import scope or privacy selectors. A partial file describes what the exporter included. Absence never requests deletion.

#### Scenario: Backup and merge
- **WHEN** a complete or partial file declares a different level for an existing scope
- **THEN** both `skip` and `replace` keep the higher level, regardless of batch boundaries, bindings or relations. A lower incoming level alone is not a conflict: continue the merge and report the retained level. New scopes take the supplied level. Notify live readers on change.

#### Scenario: Missing is not normal on an existing scope
- **WHEN** a format 4 file has no level for a scope
- **THEN** preserve the existing level even under `replace`, defaulting to normal only for new scopes. Unknown or conflicting declarations fail `invalid_argument` before any write, even beyond row 1,000.

### Requirement: Replacement cannot damage omitted data

Importing a partial file into a larger store SHALL retain ordinary `skip` and `replace` for supplied records within their own scope. Neither mode may move IDs between scopes or replace unrelated local data. If a new client or bridge cannot establish that the server supports partial-file safeguards, refuse a file marked `partial:true` before mutation with `protocol_mismatch` and upgrade advice.

#### Scenario: A local ID is not a fallback
- **WHEN** a partial file collides with an ID in a different scope or has a version, vector, relation or evidence row whose required owner is absent from the file
- **THEN** reject the conflict with exit 3 without attaching anything to an unrelated local ID. Accept a matching in-file owner across batches, including an identical record skipped on replay.

#### Scenario: A wider binding already covers the imported scope
- **WHEN** a partial file binds a compatible package to `work:a` and the destination already binds it to `work:*`
- **THEN** both `skip` and `replace` SHALL reuse that binding without adding a literal binding, changing the wildcard or refusing the import

#### Scenario: Compare the destination before and after
- **WHEN** the same partial file is imported into a larger store under `skip` and `replace`
- **THEN** compatible shared definitions are reused, incoming records follow the chosen conflict mode and missing local records and their links stay intact. Refuse changes that would overwrite shared aliases or packages, widen bindings, steal an identity or discard unsupplied local history or evidence.

### Requirement: A partial file may introduce a new thing with aliases

Under either conflict mode and existing permissions, import SHALL accept a new entity and its aliases together or not at all. Check ID ownership and compare keys and aliases under the type's case rules, including earlier incoming rows. Refuse collisions and changes to how stored entity mentions resolve across any scope or state, including unresolved mentions. Never extend an existing entity by import.

#### Scenario: An unrelated populated store accepts safe aliases
- **WHEN** a scoped export contains a new entity with two unused aliases and the destination has unrelated records and relations
- **THEN** import succeeds, both aliases resolve to the new entity, existing mentions stay unchanged and replay reuses it without duplicating aliases

#### Scenario: A new name would change existing knowledge
- **WHEN** a key shadows an alias, an alias collides with a key or alias, an ID belongs to another entity, or an unresolved local mention would now resolve
- **THEN** reject the entity with `conflict` before installing any of its names or attaching dependents. Check hidden and forgotten records too, without identifying them in the error.

#### Scenario: An existing thing would gain an alias
- **WHEN** the canonical key already exists and a partial file supplies an alias not already mapped to it
- **THEN** refuse that addition with `conflict` and suggest explicit `memi entity alias` before retrying. Reuse an otherwise compatible owner when all supplied aliases already belong to it; retain extra local aliases.

### Requirement: Fail visibly within existing transfer bounds

Transfers SHALL respect 5 MiB inline JSONL, 8 MiB protocol frames including envelopes, batches of at most 1,000 rows and existing deadlines. No silent truncation, unbounded new ID reports or one-frame scope manifests. Fail with the violated limit and a practical remedy. Completed batches remain committed on later failure.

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
