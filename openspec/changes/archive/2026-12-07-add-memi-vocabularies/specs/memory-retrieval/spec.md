## MODIFIED Requirements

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
