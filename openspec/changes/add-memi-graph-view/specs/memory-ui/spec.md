## ADDED Requirements

### Requirement: Graph centres on one memory

The UI SHALL have a Graph view at `#graph/<id>` centred on that memory. Clicking another node or pressing Enter on it SHALL recentre the graph on that node, activating the centre SHALL open its detail, and Back SHALL return to the previous centre. Without a centre the view SHALL show one plain line saying how to open a graph. The shared detail view SHALL sit beside the graph: a side column at 1200px and wider, an overlay drawer below.

#### Scenario: Graph opens centred and recentres
- **WHEN** a user opens the Graph tab with no centre, then chooses `Show graph` in the detail of a memory with links from Memories, closes the detail, clicks a neighbour node, presses Enter on another focused node, activates the centre node, and goes Back twice
- **THEN** the tab first shows one line saying how to open a graph, then the graph centred on that memory, each click or Enter centres the graph on the chosen node with focus on it, activating the centre opens its detail, and Back first closes the detail and then restores the previous centre

#### Scenario: Graph detail follows the page width
- **WHEN** a user opens the graph from `Show graph` at 1440 and at 1024 px wide, presses Escape at 1024, then clicks a node
- **THEN** at 1440 the detail is a side column beside the whole graph, at 1024 it is an overlay drawer that Escape closes with focus on the centre node, and the recentred graph keeps the detail closed

### Requirement: Graph shows two hops within a cap

The Graph SHALL show the centre, the memories it links to, is linked from or is a near-duplicate of, and the same neighbours of those, read with at most three no-touch `get` batches. It SHALL draw at most 40 nodes in a fixed order and list the others under `N more` as links that recentre. Positions SHALL be deterministic: the centre in the middle, hop 1 on a ring, hop 2 on an outer ring.

#### Scenario: Graph shows two hops and caps the rest
- **WHEN** a user centres the graph, with the detail closed, on a memory with more than 40 memories within two hops and on one with fewer, and reloads each
- **THEN** the first draws the centre and 39 hop-1 and hop-2 nodes, hop 1 first, and lists every other neighbour under `N more` as a link that recentres; the second draws every neighbour and no `N more`; each centre takes at most three `get` requests and the same positions after reload

#### Scenario: Graph reads leave usage unchanged
- **WHEN** a user opens the graph on a memory and recentres it twice
- **THEN** the access, use and recall counts and their timestamps of every memory shown are unchanged after the usage flush interval

### Requirement: Graph edges name their relation

Each edge SHALL show its relation by line style, never by colour alone: `supersedes` solid, `derived_from` dashed, any other relation a thin dash-dot line, each with an arrowhead at the link's target, and a near-duplicate dotted without direction. Its text label (stored relation name or similarity) SHALL always show on edges among the centre and hop 1, and on an edge to a hop-2 node while that node is hovered or keyboard-focused. A legend SHALL name the edge styles and kind colours shown.

#### Scenario: Graph edges follow the relation
- **WHEN** a user centres the graph on a memory that supersedes one record, is derived from three, is a source of an insight, has an outgoing `split_from` link, an incoming `depends_on` link and one near-duplicate, then centres it on the record it supersedes, hovers a hop-2 node and focuses it from the keyboard
- **THEN** each edge has its relation's style, each edge among the centre and hop 1 always shows its relation's label, the near-duplicate edge shows the similarity the detail view shows, an edge to a hop-2 node shows its label only while that node is hovered or keyboard-focused, every link edge has an arrowhead pointing from the link's source to its target and no near-duplicate edge has one, and the legend names each style shown

### Requirement: Graph nodes show kind, state and availability

Each node SHALL be a square filled with its kind's fixed colour, with scope, kind and state also given as text. The centre SHALL have an accent outline, and forgotten or superseded nodes SHALL be visibly secondary. A link end that cannot be read SHALL be an unavailable node labelled with its bare ID, not a link. Other nodes SHALL be focusable links with a visible focus ring.

#### Scenario: Graph shows missing targets as unavailable
- **WHEN** a user centres the graph on an insight one of whose `derived_from` sources was purged, then opens `#graph/` followed by the purged ID
- **THEN** the purged source is an unavailable node labelled with its bare ID that is not a link, its edge is drawn, the other nodes show their records, and the second graph says in plain text that the memory was not found

#### Scenario: Graph kind colours match the Map
- **WHEN** a user colours the Map by kind and centres the graph on a memory whose neighbourhood holds several kinds and a superseded record, in the light and dark themes
- **THEN** each node is filled with its kind's colour in the Map legend, no node is grey, each node's scope, kind and state are given as text, the superseded node is visibly secondary, and the centre has the accent outline

## MODIFIED Requirements

### Requirement: Memory detail presents record context

One detail view SHALL serve every page. It SHALL show scope, kind, state, pinned, importance and version first, then a non-derived summary, the full text, source and every metadata key as stored, links grouped by relation, and near-duplicates. History, usage and embedding SHALL be collapsed sections. Linked and near-duplicate records SHALL open in the same view without recording access. A `Show graph` link SHALL open the Graph centred on the record.

#### Scenario: Memory detail shows lineage and versions
- **WHEN** a user opens an updated managed memory with usage, embeddings and lineage links
- **THEN** the panel shows its actual fields and saved versions, and following a link opens the related memory without recording access

#### Scenario: Detail puts the record essentials first
- **WHEN** a user opens a pinned imported memory with a defaulted summary and metadata holding an original note path and nested values
- **THEN** scope, kind, state, pinned and importance precede the text, the text is shown once, and every metadata key appears as stored with nested values as JSON

#### Scenario: Detail navigates lineage and near-duplicates
- **WHEN** a user opens a memory that supersedes one record, is derived from three, has a custom `split_from` link and a near-duplicate, then follows each and goes Back
- **THEN** each relation is a labelled group of one-line items with scope, kind and state, the custom relation is labelled by its stored name, each item opens its record, and Back returns to the previous record

#### Scenario: Detail opens the graph from every view
- **WHEN** a user opens a memory's detail from Memories, Recall, Map, Activity and Overview and chooses `Show graph` each time
- **THEN** each time the Graph tab opens centred on that memory with its detail beside the graph

### Requirement: Map displays and inspects the memory projection

Map SHALL show PCA and UMAP modes and colour points by scope group, scope, kind or state; by kind, each kind SHALL have the fixed colour it has in the Graph. Clicking a point SHALL open its memory detail. The most recent playground results SHALL be highlighted where present in either projection. A compatible playground query point SHALL be shown in PCA only. Empty and unavailable projections SHALL be explained in plain text.

#### Scenario: Map changes projection and color grouping
- **WHEN** a user views a fixture with usable embeddings, switches between PCA and UMAP, changes colour grouping and clicks a point
- **THEN** the plotted positions follow the selected projection, the legend matches the grouping, and the point opens the memory's detail

#### Scenario: Map overlays the latest playground results
- **WHEN** a user runs a semantic or hybrid playground query with a compatible vector and switches from PCA to UMAP
- **THEN** both modes highlight the same eligible result IDs, only PCA plots the query point, and the map uses the resolved app theme

#### Scenario: Map handles unavailable data
- **WHEN** no embeddings are usable, or UMAP cannot produce a view
- **THEN** the map names the empty or unavailable state without inventing points, and PCA remains selectable if only UMAP is unavailable

#### Scenario: Map kind colours are fixed
- **WHEN** a user colours the Map by kind in the light and dark themes
- **THEN** each kind is drawn and listed in its fixed kind colour whatever its count, no kind is grey, and the legend still lists every kind with its count
