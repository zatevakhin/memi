# typed-memory Specification

## Purpose
Let people and agents capture incomplete assertions, structure them later, and maintain current records and occurrences through one shared write operation.

## Requirements

### Requirement: A typed write follows the active definition

`memi write --in -` and `memory_write` SHALL accept a single JSON object with optional `type`, `fields` and authored `text`. A type supplies its kind, behavior and field defaults. Unknown types, conflicting kinds, undeclared field names or fields without a type SHALL fail with `invalid_argument` and a catalog lookup hint. No type or catalog lookup SHALL be required for plain text.

#### Scenario: One promise in one call
- **WHEN** `memory_write` receives `{"type":"commitment","text":"Review the proposal","fields":{"responsible":"person:me","beneficiary":"agent:reviewer"}}` where both entity types are active and the status default is `open`
- **THEN** the committed result includes a public ID, version 1, the package kind, status `open` and both canonical entity mentions without separate registration or linking

#### Scenario: Typo is not a new domain
- **WHEN** a caller supplies `statuz` instead of `status` or names an unbound type
- **THEN** the request fails before writing, identifies the offending name and points to `memory_catalog` or `memi catalog` for the effective scope

### Requirement: Incomplete assertions remain recoverable

Missing required fields and malformed declared values SHALL yield `validation.status: incomplete` with per-field issues, including rejected input and a reason. Optional omissions SHALL be valid. Invalid values SHALL NOT enter authoritative `fields`, query predicates, identity, entity mentions or relations. Completion SHALL clear resolved issues without changing lifecycle or evidence support. A capture needs some authored content or supplied field data.

#### Scenario: Capture first and clarify later
- **WHEN** a promise has no known beneficiary and `due` is `2027-02-31`
- **THEN** the write succeeds with visible issues for both fields, the submitted date is recoverable but not orderable as a date, and supplying a real beneficiary and valid date later yields `complete` on the same ID

#### Scenario: A bad patch cannot erase good data
- **WHEN** a writer supplies an invalid new deadline for a record with a valid deadline
- **THEN** the old value remains authoritative, the rejected input and reason are visible as an unresolved issue in JSON and text, and history preserves the pre-edit version

### Requirement: Rendering never makes agents maintain a duplicate description

`text` SHALL be the only optional authored body on a typed record. `rendered_text` SHALL combine deterministic labeled valid fields in name order with that body once. Typed summaries, default search snippets, full-text matches, briefings and embedding inputs SHALL use current rendered content, not a second editable copy. Purely unstructured records SHALL keep their existing text and summary behavior.

#### Scenario: Capacity changes without rewriting prose
- **WHEN** an agent updates `ram_gb` from 64 to 128 on `machine` with text "Development host" and no other mentions of 64
- **THEN** `memi get` still shows the authored text, the new rendering contains 128 instead of 64, keyword search no longer matches 64, and only the old version retains the original rendering

#### Scenario: A record made only of fields
- **WHEN** a valid machine is written without `text` and later only its pin changes
- **THEN** its generated description is searchable, only changed embedding inputs require re-embedding and the pin edit does not queue new vectors

### Requirement: Patches preserve identity and history

An `id` write SHALL patch only supplied values, merging `fields` by name, clearing a value on explicit null and leaving omitted fields unchanged. `expected_version` SHALL guard against concurrent edits. A changed record SHALL advance one version and retain the prior data, validation, definition revision, rendering and attribution in history. Writes SHALL NOT infer real-world events from database changes.

#### Scenario: Concurrent agents update a promise
- **WHEN** one agent marks version 2 done and another changes the due date using `expected_version:2`
- **THEN** the second gets `conflict` with the allowed current ID, version and fields, no partial edit occurs and history contains exactly one version 2

#### Scenario: Clear an uncertain date
- **WHEN** an agent patches only `due:null`
- **THEN** the old deadline is cleared without reapplying a default or losing other fields, references or authored text

### Requirement: Record and event occurrences are distinct

A create for behavior `record` or `event` SHALL allocate an independent ID even for identical prose or fields. A scope-local idempotency key SHALL suppress retries rather than impose domain identity. A correction to an existing event SHALL require an explicit target, retaining history. Retry content checks SHALL include typed inputs, not just text.

#### Scenario: Two identical visits and a retry
- **WHEN** identical event captures have keys `v1` and `v2`, then `v2` is retried and sent again with altered fields
- **THEN** there are two occurrences, the retry reuses the second ID and the altered request reports `content_matches:false` without updating it

### Requirement: Current identity is scoped and conflict-safe

For `current`, the canonical tuple of literal scope, type and declared identity fields SHALL identify at most one live owner. Missing or invalid components SHALL NOT match another incomplete record. Complete keys create when absent; matching without an ID SHALL return `conflict` with the existing ID and version unless `on_match:patch` is declared. A supplied version guard SHALL always win over that setting.

#### Scenario: Named patch resolves aliases
- **WHEN** `machine` permits matching patches and a second write supplies only an alias for the original host and new RAM
- **THEN** it updates the same ID without losing the OS, while a write in another scope creates an independent record

#### Scenario: Safe default and competing writers
- **WHEN** two simultaneous creates target the same complete identity with the default match policy
- **THEN** exactly one succeeds, the other reports a conflict and neither silently edits the other's assertion

#### Scenario: Reactivation cannot claim a taken key
- **WHEN** a restore, key completion, edit, import or reactivation would create a second live owner
- **THEN** that mutation is refused with `conflict`, neither record is merged and an explicit same-key replacement can transfer ownership atomically

### Requirement: Field mentions and derived relations follow their evidence

Valid entity fields SHALL contribute canonical mentions alongside explicit ones. A type's `derive` rules SHALL project declared relations between entity fields of live records, labeled with supporting record IDs in `get` and `graph`. Relation scope, evidence visibility and validity rules SHALL apply. Derived links SHALL NOT be independently editable or asserted from unresolved values.

#### Scenario: One changed job cannot erase another claim
- **WHEN** two employment records and a manual link support the same `works_at` relation, then one record changes employer and the other is forgotten
- **THEN** only the relevant projections change, the manual link and explicit mentions remain, and restricted graph readers see no hidden support or counts

### Requirement: Evidence can be attached without consolidation

`evidence` SHALL accept live same-scope memory IDs, capturing their versions at write time. `get`, `query` and `recall` SHALL expose the evidence and its support using the same state and ancestry checks as insights. Questionable derivatives SHALL warn and stay out of automatic context. Linking evidence SHALL NOT silently mark a source consolidated, change its kind or propagate its contents after purge.

#### Scenario: Two claims share one conversation
- **WHEN** a birthday fact and a commitment both cite a conversation, then the original assertion is materially edited
- **THEN** both records need review, remain independently editable, and do not imply that either is a consolidation or that the event happened twice

### Requirement: A multi-record capture is atomic

A write with `writes` SHALL use one literal scope and commit all items or none. Distinct local `as` labels SHALL resolve earlier results as `$label` in `evidence` only. Responses SHALL map ordered items to durable IDs and versions. Unknown, reused or forward labels and hard item failures SHALL abort with the failing index. Incomplete assertions are successful items. `memi exec` SHALL remain a separate non-atomic command stream.

#### Scenario: One call records an event and its effects
- **WHEN** the first item is an event labeled `meeting` and two later items have `evidence:["$meeting"]`
- **THEN** all three commit, both children cite the first permanent ID, and no placeholder appears in history, events or export

#### Scenario: Failure rolls back derived work
- **WHEN** a last item references an unknown label or loses a version race
- **THEN** no item commits, including mentions, projections, usage, versions, idempotency keys, events and embedding work

### Requirement: Formalization is optional and repeatable

An agent SHALL be able to type an untyped record by ID with `expected_version`, retaining ID, links, references, provenance and history. It SHALL be able to replace redundant prose explicitly in the same patch. A multi-claim source SHALL be preservable as evidence for independent typed children. Applying a package alone SHALL NOT rewrite memories. Managed-source restrictions SHALL still apply.

#### Scenario: Promote a note without rewriting history
- **WHEN** an agent converts "Desk has 64 GB" to `machine` with structured capacity and clears redundant text
- **THEN** the same ID appears in typed queries, the original text is available in history, the authored body is empty and a subsequent capacity edit has no stale current prose

#### Scenario: Generic agent migration instructions
- **WHEN** an agent follows the shipped guide on an unfamiliar store without a model inside memi
- **THEN** it can inventory scopes and active definitions, page untyped records passively, propose and sample a mapping, separate promotions from splits and skips, apply approved batches with concurrency guards and retry keys, and report conflicts, missing evidence and before/after counts without exposing private data in shared examples
