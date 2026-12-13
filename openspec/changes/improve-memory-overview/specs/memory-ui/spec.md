## MODIFIED Requirements

### Requirement: The UI serves a read-only HTTP API

The UI listener SHALL serve the application at `/` and its bundled assets. `POST /api/<operation>` SHALL serve only `stats`, `scopes`, `list`, `get`, `history`, `recall`, `context`, `graph`, `embeddings.status` and `server.status`. `POST /api/map` SHALL serve the map projection and `GET /api/events` the change feed. The UI SHALL require no credentials and SHALL NOT check Origin or Host. All reads SHALL honor server scope policy.

#### Scenario: Embedded page and catalog reads
- **WHEN** a client with no credentials requests `/`, a referenced asset and `POST /api/stats`, with Origin and Host headers different from the listen address
- **THEN** the page and asset load, and the stats equal the catalog result for the same request

#### Scenario: UI refuses mutations
- **WHEN** a client tries `POST /api/remember`, `POST /api/used`, `POST /api/describe-scope`, `POST /api/embeddings.reindex` or `POST /api/server.stop`
- **THEN** each request returns HTTP 404 and no memory, usage, queue or server lifecycle state changes

#### Scenario: UI honors the existing scope policy
- **WHEN** the server allows only `work:*` and a UI client lists scopes or explicitly reads a memory or context from `global`
- **THEN** scope listings omit `global` and the explicit reads return `permission_denied` without disclosing memories

#### Scenario: UI serves the graph read
- **WHEN** a client calls `POST /api/graph`, then `POST /api/vocab.bind`, `/api/entity.set`, `/api/entity.list` and `/api/link.add`
- **THEN** the first equals the catalog result and records no usage and the others return HTTP 404 and change nothing

#### Scenario: Context preview is the actual briefing
- **WHEN** a user previews the same query, scopes and budget as a passive `memi context` request against the same state, policy, defaults, time and embedding responses
- **THEN** the Markdown, item order, IDs, reasons, searched scopes, counts, truncation and warnings agree, and usage remains unchanged after the flush interval

### Requirement: Overview describes the current store and server

Overview SHALL show live totals, Needs attention (insights requiring review, near-duplicates, failed embeddings), newest memories, recent replacements and scope groups with live, unconsolidated, pinned, insights and never-used counts. State and kind totals SHALL each occupy one row. Coverage, queue, endpoint health, re-embedding state, server and MCP state SHALL follow with secondary server details collapsed. Bounded counts SHALL visibly indicate overflow.

#### Scenario: Overview reflects the running server
- **WHEN** a fixture has several scopes, kinds and states, a pinned memory, a never-used memory and a re-embedding run with queued work
- **THEN** Overview shows the corresponding counts, coverage and re-embedding state, endpoint health and actual server and MCP states

#### Scenario: Overview shows what needs attention
- **WHEN** a fixture contains unsupported and changed-source insights, an unconsolidated preference, near-duplicates in two scopes and a failed embedding
- **THEN** the review and near-duplicate rows open the corresponding filtered Memories lists, failed count and last error are visible, and the preference alone does not count as needing review

#### Scenario: Overview groups scopes by prefix
- **WHEN** a fixture has grouped and ungrouped scopes, an empty scope, a forgotten-only scope and two scopes whose records are all superseded or expired
- **THEN** groups sum live counts and expand to their members, empty and forgotten-only scopes are absent, and the two scopes without live memories are folded

#### Scenario: A correction is distinguishable from a new fact
- **WHEN** the newest records include a replacement marked `correction`, one marked `changed` and a standalone fact
- **THEN** newest rows open detail, the replacements section shows the two reasons separately with links to their predecessors and identifies the sample searched, and excludes the standalone fact

## ADDED Requirements

### Requirement: People can inspect task context without changing it

`#context` SHALL accept a query, scope selection and budget. It SHALL show verbatim briefing text separately from ordered, inspectable items and show used versus available characters, searched scopes, selection reasons, warnings, truncation and degraded signals. It SHALL distinguish no matches, no fitting lines and request failure, discard stale replies and retain inputs when opening and closing detail.

#### Scenario: Understand a partial response
- **WHEN** a query falls back to keyword retrieval, skips an oversized item and omits an insight with changed sources
- **THEN** the user can see all three diagnostics outside the copyable text and inspect the cited records without changing the displayed briefing

#### Scenario: Empty and failed responses do not look alike
- **WHEN** successive requests return no candidates, no fitting candidates and then an error while a previous request completes late
- **THEN** each state is explained separately, and the late result never replaces the latest state

### Requirement: Evidence is inspectable in shared detail

Detail SHALL show available recorder, origin, observation time, source, copyable references, change reason and support alongside existing history and links. Users SHALL be able to trace a replacement or affected source and return to the original result. Unknown values SHALL NOT be guessed. Locators SHALL NOT be executed or fetched. Recall SHALL distinguish supporting leads and warnings from ranked results.

#### Scenario: Follow the evidence and return
- **WHEN** a user follows a changed premise from an insight to its replacement, examines a reference and goes Back
- **THEN** visible states and reasons identify the chain, missing evidence is marked unavailable, the prior selection is restored and no network request targets the locator

#### Scenario: A related lead is not another hit
- **WHEN** a user requests related leads in Recall and opens one via its shared entity
- **THEN** the lead shows the connection, the ranked list retains its original scores and length, and Back restores the original result

### Requirement: An entity has a readable knowledge view

A thing-centred Graph SHALL offer a paged view of visible memories mentioning the canonical entity, with current non-event records, events and explicit relationships distinguished. It SHALL identify scopes and show available scope descriptions, expose truncation, link to detail and retain existing graph navigation.

#### Scenario: Read beyond the graph sample
- **WHEN** an entity has more mentions than the graph displays, including historical events and records in a disallowed scope
- **THEN** pages reach allowed live mentions beyond the visual cap, distinguish events from current claims and never reveal disallowed records or descriptions

#### Scenario: Keyboard inspection at two widths
- **WHEN** a user opens an item from Context or an entity page by keyboard at 1024 and 1440 pixels and presses Escape
- **THEN** the shared drawer or column closes, focus returns to the initiating item and the request and page are preserved
