## ADDED Requirements

### Requirement: Carry the reason for expiry through restore

JSONL SHALL preserve package settings and sufficient per-record information to distinguish an explicit end, explicit `none`, type expiry, the start of the waiting period and actual automatic forgetting. Do not rely on free-form reason text. A stored date without this information is manual; an absent date without it is not proof of an explicit override. Existing selection and evidence checks still apply.

#### Scenario: Restore a full backup
- **WHEN** `memi export --include-forgotten --include-vectors` is imported into an empty store at the same time
- **THEN** the same records are live, expired and forgotten, with the same remaining delay, ownership, manual choices, support and history. Import is not `maintenance restore`. A plain backup still omits forgotten records: missing evidence cannot establish support.

#### Scenario: Transfer only retained embeddings
- **WHEN** that export includes expired records, forgotten records with both `drop_embedding` choices and records of a type with `embed = false`
- **THEN** write embedding chunks only where retained. Reuse compatible stored embeddings, including those retained at expiry or forgetting. Never import an embedding for a record excluded by its destination type or forgotten with `drop_embedding = true`, even from an older file containing those chunks. Leave a forgotten record with no embedding unqueued until restore.

For package compatibility during import, memi SHALL disregard differences confined to valid `types.<name>.limits` settings. Keep the installed definition, report the package in `packages_differ` and preserve imported written summaries and field values regardless of local length limits. This exception SHALL NOT apply to any other definition difference or relax existing policy, binding, identity, alias, history or evidence checks.

#### Scenario: Merge with a different definition
- **WHEN** an import meets a different installed definition or a record already present under `skip` or `replace`
- **THEN** keep the installed definition, report the difference, respect skipped records and existing identity checks. Accepted records follow the destination rules from their original last change, preserving manual choices. Newly imposed clean-up starts a full delay. Length alone never blocks a restore. Do not apply a new retention rule to unrelated existing records through import without confirmation.

#### Scenario: Export a subset
- **WHEN** a selective export excludes a scope or evidence dependency
- **THEN** the existing exclusion and dependency rules win. No marker, timer, embedding or event for omitted data crosses the boundary. Missing evidence is not reclassified as confirmed.

### Requirement: Omit unused settings from stored definitions

A type using no new setting SHALL retain its existing definition shape. Keep schema 4 for this change and omit unset keys so 0.6.0 can open an otherwise compatible store without the new keys. No interpreter, provider, new dependency or special build is required. Do not promise that older writers will maintain new settings.

#### Scenario: Return to an older binary deliberately
- **WHEN** someone reads the Update section of `docs/guides/keep-it-running.md` and `CHANGELOG.md` before returning to 0.6.0 or older
- **THEN** both warn that unknown type keys can cause `store_unavailable` at startup, say to reapply definitions without the keys using the newer server first or restore the pre-update backup, and explain that removing settings does not recover forgotten records
