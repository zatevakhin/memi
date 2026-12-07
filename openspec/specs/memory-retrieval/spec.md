# memory-retrieval Specification

## Purpose
memi finds memories across scopes, named literally or by pattern (`*`, `prefix*`) within the access
policy, with keyword, semantic and hybrid recall. Ranking is explainable and can use activation
that decays over time; hybrid recall falls back to keyword search within a time budget when
embeddings are unavailable. This capability also covers context briefings, similarity search and
near-duplicate detection.

## Requirements

### Requirement: Recall has keyword, semantic and hybrid modes

`recall <query>` SHALL rank memories in one of three modes:
- `keyword`: full-text matching over summary, text, topics, entities and source, plus exact matches on
  normalized topics and entities;
- `semantic`: vector similarity to the stored vectors;
- `hybrid`, the default: both, fused into one ranking.

#### Scenario: Hybrid finds a paraphrase
- **WHEN** the memory "The user drives an automobile to work" is embedded, the embedding endpoint maps "car" and "automobile" to nearby vectors, and `memi recall "what car does the user have"` runs
- **THEN** the memory is among the results with `matched_by` containing `semantic`

#### Scenario: Keyword mode does not call the embedding endpoint
- **WHEN** `memi recall --mode keyword "postgres"` runs
- **THEN** the embedding endpoint receives no request, and memories containing "postgres" are returned

#### Scenario: Semantic mode ranks by similarity only
- **WHEN** `memi recall --mode semantic "automobile"` runs
- **THEN** every result has `matched_by` equal to `["semantic"]`

### Requirement: Keyword matching is multilingual and injection-safe

Keyword recall SHALL drop the stop words of the query's language (English under three words) and match inflected forms by stemming. A query token, read as for entities (memory-graph), is literal when it holds a letter or digit and an inner `.#!@/:` or a leading `-`; keyword candidates SHALL be ordered by their count of literal tokens in summary or text, ASCII case folded, then bm25. Full-text operators, quotes and parentheses in the query SHALL never cause a syntax error or act as operators.

#### Scenario: Inflections match
- **WHEN** a memory says "configuration of the build" and `memi recall --mode keyword "configuring"` runs
- **THEN** the memory is returned

#### Scenario: Operator words are plain text
- **WHEN** `memi recall --mode keyword 'NOT NEAR "unbalanced (quote'` runs
- **THEN** memi exits 0 with `ok` true

#### Scenario: Literal tokens rank first
- **WHEN** scope `project:demo` holds "demo --version prints 0.1.0", "demo version notes: demo prints the demo version" and "demo prints a banner, version 2 of the demo", and `memi recall --mode keyword --scope project:demo "demo --version prints 0.1.0"` runs
- **THEN** the first memory ranks first

### Requirement: Empty queries return recent memories

When a query has no keywords left after stop-word removal and is empty or whitespace, keyword recall SHALL return the most recent live memories of the searched scopes, newest first. In hybrid mode such a query SHALL NOT be sent to the embedding endpoint.

#### Scenario: Blank query
- **WHEN** `memi recall --mode keyword "   "` runs on a scope holding three memories
- **THEN** the three memories are returned newest first

### Requirement: Recall searches several scopes

`recall` SHALL search the scopes given with `scope` (repeatable; literal scopes or patterns, memory-records). Without one, it SHALL search the default scope and `global`, once each. Every result SHALL carry its memory's scope. The access policy SHALL apply to each literal scope. Without a requested scope, recall SHALL search only the members of that default set that the policy allows, and SHALL fail with `permission_denied` when it allows none of them.

#### Scenario: Default recall includes global
- **WHEN** the default scope is `project:/a`, memories exist in `project:/a`, `global` and `project:/b`, and `memi recall "x"` runs
- **THEN** results come only from `project:/a` and `global`

#### Scenario: Default recall skips disallowed defaults
- **WHEN** the policy allows `project:*`, the default scope is `project:/a`, and `memi recall "x"` runs
- **THEN** memi exits 0, and results come only from `project:/a`

#### Scenario: No allowed default scope
- **WHEN** the policy allows `project:*`, the default scope is `global`, and `memi recall "x"` runs
- **THEN** memi exits 3 with error code `permission_denied`

#### Scenario: Explicit scopes
- **WHEN** `memi recall --scope project:/b "x"` runs
- **THEN** results come only from `project:/b`

#### Scenario: Pattern scopes skip the defaults
- **WHEN** the default scope is `project:/a`, memories exist in `project:/a`, `global` and `project:/b`, and `memi recall --scope 'project:/b*' "x"` runs
- **THEN** results come only from `project:/b`

### Requirement: Recall returns only live memories by default

By default, recall SHALL return only live memories. It SHALL exclude forgotten memories always. It SHALL exclude superseded, invalidated, expired and inactive managed memories unless the request includes those states with `include`.

#### Scenario: Superseded fact is hidden
- **WHEN** "User lives in Berlin" was superseded by "User lives in Paris" and `memi recall "where does the user live"` runs
- **THEN** only the Paris memory is returned

#### Scenario: Superseded fact on request
- **WHEN** the same recall runs with `--include superseded`
- **THEN** both memories are returned, and the Berlin memory has `state` `superseded`

### Requirement: Recall accepts filters

`recall` SHALL accept the same filters as `list` for kind, topics, entities, entity types, created time and pinned. It SHALL also accept `min_importance`. Filters SHALL restrict the candidates before ranking, so they never reduce the number of results below `limit` when enough matching memories exist.

#### Scenario: Kind filter
- **WHEN** `memi recall --kind preference "editor"` runs
- **THEN** every result has `kind` `preference`

#### Scenario: Entity type filter in recall
- **WHEN** 15 memories mentioning `pr:` entities and 15 mentioning only `person:` entities match "review", and `memi recall --entity-type pr --limit 10 "review"` runs
- **THEN** 10 results are returned, each mentioning a `pr:` entity

### Requirement: Results cite memories and their matches

Each result SHALL contain:
- the memory, without its full text unless `include_text` is set;
- a `snippet` of at most 300 characters around the best match;
- `score`;
- `matched_by`: the signals that found it, from `keyword`, `semantic`, `topic` and `entity`;
- `neighbours`, as memory-graph specifies;
- `parts`, also without `explain`: the `keyword`, `semantic`, `structured`, `importance`, `activation` and `pinned` contributions, which sum to `score`.

`limit` SHALL be 1 to 100, default 10.

#### Scenario: Result shape
- **WHEN** `memi recall "postgres"` returns a memory
- **THEN** the result has the memory's `id`, `scope`, `summary` and `importance`, a `snippet` containing "postgres", a numeric `score`, and a non-empty `matched_by`

#### Scenario: Limit out of range
- **WHEN** `memi recall --limit 0 "x"` runs
- **THEN** memi exits 1 with error code `invalid_argument`

#### Scenario: Result without relations has empty neighbours
- **WHEN** `memi recall "postgres"` returns a memory with no links or relations
- **THEN** its `neighbours` is `{"total":0,"counts":{"out":{},"in":{}},"first":[]}`

#### Scenario: Every result carries its score parts
- **WHEN** `memi recall "postgres"` runs in hybrid mode with embeddings available and without `--explain`, then `memi recall --mode semantic "postgres"`
- **THEN** each result has `parts` with the six numbers summing to its `score` within 0.001, a signal that did not find it has 0, and in semantic mode `parts.semantic` equals `score`

### Requirement: Ranking combines relevance with importance, activation and pinning

The final score SHALL be a weighted sum of four parts: relevance from the fused ranking, importance, activation and pinning. Configurable defaults: relevance 0.70, importance 0.15, activation 0.10, pinned 0.05. Relevance SHALL be the fused value, its semantic part scaled by cosine similarity (at least 0), divided by the most the signals that ran can reach, not by the best candidate's. Importance, activation and pinning SHALL only re-rank memories that a relevance signal found.

#### Scenario: Importance breaks a relevance tie
- **WHEN** two memories match a query equally, have the same usage history, and have importance 0.9 and 0.2
- **THEN** the 0.9 memory ranks first

#### Scenario: Irrelevant important memory is not recalled
- **WHEN** a memory with importance 1.0 shares no keyword with the query and is not among the semantic candidates
- **THEN** it is not returned

#### Scenario: Unrelated query scores clearly lower
- **WHEN** the fake embedder is configured, scope `project:demo` holds "The staging database is Postgres 16", "Deploys run on Fridays" with topic `deploy`, and "Backups go to node1" with entity `host:node1`, all with importance 0.5, and `memi recall --scope project:demo "which postgres runs on staging"` and `memi recall --scope project:demo "favourite pizza topping"` run
- **THEN** the first top `score` belongs to the Postgres memory, and the second top `score`, if any, is below half of the first

### Requirement: Activation decays unless memories are used

A memory's activation SHALL grow with the number of times it was used and SHALL decay with the time since each use. Its uses are its creation, each update, each access by `get` or resource read, and each explicit `used` (memory-records). A memory that is never used SHALL decay from its creation. Activation SHALL only change ranking: no memory SHALL be hidden, forgotten or changed because of low activation.

#### Scenario: Used memory outranks an unused one
- **WHEN** two memories created 60 days ago match a query equally and have equal importance, and one of them was marked used 5 times in the last week
- **THEN** the used memory ranks first

#### Scenario: Unused memory fades
- **WHEN** two memories match a query equally, have equal importance, were never accessed, and were created 1 day and 300 days ago
- **THEN** the newer memory ranks first, and the older one is still returned

#### Scenario: An old memory used again recovers
- **WHEN** a memory created 300 days ago is fetched with `memi get` today, and another equally relevant memory was created 30 days ago and never used
- **THEN** the memory fetched today ranks first

### Requirement: Recall appearances are counted but do not boost by default

Each memory returned by recall SHALL have its `recall_count` incremented and its `last_recalled_at` set. A recall appearance SHALL count as a use for activation only when the configuration sets `recall_counts_as_use = true` (default false). Requests with `no_touch` SHALL record no usage at all.

#### Scenario: Appearances do not boost by default
- **WHEN** a memory is returned by 10 recalls and never fetched or marked used
- **THEN** its `recall_count` is 10, and its activation equals that of an identical memory that was never recalled

#### Scenario: Appearances boost when enabled
- **WHEN** `recall_counts_as_use = true` and the same 10 recalls run
- **THEN** the recalled memory's activation is higher than that of the identical memory never recalled

#### Scenario: Probes leave no trace
- **WHEN** `memi recall --no-touch "x"` and `memi get --no-touch <id>` run
- **THEN** no memory's usage counters change

### Requirement: Ranking is deterministic

For the same store state including usage counters, the same configuration, query, embedding vectors and evaluation time, recall SHALL return the same results in the same order. Equal scores SHALL be ordered by `created_at`, newest first, then by `id`, descending.

#### Scenario: Repeated recall is stable
- **WHEN** the same recall runs twice with `--no-touch` and no change in between
- **THEN** both results list the same IDs in the same order

### Requirement: Explain shows how each score was made

With `explain`, each result SHALL include:
- its keyword rank and score, its vector rank and similarity, and its topic and entity matches;
- the fused relevance;
- its importance, activation and pinned contributions, with the use count and last use behind its activation;
- the weights used.

Without `explain`, these fields SHALL be omitted. `explain` SHALL not change usage counters.

#### Scenario: Explain fields
- **WHEN** `memi recall --explain "postgres"` runs in hybrid mode with embeddings available
- **THEN** each result has an `explain` object with `keyword`, `semantic`, `fused`, `importance`, `activation`, `pinned` and `weights`, and a signal that did not find the result has a null rank

### Requirement: Insights are recalled with their sources

Recall SHALL include insights by default, and SHALL exclude them with `include_insights` false. Each insight result SHALL list the IDs it was derived from, together with each source's current state.

#### Scenario: Insight result lists sources
- **WHEN** an insight derived from `<a>` and `<b>` matches a query
- **THEN** its result has `derived_from` with `<a>` and `<b>` and their states

#### Scenario: Insights excluded
- **WHEN** `memi recall --no-insights "x"` runs
- **THEN** no result has `kind` `insight`

### Requirement: Recall degrades instead of blocking

Hybrid recall SHALL wait for the query embedding no longer than the semantic budget (default 1500 ms). It SHALL then answer from keyword and structured signals, with `degraded` naming the semantic signal and a reason: `endpoint_unavailable`, `endpoint_timeout`, `circuit_open` or `not_configured`. Semantic-mode recall SHALL instead fail with `embedding_unavailable`.

#### Scenario: Endpoint down
- **WHEN** the embedding endpoint refuses connections and `memi recall "postgres"` runs
- **THEN** memi exits 0 within 3 seconds with keyword results, and `degraded` contains `{"signal":"semantic","reason":"endpoint_unavailable"}`

#### Scenario: Endpoint slower than the budget
- **WHEN** the endpoint answers after 5 seconds and the semantic budget is 1500 ms
- **THEN** recall returns within 2.5 seconds with `degraded` reason `endpoint_timeout`

#### Scenario: Semantic mode fails without the endpoint
- **WHEN** the endpoint is down and `memi recall --mode semantic "x"` runs
- **THEN** memi exits 2 with error code `embedding_unavailable`

#### Scenario: Pending memories are found by keyword
- **WHEN** a memory has `embedding.state` `pending` and its text matches the query
- **THEN** hybrid recall returns it with `matched_by` containing `keyword`

### Requirement: Context briefings summarize a scope

`context` SHALL return a briefing for one or more scopes, in this order:
1. pinned memories;
2. insights, by importance and activation;
3. recent memories with importance of at least 0.7;
4. when `query` is given, recall results.

It SHALL stay within a character budget (default 4000) and never repeat a memory. Each line SHALL carry its memory's ID. The briefing SHALL come as Markdown `text` and as `items`. Being included in a briefing SHALL not count as a use.

#### Scenario: Pinned memories come first
- **WHEN** a scope has a pinned note, an insight and an important recent memory, and `memi context --scope s` runs
- **THEN** `items` lists the pinned note first, then the insight, then the recent memory, each with its section

#### Scenario: Budget is respected
- **WHEN** `memi context --scope s --budget 500` runs on a scope with 50 memories
- **THEN** `text` is at most 500 characters, and `truncated` is true

### Requirement: Similar memories can be listed

`similar` SHALL return the memories nearest to a stored memory's vectors, or to a given text, in the searched scopes. Each result SHALL have its cosine `similarity`. Results under `min_similarity` (default 0) SHALL be omitted. A memory that is not yet embedded SHALL fail with `embedding_pending`. A text query with the endpoint down SHALL fail with `embedding_unavailable`.

#### Scenario: Similar to a memory
- **WHEN** `memi similar <id> --limit 5` runs on an embedded memory
- **THEN** up to 5 other memories are returned in descending `similarity`, and `<id>` itself is not among them

#### Scenario: Pending memory
- **WHEN** `memi similar <id>` runs on a memory whose embedding is pending
- **THEN** memi exits 3 with error code `embedding_pending`

### Requirement: Near-duplicates are detected after embedding

When a memory has been embedded, memi SHALL record the other live memories of its scope whose similarity is at least the near-duplicate threshold (default 0.92). It SHALL show them as `near_duplicates` on `get`, and `list --has-near-duplicates` SHALL find them. It SHALL emit an event for them, and SHALL never merge, forget or change either memory.

#### Scenario: Paraphrase flagged
- **WHEN** "Use pnpm, not npm" and "We use pnpm instead of npm" are both embedded with similarity 0.95
- **THEN** `memi get` on either memory lists the other in `near_duplicates` with similarity 0.95, and both remain live
