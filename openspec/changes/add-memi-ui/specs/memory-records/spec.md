# memory-records Delta

## ADDED Requirements

### Requirement: List can filter by literal text

`memi list --text-contains <text>` and `memory_list` with `text_contains` SHALL match a literal substring of the summary or text, folding ASCII case. The `list` request SHALL accept the same `text_contains` field. The predicate SHALL combine with all other filters before sorting and cursor paging; omitting it SHALL leave results unchanged.

#### Scenario: Literal text narrows the ordered list before paging
- **WHEN** a scope contains both matching and nonmatching records, and `memi list --text-contains 'a_b%' --limit 1` is paged with its cursor
- **THEN** only records with the literal substring (including `A_B%`) in summary or text are returned, in order, even when the newest records do not match

## MODIFIED Requirements

### Requirement: Get returns memories by ID

`get` SHALL return the memories for up to 100 IDs, each with its outgoing and incoming links and its embedding state. Unknown IDs SHALL be listed in `missing`. A request for a single unknown ID SHALL fail with `not_found`. Forgotten memories SHALL be returned only with `include_forgotten`. With `_meta.no_touch`, `memi get --no-touch`, or the optional boolean `no_touch` that `memory_get` advertises, `get` SHALL return the same data without recording access.

#### Scenario: Batch get reports missing IDs
- **WHEN** `memi get <known-id> <unknown-id>` runs
- **THEN** it exits 0 with one memory in `memories` and `<unknown-id>` in `missing`

#### Scenario: Single unknown ID is an error
- **WHEN** `memi get <unknown-id>` runs
- **THEN** memi exits 3 with error code `not_found`

#### Scenario: No-touch get works across surfaces
- **WHEN** the same known memory is read through the control protocol with `_meta.no_touch: true`, `memi get --no-touch <id>` and `memory_get` with `no_touch: true`
- **THEN** the same record is returned each time, `tools/list` shows `no_touch` as an optional boolean input of `memory_get`, and the access count and last-access timestamp stay unchanged after the usage flush, whereas a default `get` records access
