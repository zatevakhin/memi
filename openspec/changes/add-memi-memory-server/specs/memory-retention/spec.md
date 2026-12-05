# memory-retention Specification

## Purpose

Defines how memories leave the active set and how that stays reversible until a confirmed purge.
Covers forget and restore, purge and expiry. memi removes nothing on its own: the agent or the user
decides. Insights stay consistent when their sources leave.

## ADDED Requirements

### Requirement: Forget is reversible

`forget` SHALL mark up to 100 memories `forgotten`, with an optional reason, and SHALL delete nothing. Forgotten memories SHALL be left out of recall, context, similarity and default listings. `restore` SHALL return a forgotten memory to the state it had before, without re-embedding it.

#### Scenario: Forget then restore
- **WHEN** `memi forget <id> --reason "wrong project"` runs, then `memi restore <id>`
- **THEN** after the first command recall no longer returns the memory and `memi get <id> --include-forgotten` shows `state` `forgotten`; after the second, the memory is live and recalled, with its previous `embedding.state`

#### Scenario: Forgetting an unknown memory
- **WHEN** `memi forget <unknown-id>` runs
- **THEN** memi exits 3 with error code `not_found`

### Requirement: Purge permanently deletes forgotten memories

`purge` SHALL permanently delete forgotten memories, given by ID or as those forgotten before an age. With them it SHALL delete their versions, vectors, near-duplicate records, idempotency keys, and links, except the `derived_from` links of insights. It SHALL require confirmation (`--yes` on the CLI, `confirm` true over MCP). Purging a memory that is not forgotten SHALL fail with `invalid_state`.

#### Scenario: Purge needs confirmation
- **WHEN** `memi purge <id>` runs without `--yes`
- **THEN** memi exits 1 with error code `confirmation_required`, and the memory still exists

#### Scenario: Live memory cannot be purged
- **WHEN** `memi purge <live-id> --yes` runs
- **THEN** memi exits 3 with error code `invalid_state`, and the memory is unchanged

#### Scenario: Purge by age
- **WHEN** two memories were forgotten 40 days ago and one 5 days ago, and `memi purge --forgotten-before 30d --yes` runs
- **THEN** the two older memories are deleted, and the result lists their IDs

### Requirement: Purged content leaves no trace

After a purge, no memi operation SHALL return the purged text, summary, topics, entities or metadata, and full-text search SHALL not match them. With `--vacuum`, once the purge has returned, neither the database file nor its write-ahead log SHALL contain the purged text. The purge event SHALL carry only IDs and the scope.

#### Scenario: Vacuumed purge
- **WHEN** a memory with the text "zebra-canary-42" is forgotten, then purged with `--yes --vacuum`
- **THEN** after the command exits 0, a byte search for "zebra-canary-42" in the database file and its `-wal` file finds nothing

#### Scenario: Purged memory is gone everywhere
- **WHEN** a purged memory's ID is passed to `memi get`
- **THEN** memi exits 3 with error code `not_found`

### Requirement: Memories can expire

A memory remembered or updated with `ttl` or `expires_at` SHALL report `state` `expired` once that time has passed. From then on it SHALL be left out of recall, context and default listings, until an update moves `expires_at` into the future or clears it. Expired memories SHALL stay stored until they are forgotten and purged. `list --state expired` SHALL find them.

#### Scenario: Short-lived note
- **WHEN** `memi remember --ttl 1s "temp token rotated"` runs, and recall runs 2 seconds later
- **THEN** recall does not return the memory, and `memi get <id>` shows `state` `expired`

#### Scenario: Expired memories can be cleaned up
- **WHEN** two memories have expired and `memi list --state expired` runs
- **THEN** both are listed, and `memi forget` followed by `memi purge --yes` removes them

### Requirement: Insights stay consistent when sources leave

Forgetting or purging a source memory SHALL never change or remove the insights derived from it. An insight's `derived_from` SHALL keep listing every source, with its current state; a purged source shows state `purged`. Forgetting one source SHALL leave the consolidation status of the other sources unchanged.

#### Scenario: Purged source remains cited
- **WHEN** an insight is derived from `<a>` and `<b>`, and `<a>` is forgotten and purged
- **THEN** `memi get <insight>` lists `<a>` with state `purged` and `<b>` with state `live`, and the insight is still recalled
