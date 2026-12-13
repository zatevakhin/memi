## MODIFIED Requirements

### Requirement: Recall searches several scopes

`memi recall`, `memory_recall`, `memi context` and `memory_context` SHALL use the union of explicitly selected literals and patterns without adding defaults. Absent selection and absent any supplied default, they SHALL search as `--scope '*'` within policy. With a supplied default, recall SHALL retain the literal default plus `global` once each, skipping disallowed implicit scopes and failing with `permission_denied` if none are allowed. With a supplied default, context SHALL search that literal scope alone, including when a task query is present. Results SHALL identify scopes and report `searched_scopes` and warnings as in memory-records.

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

### Requirement: Ranking combines relevance with importance, activation and pinning

Keyword and hybrid ranking SHALL use match evidence first. Importance, activation and pinning SHALL be bounded contributions for relevant results only. The configurable default weights remain relevance 0.70, importance 0.15, activation 0.10 and pinned 0.05. Relevance SHALL account for the strength of the available signals, not normalize against the best returned memory. A nonpositive cosine alone SHALL NOT qualify a hybrid result. `parts` SHALL sum to `score` and agree with `explain`. Semantic-only ordering and empty-query recency SHALL remain unchanged.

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

### Requirement: Context briefings summarize a scope

`context` SHALL return Markdown `text` and ordered `items` for live memories, each ID once, each rendered line citing its ID. It SHALL count characters including separators against `budget` (default 4000), skip non-fitting lines, continue trying later candidates, and report `truncated` for budget omissions. It SHALL record no usage. With no nonblank query it SHALL prefer pins, then insights by importance and activation, then recent memories of importance at least 0.7. With a nonblank query it SHALL start with the highest ranked fitting match and include fitting matches across relevant scopes before repeating a scope. Pinning alone SHALL NOT admit unrelated records to a task briefing. Each item SHALL identify its scope and selection reason; the result SHALL report characters used and degraded retrieval signals.

#### Scenario: Pinned memories come first
- **WHEN** a scope has a pinned note, an insight and an important recent memory, and `memi context --scope s` runs
- **THEN** `items` lists the pin, insight and recent memory in that order with their sections

#### Scenario: Budget is respected
- **WHEN** `memi context --scope s --budget 500` runs with more than 500 characters of eligible lines
- **THEN** `text` fits, its character count equals `used_chars`, and `truncated` is true

#### Scenario: An oversized line does not end selection
- **WHEN** the first eligible line exceeds the budget but a later line fits, including its citation
- **THEN** only fitting lines appear, `truncated` is true and an all-oversized briefing returns empty text with `truncated` true

#### Scenario: Project requirements survive a full playbook
- **WHEN** shared pins alone exceed the budget, a project answer ranks first, a shared rule also matches, and enough room exists for those two lines in `memi context --scope shared --scope demo --query "release procedure"`
- **THEN** the project answer comes first, the relevant shared rule appears before a second project match, unrelated pins are absent and no usage counters change

#### Scenario: No task evidence
- **WHEN** task recall finds no candidates and pinned notes exist
- **THEN** `memory_context` returns no items rather than substituting a standing briefing

## ADDED Requirements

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
