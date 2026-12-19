# memory-ui Specification

## Purpose
memi's optional web UI lets the store owner inspect memories, scopes, recall rankings, the
embedding map and the live change feed in a browser. It is served on the server's HTTP listener and
reads in-process without writing to the store or recording usage, through the Overview, Memories,
Recall, Activity, Map and Graph views. The Graph view draws the links and near-duplicates of one
memory and its neighbours, up to two hops away.

## Requirements

### Requirement: The UI serves a read-only HTTP API

With the UI enabled, the HTTP listener SHALL serve the application at `/` and its bundled assets. `POST /ui/api/<operation>` SHALL serve only `stats`, `catalog`, `query`, `get`, `history`, `recall`, `context`, `graph`, `embeddings.status` and `server.status`. `POST /ui/api/map` SHALL serve the projection and `GET /ui/api/events` the change feed. The UI SHALL require no credentials and SHALL NOT check Origin or Host. All reads SHALL honor server scope policy.

#### Scenario: Embedded page and catalog reads
- **WHEN** a client with no credentials requests `/`, a referenced asset and `POST /ui/api/stats`, with Origin and Host headers different from the listen address
- **THEN** the page and asset load, and the stats equal the catalog result for the same request

#### Scenario: UI refuses mutations
- **WHEN** a client tries `POST /ui/api/write`, `/ui/api/maintenance.used`, `/ui/api/package.apply`, `/ui/api/view.save`, `/ui/api/embeddings.reindex`, `/ui/api/server.stop` or retired `/ui/api/list` and `/ui/api/scopes`
- **THEN** each request returns HTTP 404 and no memory, usage, queue, package, view or server state changes

#### Scenario: UI honors the existing scope policy
- **WHEN** the server allows only `work:*` and a UI client lists catalog scopes or explicitly reads a record, query, view or context from `global`
- **THEN** discovery omits hidden scopes and local definitions, explicit forbidden reads return `permission_denied` and no hidden counts are shown

#### Scenario: UI serves the graph read
- **WHEN** a client calls `POST /ui/api/graph`, then `/ui/api/package.bind`, `/ui/api/entity.set`, `/ui/api/entity.list` and `/ui/api/link.add`
- **THEN** the first matches the passive graph read and all others return HTTP 404 and change nothing

#### Scenario: Context preview is the actual briefing
- **WHEN** a user previews the same query, scopes and budget as a passive `memi context` request against the same state, policy, defaults, time and embedding responses
- **THEN** Markdown, item order, IDs, reasons, searched scopes, counts, truncation and warnings agree, and usage remains unchanged after the flush interval

### Requirement: UI reads never record usage

UI reads, including linked records and the playground, SHALL NOT record accesses, uses or recall appearances, even if a request asks for usage tracking. Playground `recall` SHALL always return `explain` data for successful results.

#### Scenario: UI probes leave usage unchanged
- **WHEN** a UI client calls `get`, `history` and `recall` against matching memories, including requests that try to turn off `no_touch` or `explain`
- **THEN** recall returns explanations, and all three usage counts and their timestamps remain unchanged even after the usage flush interval

### Requirement: The listener streams the change feed as SSE

`GET /ui/api/events` SHALL follow retained changes after `Last-Event-ID`; without it, it SHALL start at the current feed head. It SHALL send `text/event-stream` frames in sequence order, with `seq` as the SSE ID and the existing content-free event as data. It SHALL signal an expired cursor and end the stream; disconnecting SHALL cancel the follow.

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

### Requirement: Memories can be filtered and paged

Memories SHALL use the server query for one scope, a group pattern or all allowed scopes, showing scope for patterns. Kind, type, validation, support, state, pinned, stale, near-duplicate and text filters SHALL compose before paging. Sort by newest, oldest or last used, following `next_cursor` and resetting on criteria changes. Untyped records SHALL remain browsable without any local package.

#### Scenario: Memory filters compose across pages
- **WHEN** a user changes filters and sort on a scope with multiple pages of matches and nonmatches
- **THEN** only matching rows appear in server order, pages neither skip nor repeat records and changing criteria resets the cursor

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

### Requirement: The detail view stays in view

At 1200px and wider the detail SHALL be a side column that stays visible while the main content scrolls. Narrower, it SHALL be an overlay drawer over the content. Close, Escape and Back SHALL close it, focus SHALL move to it on open and return to the opener on close, and the page SHALL NOT scroll horizontally.

#### Scenario: Detail stays visible at both widths
- **WHEN** a user opens a result near the bottom of a long Recall result list and a Map point, at 1440 and at 1024 px wide
- **THEN** the detail is fully in the viewport each time without scrolling, and Escape closes it and returns focus to the result or map

### Requirement: The playground exposes recall and its explanation

The playground SHALL accept a query, keyword/semantic/hybrid mode, scopes, recall filters and limit. It SHALL show ranked results with final score, keyword and semantic ranks, fused/RRF score, and importance, activation and pinned contributions from `explain`. It SHALL display degraded signals and their reasons, and distinguish absent signals from zero contributions.

#### Scenario: Playground displays the actual explanation
- **WHEN** a user submits a filtered hybrid query with a scope selection and limit
- **THEN** the playground shows the same ordered results, final scores and breakdowns as the corresponding no-touch explained recall

#### Scenario: Playground shows degraded semantic signals
- **WHEN** the embedding endpoint is unavailable and a user tries hybrid and semantic modes
- **THEN** hybrid shows fallback results and the degradation reason, and semantic mode shows `embedding_unavailable` rather than a fabricated ranking

### Requirement: The Recall form keeps the common case compact

Query, scope picker, mode and Run SHALL share one row, and Enter in the query SHALL run recall. The limit and the other filters SHALL be in a collapsed Filters section whose summary names the active non-default filters. Results SHALL show each record's scope and kind.

#### Scenario: Recall common case is one row
- **WHEN** a user opens Recall at 1440 and 1024 px, types a query, picks a scope group and presses Enter, then sets a kind filter and collapses Filters
- **THEN** results start within 140px of the content top, the request sends the group pattern, and the collapsed Filters summary names the kind filter

### Requirement: Activity shows the recent live changes

Activity SHALL be a minimal live log of the change feed: the events received since it opened, newest first, keeping the latest 200. Rows SHALL show the time, kind and scope, and link the affected memory IDs to their detail without fetching content. Activity SHALL show its connection state, and SHALL say so when a reconnect finds its cursor expired.

#### Scenario: Activity shows the latest live changes
- **WHEN** Activity is open, more than 200 changes are made, the stream reconnects after a dropped connection, and one more change is made
- **THEN** Activity shows the latest 200 events newest first, each once, and a row's memory ID opens that memory's detail

### Requirement: The map API returns one projection row per eligible memory

`POST /ui/api/map` SHALL return one point for each allowed memory with a usable current embedding, aggregating its chunks. For an unchanged embedding generation and memory set the PCA coordinates SHALL be identical. Rows SHALL carry only ID, scope, kind, state and a short summary. Aligned XY and PCA component matrices SHALL be row-major little-endian Float32, base64-encoded.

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

`POST /ui/api/map` SHALL accept optional query text and project its embedding into the same PCA space as the response points, within the existing semantic time budget. If no compatible query vector is available it SHALL still return the points and indicate why there is no query point.

#### Scenario: Query projection shares the displayed basis
- **WHEN** a map request includes a query with a known fake embedding
- **THEN** its decoded point is that vector projected with the same centering and axes as the memory rows

#### Scenario: Query projection respects the semantic budget
- **WHEN** the endpoint takes longer than the semantic budget
- **THEN** the response still returns the memory projection with no query point and reports the semantic timeout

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

### Requirement: The scope picker scales with many scopes

Recall and Memories SHALL choose scopes with one picker that searches names, groups scopes by the prefix before the first colon with summed live counts, and folds scopes without live memories into one expandable row, read with the `scopes` option `all`. Selecting a group SHALL send `<prefix>:*`, selecting all SHALL send `*`, and other selections SHALL send exact names.

#### Scenario: Picker filters and groups scopes
- **WHEN** a fixture has 20 scopes with `fleet:` and `project:` groups, an empty scope, a forgotten-only scope and two scopes whose records are all superseded or expired, and a user types part of one `fleet:` scope name in the picker
- **THEN** before typing it shows the groups with summed live counts, no empty or forgotten-only scope, and one folded row for the two scopes without live memories, and after typing only the matching scopes and their group remain

#### Scenario: Group selection sends a pattern
- **WHEN** a user selects the `fleet:` group and `global` in Recall, runs it, then unchecks one `fleet:` scope and runs again
- **THEN** the first request sends `fleet:*` and `global`, the second the remaining `fleet:` names and `global`, and the results match recall with those scopes

### Requirement: Map remembers its settings

Map SHALL save the projection, colour grouping and labels switch in `localStorage` when changed and restore them before the first map draw after a reload or new visit. A missing, invalid or unreadable value SHALL fall back to PCA, scope group and labels on.

#### Scenario: Map settings survive reload
- **WHEN** a user selects UMAP, colour by kind and labels off, reloads, then opens the app in a new tab
- **THEN** both loads draw UMAP coloured by kind with Labels unchecked and no label, without first drawing PCA

#### Scenario: Invalid map settings fall back
- **WHEN** the saved projection, colour grouping and labels switch are unknown values
- **THEN** Map draws PCA coloured by scope group with Labels checked and keeps working

### Requirement: Map colours and fit scale with many groups

Map SHALL use at most eight distinct colours per grouping: with more than eight groups the seven largest get distinct non-grey colours and the rest one grey Other with at least 3:1 contrast in both themes. The legend SHALL list every group with its count, Other's groups on expansion, and hide none silently. The canvas SHALL fill the remaining view height and initially fit the bulk of the points, with one toggle to fit all.

#### Scenario: Map colours stay distinct beyond eight groups
- **WHEN** a user colours a 20-scope fixture by scope
- **THEN** the seven largest scopes have distinct non-grey colours, the rest are drawn in the Other grey, the legend counts sum to the point count, and expanding Other lists its scopes

#### Scenario: Map fits the plot area
- **WHEN** a fixture has a few far outlier points and the map loads at 1440 and 1024 px, then the user turns Fit all on and off
- **THEN** the canvas fills the space below the toolbar, the bulk of the points spans most of it, with Fit all every point is inside the canvas, and turning it off restores the first fit

### Requirement: The UI has a local usage guide

`docs/ui.md` and the README SHALL describe how to start and locate the UI. The guide SHALL cover setup by flag and configuration, loopback and non-loopback behavior, read-only usage, the views and Map limitations, and the Node-free build.

#### Scenario: Documented UI examples work
- **WHEN** a reader runs the documented foreground and detached examples with an isolated home
- **THEN** the browser URL is reachable and the documented status and configuration commands identify the running UI

### Requirement: Graph centres on one memory

The UI SHALL have a Graph view at `#graph/<id>` centred on that memory. Clicking another node or pressing Enter on it SHALL recentre the graph on that node, activating the centre SHALL open its detail, and Back SHALL return to the previous centre. Without a centre the view SHALL show one plain line saying how to open a graph. The shared detail view SHALL sit beside the graph: a side column at 1200px and wider, an overlay drawer below.

#### Scenario: Graph opens centred and recentres
- **WHEN** a user opens the Graph tab with no centre, then chooses `Show graph` in the detail of a memory with links from Memories, closes the detail, clicks a neighbour node, presses Enter on another focused node, activates the centre node, and goes Back twice
- **THEN** the tab first shows one line saying how to open a graph, then the graph centred on that memory, each click or Enter centres the graph on the chosen node with focus on it, activating the centre opens its detail, and Back first closes the detail and then restores the previous centre

#### Scenario: Graph detail follows the page width
- **WHEN** a user opens the graph from `Show graph` at 1440 and at 1024 px wide, presses Escape at 1024, then clicks a node
- **THEN** at 1440 the detail is a side column beside the whole graph, at 1024 it is an overlay drawer that Escape closes with focus on the centre node, and the recentred graph keeps the detail closed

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

### Requirement: Graph centres on a thing

The Graph SHALL also centre on a thing at `#graph/<type:key>`, read with one no-touch `POST /ui/api/graph` of depth 2, with the same rings, 40-node cap, `N more` list, edge styles, legend and recentring as a memory centre. Activating a thing centre SHALL show its key, name, aliases, description and counts, from the `graph` result, beside the graph; clicking a memory node SHALL recentre on that memory.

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

### Requirement: The map API returns label terms for each row

`POST /ui/api/map` SHALL also return label terms: a list of readable words and, for each row, the indexes of the words found in its summary, topics and entity keys, as aligned little-endian UInt32 matrices, base64-encoded. Terms SHALL follow the server's stopword and stemming rules for each row's language, SHALL be shown unstemmed, SHALL occur in at least two returned rows, and SHALL be computed only from rows the scope policy allows.

#### Scenario: Label terms are deterministic and policy filtered
- **WHEN** a fixture has two embedded memories in an allowed scope whose summaries share the word `deployments` and that both carry topic `scheduling` and entity `host:node1`, and two embedded memories in a disallowed scope sharing the word `zeppelin`, and the map is read twice
- **THEN** both responses are identical, the word list holds `deployments` (not its stem), `scheduling` and `node1` and does not hold `zeppelin`, and each row's indexes name the words of its own summary, topics and entities

#### Scenario: Label terms follow each row's language
- **WHEN** a fixture has embedded memories with English, German and French summaries, each language with stopwords, and two rows sharing one content word per language
- **THEN** no stopword of any of the three languages is in the word list, and each shared content word is shown in a form written in a row's summary

#### Scenario: Label terms skip rare words and numbers
- **WHEN** a fixture has summaries with a word that occurs in one row only, and a bare number, a two-letter token and a token longer than 32 characters that each occur in two rows
- **THEN** none of them is in the word list and no row refers to them

#### Scenario: Empty map has no label terms
- **WHEN** there are no eligible memories, or exactly one
- **THEN** the word list is empty and the row matrices are empty or hold no indexes

### Requirement: Map clusters the visible layout in nested levels

The Map SHALL group the points of the displayed layout, PCA or UMAP, into clusters at up to three nested levels, using point positions alone and no randomness. A group below the minimum size of its level SHALL NOT be a cluster. Clusters SHALL be recomputed when the layout changes and SHALL NOT depend on row order, pan or zoom.

#### Scenario: Clusters nest by level
- **WHEN** points form two broad regions, each made of two denser sub-regions, and a few scattered points
- **THEN** there are two level-0 clusters, each with two level-1 children that hold only points of their parent, and the scattered points belong to no cluster

#### Scenario: Clustering ignores row order
- **WHEN** the same points are given in a different row order
- **THEN** the clusters hold the same rows at the same levels with the same parents

#### Scenario: Small groups are not clusters
- **WHEN** a group of points is smaller than the minimum size of its level
- **THEN** it is no cluster at that level, and a parent with only one possible child has no children

#### Scenario: Clusters follow the projection
- **WHEN** a user views a fixture with labels on in PCA, switches to UMAP and waits until UMAP is done
- **THEN** no label is drawn while UMAP runs, and after it is done the labels are those of the UMAP layout, placed over its blobs

### Requirement: Map names a cluster by its distinctive words

The Map SHALL name each cluster with one to three words, with no language model, from terms frequent in it and rare in the other clusters of its level (c-TF-IDF). A word SHALL name at most one cluster of a level, SHALL NOT repeat a word of the parent's name, and SHALL occur in at least two rows and a tenth of the cluster's rows. A cluster with no such word SHALL be named by a scope holding at least 60 % of its points, else stay unnamed.

#### Scenario: A cluster is named by its distinctive words
- **WHEN** one cluster's rows often use `scheduler` and `taint`, every cluster's rows use `guidance`, and another cluster's rows use `invoice`
- **THEN** the first cluster is named with `scheduler` and `taint`, never `guidance`, and `invoice` is not in its name

#### Scenario: A name has one to three words
- **WHEN** a cluster has five equally distinctive words, and another has one
- **THEN** the first name has three words and the second has one

#### Scenario: Sibling names share no word
- **WHEN** two clusters of one level have the same most distinctive word
- **THEN** the larger keeps it, the smaller is named with its next words, and no word appears in two names of the level

#### Scenario: Child names skip the parent's words
- **WHEN** a cluster named `kubernetes cluster` has two children whose most distinctive words include `kubernetes`
- **THEN** the children's names hold neither `kubernetes` nor `cluster`

#### Scenario: A cluster without a distinctive word is named by its scope
- **WHEN** a cluster has no word that meets the rule and 80 % of its rows are in scope `work:billing`
- **THEN** it is named `work:billing`

#### Scenario: A cluster with no word and no dominant scope is unnamed
- **WHEN** a cluster has no word that meets the rule and its rows spread over several scopes with none holding 60 %
- **THEN** it has no name and no label is drawn for it

### Requirement: Map labels depend on the zoom

With Labels on, the Map SHALL draw each shown cluster's name at the median position of its points. At the fit zoom it SHALL show only level-0 names. A level-1 or level-2 name SHALL replace its parent's name only when the view is at least 2 or 4 times the fit zoom and at least two children of that parent qualify.

#### Scenario: Zoomed out shows broad labels
- **WHEN** a user opens the Map on the labels fixture with labels on, at 1440 and at 1024 px wide
- **THEN** only level-0 labels are drawn, between 2 and 12 of them, each over its blob, and none overlap

#### Scenario: Zoomed in shows finer labels
- **WHEN** a user then zooms in on one broad region until it is at least twice the fit zoom
- **THEN** the region's label is replaced by the labels of its sub-clusters, other regions keep or lose their labels by the same rule, and zooming back out restores the broad label

### Requirement: Map labels never overlap and stay large enough

A name SHALL show only when its cluster's footprint on screen is at least 48 px wide, 24 px high and 60 % of the name's width. Names SHALL NOT overlap or leave the plot, and at most 12 SHALL show, largest clusters first.

#### Scenario: Labels never overlap and stay capped
- **WHEN** a fixture has more than 12 qualifying clusters, or clusters whose names would overlap
- **THEN** at most 12 labels are drawn, the larger cluster keeps its label where two collide, and no two label boxes intersect or leave the plot

#### Scenario: A small cluster on screen shows no label
- **WHEN** a cluster's footprint on screen is narrower than 48 px, shorter than 24 px, or narrower than 60 % of its name
- **THEN** its label is not drawn until zooming makes it large enough

### Requirement: Map labels are flat text in the theme

A Map label SHALL be plain text in `--text` with a 3 px `--surface` outline for legibility, in 14px semibold for level 0 and 12px regular below, with no box, fill, shadow, blur, icon or animation, and SHALL NOT take pointer events. Labels SHALL be real page text, drawn in both themes.

#### Scenario: Labels use the theme tokens
- **WHEN** the Map shows labels in the light and in the dark theme
- **THEN** each label's colour is the resolved `--text`, its contrast with `--surface` is at least 4.5:1, it has no background, border, box shadow or radius, and clicking a point under a label opens that memory

### Requirement: Labels can be turned off

The Map toolbar SHALL have a `Labels` checkbox after Color by, on by default. Turning it off SHALL remove every label and turning it on SHALL draw them again. With labels on and no cluster large enough, the Map SHALL say so in plain text.

#### Scenario: Labels checkbox hides and shows labels
- **WHEN** a user opens the Map for the first time, unchecks Labels, then checks it again
- **THEN** Labels is checked on first load with labels drawn, none are drawn while it is unchecked, and they are drawn again when checked

#### Scenario: Nothing to label is said
- **WHEN** labels are on and no cluster reaches its minimum size
- **THEN** the legend says in plain text that no cluster is large enough to label, and no label is drawn

### Requirement: Labelling stays within its budget

Clustering and naming SHALL take at most 240 ms for 10 000 points and 1.5 s for 50 000 points, and a map read of 10 000 memories with label terms SHALL return within 5 s, the bound of the other 10 000-memory reads.

#### Scenario: Large maps label within budget
- **WHEN** 10 000 and 50 000 synthetic points with terms are clustered and named, and 10 000 memories are read through `POST /ui/api/map`
- **THEN** clustering and naming take at most 240 ms and 1.5 s, and the 10 000-memory read returns the terms within 5 s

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

### Requirement: A package is discoverable without a custom page

`#views` SHALL show searchable package and local view descriptions, definitions and active scope information from the passive catalog. A type SHALL link to matching Memories even without a saved view. New kinds SHALL appear by name in Overview, filters and detail without a UI rebuild. Package content SHALL be displayed as data, not interpreted as markup or executable code.

#### Scenario: Add a domain after deployment
- **WHEN** an administrator installs and binds a package with a new kind, a type, a view and a description containing HTML and the user refreshes
- **THEN** the domain is discoverable, the HTML is inert, the kind has a readable label and the type opens its matching records without hiding plain notes

#### Scenario: A store with only core
- **WHEN** no package or local views exist
- **THEN** Views explains the empty state while Memories, Recall, Context, Graph, Map and Activity remain usable

### Requirement: A view runs the same question as an agent

The UI SHALL request typed parameters, show required values, effective entity alternatives and validation errors, then call `POST /ui/api/query` with the selected scope and view. Display the server's ordered results, searched scopes, warnings, revision and pagination. Offer the equivalent `memory_query` JSON without the cursor. Discard obsolete responses and keep parameter values out of URLs and persisted settings.

#### Scenario: Compare a view with an agent
- **WHEN** an owner runs `commitments.by-person` and an agent uses the displayed request with the same permissions, state and clock
- **THEN** every page has the same IDs, versions, due-date order and warnings, with no usage changes after the flush interval

#### Scenario: The question changes in flight
- **WHEN** the user changes a participant while a page is loading, then the old response arrives last
- **THEN** the new participant starts on page one, stale rows never replace current rows, and reload does not restore the participant from storage

#### Scenario: A view changes between pages
- **WHEN** a definition revision invalidates a cursor or a local definition disappears
- **THEN** the page distinguishes an unavailable view or stale cursor from no matches, offers a fresh query where possible and never substitutes an unfiltered list

### Requirement: Tables and details retain context

Use declared display columns or default to declared fields, distinguishing false, zero, missing and rejected values. Rows SHALL open existing shared detail showing ID, version, kind, type, definition revision, current fields, validation issues, authored text and derived rendering without duplicating prose. Preserve history, evidence, external authority, links and graph navigation. Projected relations SHALL identify supporting records separately from manual links.

#### Scenario: Inspect a machine and its history
- **WHEN** the current capacity is 128, the prior capacity 64 and an authored note exists
- **THEN** current detail shows 128 and the original note once, history shows 64, and any supporting records are navigable without recording access

#### Scenario: Navigate a wide table by keyboard
- **WHEN** a user pages a wide view, opens a row by keyboard and closes detail with Escape or Back at 1024 and 1440 pixels
- **THEN** table overflow stays local, the current page and parameters survive and focus returns to the originating row

### Requirement: Missing information has its own review path

Overview SHALL link to visible incomplete records separately from unsupported evidence, expired records and unconsolidated counts. Totals SHALL match server filtering or explicitly indicate a lower bound. Review SHALL identify missing fields and rejected input without providing a mutation endpoint or claiming external verification.

#### Scenario: Incomplete does not mean false
- **WHEN** one live promise lacks a beneficiary and an unrelated derived claim has outdated support
- **THEN** the incomplete list shows the promise and missing field, the evidence review shows the affected claim, and neither is presented as automatically invalidated
