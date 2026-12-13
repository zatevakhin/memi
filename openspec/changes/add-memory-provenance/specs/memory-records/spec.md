## ADDED Requirements

### Requirement: Attribution follows the assertion

`memi remember`, `memi update`, `memi supersede` and `memi consolidate` and their MCP tools SHALL accept optional `--recorded-by` (opaque nonempty string), `--origin` (`user`, `observed`, `inferred`, `imported`) and RFC 3339 `--observed-at`. JSON uses `recorded_by`, `origin`, `observed_at`. Memory JSON, version snapshots and full `get` text SHALL expose supplied values separately from `source` and creation time. Unset attribution SHALL remain unknown.

#### Scenario: An agent records a user's statement
- **WHEN** `memory_remember` stores a preference with `recorded_by:"agent:a"`, `origin:"user"` and an observation time before insertion
- **THEN** `memi get <id> --text` distinguishes the recorder, origin and both times, and the same facts appear in `memory_get` structured content

#### Scenario: Invalid provenance writes nothing
- **WHEN** an unsupported origin or malformed observation time is supplied
- **THEN** the operation fails with `invalid_argument` without changing the memory, its history or events

### Requirement: Supersession explains why knowledge changed

`memi supersede` and `memory_supersede` SHALL accept optional `--change-reason` (`change_reason`) of `changed`, `correction` or `refinement`. The replacement SHALL expose it in JSON and `get` text. Unset reason, new attribution and new references SHALL NOT be copied from the old record. The original, its links and existing inheritance rules for legacy fields SHALL be preserved.

#### Scenario: A correction does not invent an author
- **WHEN** `memi supersede <id> --change-reason correction "The service uses port 9001"` corrects an attributed fact with a reference
- **THEN** the replacement links to the old ID, reports `correction`, has unknown recorder and no references, and the old record retains its evidence

#### Scenario: A move is not a correction
- **WHEN** `memory_supersede` with `change_reason:"changed"` replaces an earlier location
- **THEN** the old location remains readable as superseded and the replacement says `changed` rather than `correction`

### Requirement: References attach to any memory

The four assertion writes SHALL accept `references`, an ordered array of objects with a nonblank opaque `locator` and optional `description`, via CLI `--references` JSON or MCP. Omission on update SHALL preserve attachments; a supplied array replaces them, including `[]` to clear. Memory JSON and full `get` text SHALL show attachments in order. Memi SHALL NOT read, resolve, execute or fetch a locator.

#### Scenario: Bookmark without another object type
- **WHEN** `memi remember --references '[{"locator":"archive://manuals/a","description":"Service manual"}]' "Manual for the workshop pump"` runs
- **THEN** a linkable note is returned, `memory_get` shows its attachment and no resource is fetched

#### Scenario: Edits retain historical evidence
- **WHEN** `memory_update` changes a fact's attribution and clears its references with the current `expected_version`
- **THEN** history preserves the original references and recorder, the current version advances without re-embedding, and retrying against the stale version fails with `conflict`

#### Scenario: Invalid attachment rejects a whole batch of attachments
- **WHEN** one attachment is valid and another locator is blank in a single `memory_remember` request
- **THEN** `invalid_argument` is returned and no memory or attachment is created

### Requirement: References can be found without crossing scope boundaries

`memi list --reference <locator>` and `memory_list` with `reference` SHALL select memories containing that exact locator under the normal scope, state and paging rules. Descriptions SHALL belong to individual attachments. Purge SHALL remove a record's attachments and their history without losing evidence on any other record.

#### Scenario: Shared and relative references
- **WHEN** two notes in `a` and one in `b` refer to `notes/manual.md` with distinct descriptions and `memi list --scope a --reference notes/manual.md` runs
- **THEN** only the two `a` notes appear with their own descriptions; purging one leaves the other findable and reveals nothing from `b`

### Requirement: Scopes have optional descriptions

`memi describe-scope <name> --description <text>` and admin `memory_describe_scope` with `name` and `description` SHALL set an existing literal scope's description, with an empty string clearing it. `memi scopes` and `memory_scopes` SHALL include `description` or null for visible scopes without changing selection or counts. Scope policy and read-only restrictions SHALL apply.

#### Scenario: Discover what a scope contains
- **WHEN** an admin sets the description of `docs` to "Service manuals" and then clears it
- **THEN** `memory_scopes` reports that text and then null; neither change creates a memory

#### Scenario: Scope description is not a scope creator
- **WHEN** an admin describes an unknown allowed scope or attempts a change on a read-only server
- **THEN** the calls fail with `not_found` and `read_only` respectively, and no scope is created

## MODIFIED Requirements

### Requirement: Folded duplicates report what was not applied

A remember folded as `exact_duplicate` SHALL include `differences`: every requested field whose value differs from the stored memory, with stored and requested values. Compare summary, kind, source, topics, entities, connections, importance, pinned, expiry, metadata, recorded_by, origin, observed_at and references. Memi SHALL NOT merge values on its own.

#### Scenario: Ignored fields are reported
- **WHEN** `memi remember --importance 0.5 "Uses pnpm"` runs, then `memi remember --importance high --topic tooling "Uses pnpm"`
- **THEN** the second result has `created` false and differences for importance (0.5 versus 0.8) and topic `tooling`; the stored memory is unchanged

#### Scenario: A second agent offers new evidence
- **WHEN** another recorder remembers the same text with a new reference
- **THEN** the response reports the differing recorder and attachments without overwriting the first assertion
