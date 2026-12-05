# memory-ui Delta

## Purpose

Inspect memi's records, retrieval, embeddings and change feed in a browser without writing to the store or recording usage.

## ADDED Requirements

### Requirement: The UI serves a read-only HTTP API

The UI listener SHALL serve the application at `/` and its bundled assets. `POST /api/<operation>` SHALL serve only `stats`, `scopes`, `list`, `get`, `history`, `recall`, `embeddings.status` and `server.status`. `POST /api/map` SHALL serve the map projection and `GET /api/events` the change feed. The UI SHALL require no credentials and SHALL NOT check Origin or Host. All reads SHALL honor the server's scope policy.

#### Scenario: Embedded page and catalog reads
- **WHEN** a client with no credentials requests `/`, a referenced asset and `POST /api/stats`, with Origin and Host headers different from the listen address
- **THEN** the page and asset load, and the stats equal the catalog result for the same request

#### Scenario: UI refuses mutations
- **WHEN** a client tries `POST /api/remember`, `POST /api/used`, `POST /api/embeddings.reindex` or `POST /api/server.stop`
- **THEN** each request returns HTTP 404 and no memory, usage, queue or server lifecycle state changes

#### Scenario: UI honors the existing scope policy
- **WHEN** a server allows only `work:*` and a UI client lists scopes or explicitly reads a memory from `global`
- **THEN** scope listings omit `global` and the explicit read returns `permission_denied` without disclosing the memory

### Requirement: UI reads never record usage

UI reads, including linked records and the playground, SHALL NOT record accesses, uses or recall appearances, even if a request asks for usage tracking. Playground `recall` SHALL always return `explain` data for successful results.

#### Scenario: UI probes leave usage unchanged
- **WHEN** a UI client calls `get`, `history` and `recall` against matching memories, including requests that try to turn off `no_touch` or `explain`
- **THEN** recall returns explanations, and all three usage counts and their timestamps remain unchanged even after the usage flush interval

### Requirement: The listener streams the change feed as SSE

`GET /api/events` SHALL follow retained changes after `Last-Event-ID`; without it, it SHALL start at the current feed head. It SHALL send `text/event-stream` frames in sequence order, with `seq` as the SSE ID and the existing content-free event as data. It SHALL signal an expired cursor and end the stream; disconnecting SHALL cancel the follow.

#### Scenario: SSE sends only change events
- **WHEN** an SSE client connects and a second client creates and updates a memory, reads it, and produces server log lines
- **THEN** only the feed events arrive, promptly and in order, with their sequence numbers as SSE IDs and no memory content or server logs

#### Scenario: SSE resumes after the last sequence
- **WHEN** an SSE client disconnects and reconnects with `Last-Event-ID` while its cursor is retained
- **THEN** it receives later changes in order without replaying the last delivered event

#### Scenario: SSE reports a retention gap
- **WHEN** an SSE client reconnects with an expired cursor
- **THEN** it receives `cursor_expired` with `oldest_seq` and the stream ends

### Requirement: The shell resolves its theme before first paint

The shell SHALL offer Auto, Light and Dark. Auto SHALL be the default and follow changes in `prefers-color-scheme`. The choice SHALL persist in `localStorage` and determine the first paint after reload. The Map SHALL use the same resolved theme.

#### Scenario: Auto follows the browser scheme
- **WHEN** the app opens with no saved preference and the browser changes its preferred scheme
- **THEN** the first paint matches the initial scheme and the app changes to the new scheme without a reload

#### Scenario: Saved choice wins before first paint
- **WHEN** a user selects Light or Dark against the system preference and reloads with the app bundle delayed
- **THEN** the page already paints in the chosen theme before React loads and the control shows that choice after loading

### Requirement: Overview describes the current store and server

Overview SHALL show the `stats` counts in total and per scope (states, kinds, unconsolidated, insights, pinned, never used), embedding coverage, queue, endpoint health and re-embedding state, and server information including MCP state.

#### Scenario: Overview reflects the running server
- **WHEN** a fixture has several scopes, kinds and states, a pinned memory, a never-used memory and a re-embedding run with queued work
- **THEN** Overview shows the corresponding counts, coverage and re-embedding state, endpoint health, and the actual server and MCP states

### Requirement: Memories can be filtered and paged

Memories SHALL display a table for the selected scope, with kind, state, pinned, stale, has-near-duplicates and text filters. Filters SHALL combine before paging. The table SHALL sort newest, oldest or last used, use the returned cursor to advance, and restart paging when a filter or sort changes.

#### Scenario: Memory filters compose across pages
- **WHEN** a user combines filters and changes the sort on a scope with more than one page of matching and nonmatching records
- **THEN** the table shows only matches in the chosen order, pages without skipping or repeating them, and resets the cursor when criteria change

### Requirement: Memory detail presents record context

Opening a memory SHALL show its text, metadata, versions, incoming and outgoing links including `derived_from` and `supersedes`, usage counters, embedding and chunk state, and managed source when present. Linked IDs SHALL open their own detail so the user can follow the supersession chain.

#### Scenario: Memory detail shows lineage and versions
- **WHEN** a user opens an updated managed memory with usage, embeddings and lineage links
- **THEN** the panel shows its actual fields and saved versions, and following a link opens the related memory without recording access

### Requirement: The playground exposes recall and its explanation

The playground SHALL accept a query, keyword/semantic/hybrid mode, scopes, recall filters and limit. It SHALL show ranked results with final score, keyword and semantic ranks, fused/RRF score, and importance, activation and pinned contributions from `explain`. It SHALL display degraded signals and their reasons, and distinguish absent signals from zero contributions.

#### Scenario: Playground displays the actual explanation
- **WHEN** a user submits a filtered hybrid query with a scope selection and limit
- **THEN** the playground shows the same ordered results, final scores and breakdowns as the corresponding no-touch explained recall

#### Scenario: Playground shows degraded semantic signals
- **WHEN** the embedding endpoint is unavailable and a user tries hybrid and semantic modes
- **THEN** hybrid shows fallback results and the degradation reason, and semantic mode shows `embedding_unavailable` rather than a fabricated ranking

### Requirement: Activity shows the recent live changes

Activity SHALL be a minimal live log of the change feed: the events received since it opened, newest first, keeping the latest 200. Rows SHALL show the time, kind and scope, and link the affected memory IDs to their detail without fetching content. Activity SHALL show its connection state, and SHALL say so when a reconnect finds its cursor expired.

#### Scenario: Activity shows the latest live changes
- **WHEN** Activity is open, more than 200 changes are made, the stream reconnects after a dropped connection, and one more change is made
- **THEN** Activity shows the latest 200 events newest first, each once, and a row's memory ID opens that memory's detail

### Requirement: The map API returns one projection row per eligible memory

`POST /api/map` SHALL return one point for each allowed memory with a usable current embedding, aggregating its chunks. For an unchanged embedding generation and memory set the PCA coordinates SHALL be identical. Rows SHALL carry only ID, scope, kind, state and a short summary. Aligned XY and PCA component matrices SHALL be row-major little-endian Float32, base64-encoded.

#### Scenario: Projection is deterministic and policy filtered
- **WHEN** a fixture has multi-chunk memories, a pending memory, and an embedded memory in a disallowed scope
- **THEN** the result holds one row per eligible memory, the decoded coordinates match PCA of the normalized chunk means, and an unchanged request returns identical matrices

#### Scenario: Projection follows changed embeddings
- **WHEN** current-generation vectors are added or replaced, even for the same IDs, or a new generation starts
- **THEN** the next map read reflects the current vectors and never mixes generations

#### Scenario: Empty or degenerate projection is finite
- **WHEN** there are no eligible memories or just one eligible memory
- **THEN** the response has no rows or one finite XY point at the origin, respectively

### Requirement: The map API can locate the query in PCA space

`POST /api/map` SHALL accept optional query text and project its embedding into the same PCA space as the response points, within the existing semantic time budget. If no compatible query vector is available it SHALL still return the points and indicate why there is no query point.

#### Scenario: Query projection shares the displayed basis
- **WHEN** a map request includes a query with a known fake embedding
- **THEN** its decoded point is that vector projected with the same centering and axes as the memory rows

#### Scenario: Query projection respects the semantic budget
- **WHEN** the endpoint takes longer than the semantic budget
- **THEN** the response still returns the memory projection with no query point and reports the semantic timeout

### Requirement: Map displays and inspects the memory projection

Map SHALL show PCA and UMAP modes and colour points by scope, kind or state. Clicking a point SHALL open its memory detail. The most recent playground results SHALL be highlighted where present in either projection. A compatible playground query point SHALL be shown in PCA only. Empty and unavailable projections SHALL be explained in plain text.

#### Scenario: Map changes projection and color grouping
- **WHEN** a user views a fixture with usable embeddings, switches between PCA and UMAP, changes colour grouping and clicks a point
- **THEN** the plotted positions follow the selected projection, the legend matches the grouping, and the point opens the memory's detail

#### Scenario: Map overlays the latest playground results
- **WHEN** a user runs a semantic or hybrid playground query with a compatible vector and switches from PCA to UMAP
- **THEN** both modes highlight the same eligible result IDs, only PCA plots the query point, and the map uses the resolved app theme

#### Scenario: Map handles unavailable data
- **WHEN** no embeddings are usable, or the renderer or UMAP cannot produce a view
- **THEN** the map names the empty or unavailable state without inventing points, and PCA remains selectable if only UMAP is unavailable

### Requirement: The UI has a local usage guide

`docs/ui.md` and the README SHALL describe how to start and locate the UI. The guide SHALL cover setup by flag and configuration, loopback and non-loopback behavior, read-only usage, the views and Map limitations, and the Node-free build.

#### Scenario: Documented UI examples work
- **WHEN** a reader runs the documented foreground and detached examples with an isolated home
- **THEN** the browser URL is reachable and the documented status and configuration commands identify the running UI
