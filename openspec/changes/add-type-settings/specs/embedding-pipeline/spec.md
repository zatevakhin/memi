## ADDED Requirements

### Requirement: Restore queues missing embeddings, not retained ones

The existing rule Unchanged content is not re-embedded still applies when compatible embeddings are stored. Dropping an embedding changes availability, not content. On restore to live, memi SHALL queue a missing embedding once if the type and store allow it, regardless of an unchanged fingerprint.

#### Scenario: Restore with and without a stored embedding
- **WHEN** two embedded notes are forgotten, one retaining its embedding and one dropping it, then both are restored live with unchanged content and a working provider
- **THEN** the first stays `embedded` without a request. The second is `pending`, found immediately by words and counted once as pending until fresh embeddings arrive. Old replies cannot fulfill that new request. With no provider or `embed = false`, restore is `disabled` instead.

### Requirement: Check type eligibility before any embedding work

For queueing, retries, reindexing, transfer and counts, live records in the embedding pipeline SHALL mean eligible live records. `embed = false` excludes the entire type in every state, including on restore. Return `embedding.state: disabled` with `reason: type` instead of `pending`, `failed` or `embedded`. Neither HTTP nor local inference may receive the record for embedding. This setting governs indexing, not arbitrary supplied query text.

#### Scenario: An excluded note still works by words
- **WHEN** `memi write --scope notes --type temporary --wait 5s "Keep the receipt"` runs with a configured provider, followed by `memi wait --ids <id>` and `memi embeddings reindex`
- **THEN** both waits succeed immediately for the note. No document embedding request, retry or reindex includes it. Keyword and hybrid word matches, `memi query` by field, topic and entity and explicit graph links still work. Semantic results, Map points and near-duplicate pairs never include it.

#### Scenario: Explain the missing signal once
- **WHEN** a reader inspects the excluded type through catalog, `get`, `memory_get`, type-filtered semantic search or `memi similar <id>`
- **THEN** explain once that the type is not embedded, not that inference failed. A semantic-only search cannot claim a word match. An anchor excluded by type fails `embedding_unavailable` with the reason. Do not repeat a warning per hit or expose omitted scopes.

### Requirement: Switching embedding changes existing coverage too

On disabling, remove existing embeddings, queue entries and near-duplicate pairs for the affected records in every state, including stale map and neighbour results. Ignore late successes and failures for old work. On enabling, queue eligible live records once when configured, otherwise use normal disabled behavior. Preserve records, versions and unrelated embeddings. The switch alone SHALL NOT require confirmation.

#### Scenario: Turn off during indexing and back on
- **WHEN** a type has embedded, pending and failed records, a delayed provider reply and a duplicate pair with another type, then its package switches embedding off
- **THEN** neither the old reply, a retry, an import with embeddings nor a provider restart restores excluded data. Other types keep their own embeddings. Re-enable, then restore one forgotten record; each eligible record enters the queue once, never during the off interval.

#### Scenario: Coverage during a provider switch
- **WHEN** two visible live records are eligible and three are excluded by type while a local model loads, an HTTP service fails or the provider changes
- **THEN** `memi stats`, `memi embeddings status`, `memi server status` and MCP health use a denominator of two, not five. Show the excluded count separately, not as pending, failed, missing or needing attention. An all-excluded selection explains why there is no coverage rather than dividing by zero.

### Requirement: Forgetting may discard the embedding

`forget.drop_embedding` defaults to false. When true, `memi maintenance forget`, `memory_forget` and automatic forgetting SHALL remove every embedding chunk, queue entry, retry and near-duplicate pair involving the record in the same commit. Report `embedding.state: disabled` with `reason: forgotten` while dropped; `embed = false` takes precedence. Keep the record, evidence, history and other records' embeddings. Expiry alone never drops an embedding.

#### Scenario: Drop without automatic forgetting
- **WHEN** a type has only `forget.drop_embedding = true` and a record expires
- **THEN** it stays expired with its stored embedding through later passes. Manual forgetting drops the embedding and queue entry; a failed forget rolls back both. With the default setting, forgetting retains the embedding.

#### Scenario: Automatic forgetting during inference
- **WHEN** automatic clean-up forgets records with `drop_embedding` enabled, including a failed record and one awaiting a reply
- **THEN** the forgotten IDs no longer contribute pending, failed or embedded counts to `memi stats` or `memi embeddings status`, no stale near-duplicate remains, and no late reply, retry, `memi embeddings reindex` or restart recreates an embedding for them while forgotten

#### Scenario: Apply to already forgotten records
- **WHEN** `memi package apply --in FILE --dry-run` or a binding preview enables `drop_embedding` for one live, one expired and two forgotten records with stored embeddings
- **THEN** report two affected records, not the number of chunks. Preview changes nothing. Applying this switch alone needs no confirmation, removes only those two embeddings and their queue entries and leaves history and dates untouched. Removing the switch does not recreate them before restore.
