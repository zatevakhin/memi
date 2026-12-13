## MODIFIED Requirements

### Requirement: Every memory belongs to one scope

Every memory SHALL belong to exactly one scope: a non-empty UTF-8 string of at most 512 bytes with no control characters. Scopes SHALL remain opaque, matched exactly and created by the first write. The literal default for a write SHALL be `--scope`, else `MEMI_SCOPE`, else the configured `default_scope`, else `global`. Only `recall` and `context` gain the unconfigured discovery fallback in memory-retrieval; other operations SHALL retain their existing defaults.

#### Scenario: Default scope is used when none is given
- **WHEN** `memi remember "Prefers dark mode"` runs with no scope or configured default
- **THEN** it writes to `global`, even when other scopes exist

#### Scenario: Environment selects the default scope
- **WHEN** `memi remember "Uses tokio"` runs with `MEMI_SCOPE=project:demo`
- **THEN** the returned memory has `scope` `project:demo`

#### Scenario: Invalid scope is rejected
- **WHEN** `memi remember --scope "" "x"` runs
- **THEN** it exits 1 with `invalid_argument` and stores nothing

#### Scenario: Scopes are opaque
- **WHEN** `memi remember --scope ./app "x"` and `memi remember --scope @here "y"` run
- **THEN** both names are stored literally without path resolution

## ADDED Requirements

### Requirement: Cursor boundaries preserve the stored order

For an unchanged result set, following `next_cursor` through `memi list` or `memory_list` SHALL yield each matching ID exactly once, in the same order as an unpaged result, including ties and imported RFC 3339 values with differing fractional precision.

#### Scenario: Imported submicrosecond boundary
- **WHEN** two matching records share `2025-01-01T00:00:00.123456789Z`, another has `.1234567Z` at that second, and callers page with limit 1 for `newest`, `oldest` and `last_used`
- **THEN** each traversal terminates after three rows, with all three IDs distinct and in the requested order
