# memory-retention Specification

## Purpose
Memories leave the active set through reversible forgetting or expiry; permanent deletion requires
an explicitly confirmed purge. Insights retain links to their sources even after those sources are
purged.

## Requirements

### Requirement: Forget is reversible

`forget` SHALL mark up to 100 memories `forgotten`, with an optional reason, and SHALL delete nothing. Forgotten memories SHALL be left out of recall, context, similarity and default listings. `restore` SHALL return a forgotten memory to the state it had before, without re-embedding it.

#### Scenario: Forget then restore
- **WHEN** `memi maintenance forget <id> --reason "wrong project"` runs, then `memi maintenance restore <id>`
- **THEN** after the first command recall no longer returns the memory and `memi get <id> --include-forgotten` shows `state` `forgotten`; after the second, the memory is live and recalled, with its previous `embedding.state`

#### Scenario: Forgetting an unknown memory
- **WHEN** `memi maintenance forget <unknown-id>` runs
- **THEN** memi exits 3 with error code `not_found`

### Requirement: Purge permanently deletes forgotten memories

`purge` SHALL permanently delete forgotten memories, given by ID or as those forgotten before an age. With them it SHALL delete their versions, vectors, near-duplicate records, idempotency keys, and relations, except the `derived_from` links of insights, and SHALL clear them as the evidence of other relations. It SHALL require confirmation (`--yes` on the CLI, `confirm` true over MCP). Purging a memory that is not forgotten SHALL fail with `invalid_state`.

#### Scenario: Purge needs confirmation
- **WHEN** `memi maintenance purge <id>` runs without `--yes`
- **THEN** memi exits 1 with error code `confirmation_required`, and the memory still exists

#### Scenario: Live memory cannot be purged
- **WHEN** `memi maintenance purge <live-id> --yes` runs
- **THEN** memi exits 3 with error code `invalid_state`, and the memory is unchanged

#### Scenario: Purge by age
- **WHEN** two memories were forgotten 40 days ago and one 5 days ago, and `memi maintenance purge --forgotten-before 30d --yes` runs
- **THEN** the two older memories are deleted, and the result lists their IDs

#### Scenario: Purge removes relations and evidence
- **WHEN** memory `<m>` has an `about` relation to `person:alex` and is the evidence of a `stacked_on` relation between two merge requests, and is forgotten and purged
- **THEN** `memi graph person:alex` has no edge from `<m>`, and the `stacked_on` relation remains without evidence

### Requirement: Purged content leaves no trace

After a purge, no memi operation SHALL return the purged text, summary, topics, entities or metadata, or an uncurated entity mentioned only by purged memories, and full-text search SHALL not match them. With `--vacuum`, once the purge has returned, neither the database file nor its write-ahead log SHALL contain the purged text, nor a word that only purged memories held, also not in the search index. The purge event SHALL carry only IDs and the scope.

#### Scenario: Vacuumed purge
- **WHEN** a memory with the text "zebra-canary-42" is forgotten, then purged with `--yes --vacuum`
- **THEN** after the command exits 0, a byte search for "zebra-canary-42" in the database file and its `-wal` file finds nothing

#### Scenario: Vacuumed purge leaves no word in the search index
- **WHEN** a memory with words of its own in the text, the summary, a topic, an entity and the source is forgotten, then purged with `--yes --vacuum`
- **THEN** a byte search for each of these words, as the search index stores them, finds nothing in the database file and its `-wal` file, before and after memi stops, and searches still find the other memories

#### Scenario: Purged memory is gone everywhere
- **WHEN** a purged memory's ID is passed to `memi get`
- **THEN** memi exits 3 with error code `not_found`

#### Scenario: Entity of a purged memory is gone
- **WHEN** the only memory mentioning `person:zebracanary` is forgotten and purged with `--yes --vacuum`
- **THEN** `memi entity show person:zebracanary` exits 3 with `not_found`, `memi entity list --match zebracanary` is empty, and the database file does not contain `zebracanary`

### Requirement: Memories can expire

A memory remembered or updated with `ttl` or `expires_at` SHALL report `state` `expired` once that time has passed. From then on it SHALL be left out of recall, context and default listings, until an update moves `expires_at` into the future or clears it. Expired memories SHALL stay stored until they are forgotten and purged. `list --state expired` SHALL find them.

#### Scenario: Short-lived note
- **WHEN** `memi write --ttl 1s "temp token rotated"` runs, and recall runs 2 seconds later
- **THEN** recall does not return the memory, and `memi get <id>` shows `state` `expired`

#### Scenario: Expired memories can be cleaned up
- **WHEN** two memories have expired and `memi query --state expired` runs
- **THEN** both are listed, and `memi maintenance forget` followed by `memi maintenance purge --yes` removes them

### Requirement: Insights stay consistent when sources leave

Forgetting or purging a source memory SHALL never change or remove the insights derived from it. An insight's `derived_from` SHALL keep listing every source, with its current state; a purged source shows state `purged`. Forgetting one source SHALL leave the consolidation status of the other sources unchanged.

#### Scenario: Purged source remains cited
- **WHEN** an insight is derived from `<a>` and `<b>`, and `<a>` is forgotten and purged
- **THEN** `memi get <insight>` lists `<a>` with state `purged` and `<b>` with state `live`, and the insight is still recalled
