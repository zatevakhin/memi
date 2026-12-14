## REMOVED Requirements

### Requirement: Schema 3 preserves existing knowledge
**Reason**: Schema 3 is an upgrade input, no longer the fresh store or terminal version.
**Migration**: Run the existing ordered conversion steps followed by schema 4 under the same backup and transaction. Preserve schema 3's prior migration guarantees.

## ADDED Requirements

### Requirement: Schema 4 upgrades structure without interpreting content

Fresh and upgraded stores SHALL report schema 4. Every schema 3 memory and historical version SHALL remain untyped with empty fields. Preserve IDs, scopes, states, timestamps, text, summary, metadata, history, usage, keys, sources, provenance, references, evidence, entities, aliases, links, event sequence and reusable vectors. Convert vocabularies with their names, definitions, versions, history and bindings into packages. No agent or model SHALL be needed.

#### Scenario: An existing domain survives startup
- **WHEN** a schema 3 store contains a customized software vocabulary, overlapping bindings, a forgotten record, an insight, a note with metadata matching a new type and embedded records
- **THEN** the server exposes the original knowledge, custom rules and support, the note is still untyped, duplicate keys still resolve, and no existing vector rebuild is requested solely because of migration

#### Scenario: One backup for the full chain
- **WHEN** a schema 1, 2 or 3 store is upgraded and then restarted
- **THEN** one consistent pre-upgrade backup opens with its original server, all intermediate conversion guarantees hold, only schema 4 is served and the restart creates no further backup

#### Scenario: Upgrade failure is recoverable
- **WHEN** the backup fails, conversion cannot preserve a custom definition or a failure is injected in the last migration step
- **THEN** startup fails before serving, identifies the failure, leaves the original store unchanged and preserves any completed backup

#### Scenario: Fresh and migrated behavior agree
- **WHEN** the same package, typed writes, corrections and evidence links are applied to a fresh and a migrated store with equivalent inputs
- **THEN** both support the same validation, identity conflicts, history, searches and graph reads
