## MODIFIED Requirements

### Requirement: The UI serves a read-only HTTP API

The UI listener SHALL serve the application at `/` and its bundled assets. `POST /api/<operation>` SHALL serve only `stats`, `scopes`, `list`, `get`, `history`, `recall`, `graph`, `embeddings.status` and `server.status`. `POST /api/map` SHALL serve the map projection and `GET /api/events` the change feed. The UI SHALL require no credentials and SHALL NOT check Origin or Host. All reads SHALL honor the server's scope policy.

#### Scenario: Embedded page and catalog reads
- **WHEN** a client with no credentials requests `/`, a referenced asset and `POST /api/stats`, with Origin and Host headers different from the listen address
- **THEN** the page and asset load, and the stats equal the catalog result for the same request

#### Scenario: UI refuses mutations
- **WHEN** a client tries `POST /api/remember`, `POST /api/used`, `POST /api/embeddings.reindex` or `POST /api/server.stop`
- **THEN** each request returns HTTP 404 and no memory, usage, queue or server lifecycle state changes

#### Scenario: UI honors the existing scope policy
- **WHEN** a server allows only `work:*` and a UI client lists scopes or explicitly reads a memory from `global`
- **THEN** scope listings omit `global` and the explicit read returns `permission_denied` without disclosing the memory

#### Scenario: UI serves the graph read
- **WHEN** a UI client calls `POST /api/graph`, then `POST /api/vocab.bind`, `/api/entity.set`, `/api/entity.list` and `/api/link.add`
- **THEN** the first equals the catalog result and records no usage, and the others return HTTP 404 and change nothing

### Requirement: Graph shows two hops within a cap

Centred on a memory, the Graph SHALL show the centre, the memories it links to, is linked from or is a near-duplicate of, and the same neighbours of those, read with at most three no-touch `get` batches, and the centre's entities and related things at hop 1 after its memories, unexpanded. It SHALL draw at most 40 nodes in a fixed order and list the others under `N more` as links that recentre. Positions SHALL be deterministic: the centre in the middle, hop 1 on a ring, hop 2 on an outer ring.

#### Scenario: Graph shows two hops and caps the rest
- **WHEN** a user centres the graph, with the detail closed, on a memory with more than 40 memories within two hops and on one with fewer, and reloads each
- **THEN** the first draws the centre and 39 hop-1 and hop-2 nodes, hop 1 first, and lists every other neighbour under `N more` as a link that recentres; the second draws every neighbour and no `N more`; each centre takes at most three `get` requests and the same positions after reload

#### Scenario: Memory graph shows things
- **WHEN** a user centres the graph on a memory with entities `person:alex` and `host:node1`, an `about` relation to `person:alex` and a `related` link to another memory
- **THEN** the memory neighbour is drawn first, `person:alex` and `host:node1` are circles labelled with their names or keys, their edges are labelled `about` and `mentions`, the legend names both edge styles, and at most three `get` requests were made

#### Scenario: Graph reads leave usage unchanged
- **WHEN** a user opens the graph on a memory and recentres it twice
- **THEN** the access, use and recall counts and their timestamps of every memory shown are unchanged after the usage flush interval

### Requirement: Graph edges name their relation

Each edge SHALL show its relation by line style, never by colour alone: `supersedes` solid, `derived_from` dashed, any other relation or `mentions` a thin dash-dot line, each with an arrowhead at the link's target, and a near-duplicate dotted without direction. Its text label (relation name or similarity) SHALL always show on edges among the centre and hop 1, and on an edge to a hop-2 node while that node is hovered or keyboard-focused. A legend SHALL name the edge styles and kind colours shown.

#### Scenario: Graph edges follow the relation
- **WHEN** a user centres the graph on a memory that supersedes one record, is derived from three, is a source of an insight, has an outgoing `split_from` link, an incoming `depends_on` link and one near-duplicate, then centres it on the record it supersedes, hovers a hop-2 node and focuses it from the keyboard
- **THEN** each edge has its relation's style, each edge among the centre and hop 1 always shows its relation's label, the near-duplicate edge shows the similarity the detail view shows, an edge to a hop-2 node shows its label only while that node is hovered or keyboard-focused, every link edge has an arrowhead pointing from the link's source to its target and no near-duplicate edge has one, and the legend names each style shown

### Requirement: Graph nodes show kind, state and availability

Each memory node SHALL be a square filled with its kind's fixed colour, with scope, kind and state also given as text, and each thing node a circle labelled with its name or key. The centre SHALL have an accent outline, and forgotten or superseded nodes SHALL be visibly secondary. A link end that cannot be read SHALL be an unavailable node labelled with its bare ID, not a link. Other nodes SHALL be focusable links with a visible focus ring.

#### Scenario: Graph shows missing targets as unavailable
- **WHEN** a user centres the graph on an insight one of whose `derived_from` sources was purged, then opens `#graph/` followed by the purged ID
- **THEN** the purged source is an unavailable node labelled with its bare ID that is not a link, its edge is drawn, the other nodes show their records, and the second graph says in plain text that the memory was not found

#### Scenario: Graph kind colours match the Map
- **WHEN** a user colours the Map by kind and centres the graph on a memory whose neighbourhood holds several kinds and a superseded record, in the light and dark themes
- **THEN** each node is filled with its kind's colour in the Map legend, no node is grey, each node's scope, kind and state are given as text, the superseded node is visibly secondary, and the centre has the accent outline

### Requirement: The scope picker scales with many scopes

Recall and Memories SHALL choose scopes with one picker that searches names, groups scopes by the prefix before the first colon with summed live counts, and folds scopes without live memories into one expandable row, read with the `scopes` option `all`. Selecting a group SHALL send `<prefix>:*`, selecting all SHALL send `*`, and other selections SHALL send exact names.

#### Scenario: Picker filters and groups scopes
- **WHEN** a fixture has 20 scopes with `fleet:` and `project:` groups, an empty scope, a forgotten-only scope and two scopes whose records are all superseded or expired, and a user types part of one `fleet:` scope name in the picker
- **THEN** before typing it shows the groups with summed live counts, no empty or forgotten-only scope, and one folded row for the two scopes without live memories, and after typing only the matching scopes and their group remain

#### Scenario: Group selection sends a pattern
- **WHEN** a user selects the `fleet:` group and `global` in Recall, runs it, then unchecks one `fleet:` scope and runs again
- **THEN** the first request sends `fleet:*` and `global`, the second the remaining `fleet:` names and `global`, and the results match recall with those scopes

## ADDED Requirements

### Requirement: Graph centres on a thing

The Graph SHALL also centre on a thing at `#graph/<type:key>`, read with one no-touch `POST /api/graph` of depth 2, with the same rings, 40-node cap, `N more` list, edge styles, legend and recentring as a memory centre. Activating a thing centre SHALL show its key, name, aliases, description and counts, from the `graph` result, beside the graph; clicking a memory node SHALL recentre on that memory.

#### Scenario: Thing-centred graph recentres
- **WHEN** a user clicks `host:node1` in a memory-centred graph, then a memory node around it, then goes Back
- **THEN** the graph centres on `host:node1` at `#graph/host:node1` showing the memories that mention it and its relations, then on the memory, and Back restores the thing centre with one `graph` request per thing centre

#### Scenario: Unknown thing
- **WHEN** a user opens `#graph/person:nobody`
- **THEN** the view says in plain text that the thing was not found

### Requirement: Detail lists a memory's things

The shared detail view SHALL list a memory's entities and its relations to things, grouped by relation with role and validity, each as a link that opens the Graph centred on that thing.

#### Scenario: Detail opens a thing's graph
- **WHEN** a user opens the detail of a memory with entity `pr:demo#1` and a `worked_on` relation with role `operator` from `session:<id>`, and follows `pr:demo#1`
- **THEN** the detail shows both things with the relation and role, and the Graph opens centred on `pr:demo#1`
