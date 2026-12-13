## ADDED Requirements

### Requirement: Schema 3 preserves existing knowledge

Fresh and upgraded stores SHALL report schema 3. Upgrade from schema 2 SHALL preserve memory and version contents, scopes, IDs, timestamps, state, usage, keys, managed sources, vocabularies, entities, links, event sequence and reusable embeddings. Older data SHALL have unknown new attribution, descriptions and evidence baselines and no attachments. The existing pre-listen backup and atomic upgrade contract SHALL cover the whole chain.

#### Scenario: Upgrade a populated store once
- **WHEN** `memi serve` starts on a populated schema 2 store and restarts with unchanged embedding settings
- **THEN** the original schema 2 backup opens independently, only one backup was created, schema 3 reads return the original knowledge, history and counters, idempotent retries still reuse IDs and no vector rebuild is requested

#### Scenario: One transaction from schema 1
- **WHEN** a schema 1 store upgrades through the existing vocabulary conversion
- **THEN** the server exposes only schema 3, with one pre-upgrade schema 1 backup and the existing schema 2 conversion guarantees

#### Scenario: A failed upgrade is recoverable
- **WHEN** backup creation fails or the schema 3 step fails after an earlier step succeeded in the same transaction
- **THEN** no listener accepts requests, the original store is unchanged at its starting version, and any completed backup remains available

#### Scenario: Fresh and migrated stores agree
- **WHEN** a fresh store and an upgraded store receive the same new scope description, attributed record, attachment and consolidation
- **THEN** both support the same writes, searches, history and support checks
