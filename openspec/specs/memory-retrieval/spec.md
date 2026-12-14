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

CLI and MCP recall and context SHALL report result scopes, `searched_scopes` and warnings as in memory-records. They SHALL use the union of selected literals and patterns, without defaults. Without either selection or supplied default they SHALL search as `--scope '*'` within policy. With only a supplied default, recall SHALL search its literal and `global` once each, skipping disallowed scopes or returning `permission_denied` if none remain; context SHALL use only the literal, even for a task.

#### Scenario: Discover without knowing a scope
- **WHEN** only `a` and `b` have matches, no default was configured, and policy allows only `a`
- **THEN** unscoped CLI and MCP recall and task context find `a`, report only `a` and reveal nothing about `b`

#### Scenario: Default recall includes global
- **WHEN** the default scope is `project:/a`, memories exist in `project:/a`, `global` and `project:/b`, and `memi recall "x"` runs
- **THEN** results come only from `project:/a` and `global`

#### Scenario: Default recall skips disallowed defaults
- **WHEN** the policy allows `project:*`, the default scope is `project:/a`, and `memi recall "x"` runs
- **THEN** memi exits 0 and searches only `project:/a`

#### Scenario: No allowed default scope
- **WHEN** the policy allows `project:*`, a profile explicitly defaults to `global`, and `memory_recall` is called without scopes
- **THEN** it fails with `permission_denied` rather than broadening the search

#### Scenario: Explicit scopes
- **WHEN** `memi recall --scope project:/b "x"` runs
- **THEN** results come only from `project:/b`

#### Scenario: Pattern scopes skip the defaults
- **WHEN** `memi recall --scope 'project:/b*' "x"` runs with a different default
- **THEN** only matching scopes are searched, even if none match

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

Keyword and hybrid SHALL rank by absolute match evidence, not relative to the best hit, with importance, activation and pins bounded and only boosting relevant hits. Weights remain configurable (defaults: 0.70 relevance, 0.15 importance, 0.10 activation, 0.05 pinning). A nonpositive cosine alone SHALL NOT admit a hybrid hit. `parts` SHALL sum to `score` and agree with `explain`. Semantic-only ordering and blank-query recency SHALL not change.

#### Scenario: Answer beats a shared word
- **WHEN** an ordinary fact says "Staging database runs Postgres 16", a high-importance pin says "Staging deploys require approval", and the query is "Which Postgres version runs on staging?"
- **THEN** the fact ranks first at default weights in keyword and degraded hybrid, and in hybrid when semantic evidence is equal, at limits 1 and 10

#### Scenario: Importance breaks a relevance tie
- **WHEN** two memories match equally, have the same age, usage and pin state and have importance 0.9 and 0.2
- **THEN** the 0.9 memory ranks first at default weights

#### Scenario: Irrelevant important memory is not recalled
- **WHEN** a pin of importance 1 has no keyword or structured match and has a missing, zero or negative semantic similarity
- **THEN** it is absent from hybrid results for a nonempty query

#### Scenario: Unrelated query scores clearly lower
- **WHEN** the fake embedder runs against "The staging database is Postgres 16", "Deploys run on Fridays" with topic `deploy`, and "Backups go to node1" with entity `host:node1`, all importance 0.5, for "which postgres runs on staging" and "favourite pizza topping"
- **THEN** Postgres ranks first for the first query and the second query has no hit or a top score below half the first query's top score

### Requirement: Activation decays unless memories are used

Activation SHALL decay from creation and increase with explicit `used` activity. Neither version count, edits, access count nor last access SHALL reinforce it. Recall appearances SHALL count only under `recall_counts_as_use`. Activation SHALL never hide, expire or change records.

#### Scenario: Used memory outranks an unused one
- **WHEN** two equally relevant memories with the same importance and pin state were created 60 days ago and one was marked used five times last week
- **THEN** the used memory ranks first at default weights

#### Scenario: Unused memory fades
- **WHEN** two otherwise equal unused memories were created 1 and 300 days ago
- **THEN** the newer one ranks first and the older one is still returned

#### Scenario: Inspection and maintenance are not reinforcement
- **WHEN** an old record gets metadata edits and `memi get` calls while an otherwise identical peer does not
- **THEN** at a fixed evaluation time `explain` reports equal activation, despite different versions and access counts

#### Scenario: An old memory used again recovers
- **WHEN** a 300-day-old memory is explicitly marked used today and an otherwise equal 30-day-old memory was never used
- **THEN** the explicitly used memory ranks first at default weights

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

`context` SHALL return ordered, unique live `items` with scope and selection reason and Markdown `text` citing each ID. It SHALL count characters and separators against `budget` (default 4000), skip non-fitting lines and try later ones, and report characters used, `truncated` for budget omissions and degraded signals. It SHALL record no usage. With no nonblank query it SHALL prefer pins, then insights by importance and activation, then recent memories with importance at least 0.7.

#### Scenario: Pinned memories come first
- **WHEN** a scope has a pinned note, an insight and an important recent memory, and `memi context --scope s` runs
- **THEN** `items` lists the pin, insight and recent memory in that order with their sections

#### Scenario: Budget is respected
- **WHEN** `memi context --scope s --budget 500` runs with more than 500 characters of eligible lines
- **THEN** `text` fits, its character count equals `used_chars`, and `truncated` is true

#### Scenario: An oversized line does not end selection
- **WHEN** the first eligible line exceeds the budget but a later line fits, including its citation
- **THEN** only fitting lines appear, `truncated` is true and an all-oversized briefing returns empty text with `truncated` true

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

### Requirement: Task briefings select relevant matches

With a nonblank query, context SHALL start with the highest ranked fitting match and include fitting matches across relevant scopes before repeating a scope. Pinning alone SHALL NOT admit unrelated memories.

#### Scenario: Project requirements survive a full playbook
- **WHEN** shared pins alone exceed the budget, a project answer ranks first, a shared rule also matches, and enough room exists for those two lines in `memi context --scope shared --scope demo --query "release procedure"`
- **THEN** the project answer comes first, the relevant shared rule appears before a second project match, unrelated pins are absent and no usage counters change

#### Scenario: No task evidence
- **WHEN** task recall finds no candidates and pinned notes exist
- **THEN** `memory_context` returns no items rather than substituting a standing briefing

### Requirement: Semantic fallback is visible through a JSON pipeline

On degraded recall or context, the JSON CLI SHALL also warn on stderr with signal and reason unless `--quiet`, preserving stdout and exit status. For `circuit_open`, `degraded` SHALL include remaining cooldown as `retry_after_ms`; CLI warnings, `--text` and MCP text SHALL state when another query can try again, not promise a scheduled retry. Query budget expiry SHALL remain `endpoint_timeout` and identify the expired budget in diagnostics.

#### Scenario: An empty fallback is not a definitive miss
- **WHEN** `memi --no-touch recall "manual"` has no keyword hits and the circuit has 12 seconds left
- **THEN** it exits 0 with one JSON object, empty `results` and semantic `circuit_open` with about 12000 ms remaining; stderr names the signal, reason and delay even when stdout is piped to `jq`

#### Scenario: A query timeout is not an open circuit
- **WHEN** one query exceeds its semantic budget below the failure threshold
- **THEN** text explains the expired query budget without a cooldown estimate; `--quiet` suppresses stderr but retains `endpoint_timeout` in JSON

### Requirement: Recall rows stay flat and shape changes are announced

CLI JSON and MCP structured recall SHALL expose the same flat memory fields in every mode. Every change to CLI or MCP JSON output shape SHALL include a note in the memi skill or changelog naming the affected fields, with old and new selectors for moved or renamed fields and replacements for removed fields where available.

#### Scenario: Duplicate checks read the same path across modes
- **WHEN** a known hit is returned by keyword, semantic, hybrid and degraded hybrid recall
- **THEN** `.results[].summary` and `.results[].id` are populated in each, and the change note documents `.results[].memory.summary` moving to `.results[].summary` and the new diagnostic fields

### Requirement: Retrieval quality can be checked manually

The documentation SHALL give an agent a generic procedure and report template for comparing retrieval on an isolated sample, without requiring a benchmark program or a particular external store.

#### Scenario: Compare two builds
- **WHEN** a reader follows the guide with the same examples, scopes, weights, model availability and budgets before and after a change
- **THEN** they can record expected and forbidden IDs, first and top-three hits, stale hits, no-answer cases, briefing coverage, truncation and degradation separately, using passive reads

### Requirement: Insights expose current support

`get`, `list` and `recall` SHALL expose `support` on insights. It is `supported` when every source is live with unchanged evidence and supported ancestry, `unsupported` when no direct source is live, otherwise `needs_review`. `derived_from` SHALL report each visible source's ID, state, captured version when known and reason for uncertainty. Unknown baselines or cycles SHALL NOT count as confirmed support. Status SHALL be computed without mutating records.

#### Scenario: Superseding one premise changes the conclusion's support
- **WHEN** staging and production both use version 15, they are consolidated into one insight, and the staging fact is superseded with version 16
- **THEN** `memory_get` shows `needs_review` with the superseded source and the remaining live source, without rewriting the insight or substituting a new premise

#### Scenario: Evidence revisions propagate through insights
- **WHEN** a live fact supports insight A, A supports insight B, and the fact is pinned and then its text is corrected in place
- **THEN** the pin alone leaves both supported; after correction both need review and A identifies the edited premise

#### Scenario: Unavailable and legacy evidence
- **WHEN** all sources of one insight are expired, forgotten, inactive, invalidated, purged or superseded and another migrated insight has live sources but no captured versions
- **THEN** the first is `unsupported`, the second `needs_review`, and no purged text is disclosed

### Requirement: Agents see support warnings before relying on an insight

`memi recall` and `memory_recall` SHALL keep affected insights searchable, rank supported evidence ahead of equally relevant questionable insights, and include a warning naming each returned affected ID and status in JSON and text. `get` and `list` text SHALL also identify affected IDs and status. `context` SHALL exclude affected insights even if pinned and warn about excluded candidates within the selection, without revealing restricted sources.

#### Scenario: A stale summary does not lead a briefing
- **WHEN** a pinned insight still says both environments use version 15 but its staging source was replaced and `memi context --query "staging version"` runs
- **THEN** the matching live replacement is eligible, the insight is absent from `items` and `text`, and the CLI and `memory_context` warning identifies the excluded insight

#### Scenario: Text-only clients can investigate
- **WHEN** `memory_recall` returns an unsupported insight and a text-only client reads it with `memory_get`
- **THEN** both renderings identify `unsupported` and the get output explains which visible premises became unavailable

#### Scenario: Review is actionable without modifying evidence
- **WHEN** `memi query --needs-review` or `memory_query` with `needs_review:true` runs
- **THEN** it pages only matching insights with `needs_review` or `unsupported` under the normal state and scope filters without changing usage
