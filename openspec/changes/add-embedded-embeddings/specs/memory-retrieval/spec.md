## MODIFIED Requirements

### Requirement: Recall degrades instead of blocking

Hybrid recall SHALL wait at most the semantic budget (default 3000 ms) including queueing, cold load and inference. On failure it SHALL use keyword and structured signals, naming `semantic` and the reason in `degraded`. Keep `not_configured`, `endpoint_unavailable`, `endpoint_timeout` and `circuit_open`; distinguish local `model_downloading`, `model_loading`, `model_unavailable`, `input_too_large` and `reembedding`. Semantic-only recall SHALL fail with `embedding_unavailable` when it cannot embed the query.

#### Scenario: Endpoint down
- **WHEN** the embedding endpoint refuses connections and `memi recall "postgres"` runs
- **THEN** memi exits 0 within 3 seconds with keyword results, and `degraded` contains `{"signal":"semantic","reason":"endpoint_unavailable"}`

#### Scenario: Endpoint slower than the budget
- **WHEN** the endpoint answers after 5 seconds and the semantic budget is 3000 ms
- **THEN** recall returns within 4.5 seconds with `degraded` reason `endpoint_timeout`

#### Scenario: Semantic mode fails without the endpoint
- **WHEN** HTTP inference is down and `memi recall --mode semantic "x"` runs
- **THEN** memi exits 2 with error code `embedding_unavailable`

#### Scenario: Pending memories are found by keyword
- **WHEN** a memory has `embedding.state` `pending` and its text matches the query
- **THEN** hybrid recall returns it with `matched_by` containing `keyword`

#### Scenario: Local cold start fits or falls back
- **WHEN** `memi recall "invoice"` or `memi context --query "invoice"` needs a model that is downloading, reloading or unavailable
- **THEN** it uses a ready result within budget or returns keyword and structured evidence without waiting longer, naming the local reason when known; an expired inference deadline retains `endpoint_timeout` and explains the budget rather than implying an HTTP failure

#### Scenario: Failed local inference is not a negative answer
- **WHEN** local inference is unavailable and `memi recall --mode semantic "invoice"` or `memory_recall` in semantic mode runs
- **THEN** the CLI exits 2 and both surfaces report `embedding_unavailable` with the local reason, never an empty success or a retry against another provider

## ADDED Requirements

### Requirement: Vector readers use only compatible data

Recall, context, similarity, duplicate suggestions and Map SHALL use only the current compatible generation. Keyword-only queries and local reads that need no new embedding SHALL NOT wake an unloaded model. A timed-out or cancelled query SHALL release its wait and discard late results; it SHALL NOT build an unbounded queue of abandoned work, publish stale vectors or turn a cancelled client into a provider outage.

#### Scenario: An idle model need not run for every read
- **WHEN** current compatible vectors exist and the model has unloaded, then a keyword query, a similarity lookup by embedded ID and a Map read without query text run
- **THEN** the requests use only existing data, the model remains unloaded and an uncached similarity request by text uses the same local provider as recall

#### Scenario: Stop during long inference
- **WHEN** clients cancel or time out during local inference and `memi server stop` is requested with background work pending
- **THEN** unrelated requests were not blocked behind abandoned work, shutdown respects the existing server deadline, committed records survive and only unfinished work resumes on restart
