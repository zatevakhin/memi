## MODIFIED Requirements

### Requirement: Events carry identifiers, not content

An event SHALL have `seq`, `time`, `kind`, `scope`, the affected memory, entity, link or source IDs, and a small `data` object: counts, states, reasons, relation, role and vocabulary names, error codes. Events SHALL never contain memory text, summaries, topics, entities, entity keys, names or aliases, metadata, or vocabulary definitions.

#### Scenario: No content in events
- **WHEN** a memory with the text "zebra-canary-42" is remembered, updated and forgotten
- **THEN** none of the three events contains "zebra-canary-42"

#### Scenario: No entity keys in events
- **WHEN** a memory is remembered with entity `person:zebracanary`, the entity gets alias `person:zc` and name `Zebra`, and `link add` relates the memory to it with `about`
- **THEN** no event contains `zebracanary`, `zc` or `Zebra`, and the `link.added` event carries the memory's and the entity's IDs and `data.relation` `about`

### Requirement: Event kinds cover the memory lifecycle

memi SHALL emit these kinds:
- `memory.created`, `memory.updated`, `memory.superseded`, `memory.invalidated`, `memory.restored`, `memory.forgotten`, `memory.purged`, `memory.near_duplicate`;
- `insight.created`, with the IDs it was derived from;
- `link.added`, `link.removed`;
- `embedding.completed`, `embedding.failed`, `embedding.reindexed`;
- `source.synced`, `import.completed`;
- `vocabulary.changed`, `entity.changed`.

Usage changes (access, use, recall) SHALL emit no events.

#### Scenario: Consolidation event
- **WHEN** three memories are consolidated into an insight
- **THEN** an `insight.created` event carries the insight's ID and `data.derived_from` with the three source IDs

#### Scenario: Embedding completion
- **WHEN** the worker embeds a batch of memories
- **THEN** an `embedding.completed` event lists their IDs and the model

#### Scenario: Vocabulary and entity events
- **WHEN** `memi vocab add-type software ci --description x`, `memi vocab bind software 'project:*'` and `memi entity set host:node1 --name Node1` run
- **THEN** two `vocabulary.changed` events carry `data.vocabulary` `software` with actions `add_type` and `bind`, and one `entity.changed` event carries the entity's ID and action `set`
