## MODIFIED Requirements

### Requirement: The store is migrated when the server starts

Before listening, the server SHALL migrate a store created by an older memi to the current schema, in one transaction, after writing a consistent copy of the store beside it as `<store>.schema<old>-<UTC time>.bak`. If the copy or the migration fails, the server SHALL exit and the store file SHALL stay unchanged. A store whose schema is newer than this memi knows SHALL make `memi serve` exit 2 with `schema_too_new`, and the file SHALL stay unchanged.

#### Scenario: Newer store is refused
- **WHEN** a store's schema version is greater than the binary's and `memi serve` starts
- **THEN** it exits 2 with error code `schema_too_new`, and the file is unchanged

#### Scenario: Schema 1 store is migrated with a backup
- **WHEN** `memi serve` starts on a schema 1 store holding memories with entities `person:Alex` and `Node1` and a `related` link
- **THEN** a `memi.db.schema1-<time>.bak` file opens as the unchanged schema 1 store, the server answers `memi get` with both memories unchanged and the link, and `memi entity show person:alex` returns the entity

#### Scenario: Failed migration leaves the store unchanged
- **WHEN** the migration of a schema 1 store fails part-way through
- **THEN** `memi serve` exits with an error, and the store file still has schema 1 and the same bytes as before the start
