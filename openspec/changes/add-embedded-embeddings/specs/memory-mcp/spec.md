## MODIFIED Requirements

### Requirement: A health resource reports server state

The server SHALL offer `memi://health`, listed by `resources/list`: JSON with server version and uptime, store status, embedding state (`ok`, `degraded`, `reembedding` or `disabled`) with last error, worker state, embedded, pending and failed counts, provider, model and dimension. For local inference include model state, engine, requested and active device, backend, optional device name and fallback reason. Reading health SHALL NOT initiate inference or acquisition.

#### Scenario: Health resource
- **WHEN** a client reads `memi://health` while the embedding endpoint is down and 3 memories are pending
- **THEN** it receives JSON with the server version and uptime, `store` `ok`, the embedding state `degraded` with the endpoint error, the worker state, `pending` 3, `failed` 0, and the configured model and dimension

#### Scenario: Local status without a URL
- **WHEN** a client reads `memi://health` or calls `memory_embeddings` with action `status` where permitted after automatic selection falls back to CPU
- **THEN** provider, actual CPU execution, fallback reason and coverage agree with `memi embeddings status`, without inventing a URL or exposing credentials

### Requirement: Server instructions describe this memory

Initialization `instructions` SHALL begin with the habits, within the first 512 characters: context at the start, recall before asking the person, saving at once and before stopping. Then they SHALL describe the effective profile, read-only status, allowed scopes when restricted, search and write defaults, semantic availability and any degradation reason. They SHALL recommend only tools the session can call. An unconsolidated count alone SHALL NOT mandate consolidation.

#### Scenario: Habits come first
- **WHEN** a session with the built-in agent profile initializes
- **THEN** the first 512 characters of the instructions name `memory_context`, `memory_recall`, `memory_write` and the skill

#### Scenario: No embedding endpoint
- **WHEN** a session initializes without either provider configured
- **THEN** the instructions explain why semantic retrieval is off and keyword recall remains available

#### Scenario: Local semantic search is discoverable
- **WHEN** a session initializes with the local provider configured but no HTTP endpoint
- **THEN** it describes local semantic availability or the actual degradation reason, never a missing URL, and the primary tool list is unchanged

#### Scenario: Reader guidance matches the available tools
- **WHEN** the built-in reader initializes without configured scope defaults
- **THEN** instructions explain discovery across allowed scopes without asking it to store, mark used or consolidate records
