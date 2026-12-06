# Design: centred memory graph in the web UI

## Context

The web UI (archived change `add-memi-ui`) has one shared detail view (its design D4.5) that reads
a memory with `get` and names its linked and near-duplicate records with one more no-touch `get`
batch with `include_forgotten` (archived DEV-7). That data already describes a graph: `get` returns
per memory `links.outgoing`, `links.incoming` and `near_duplicates` with their similarity
(`src/ops/read.rs:31-53`, `:167-169`). This change draws it, centred on one memory and two hops
deep, as a new Graph view. It adds no server route, operation, field, setting or dependency.

**D6 of the archived `add-memi-ui` design stays binding:** the tokens, type, spacing, components,
states, hierarchy rules, theme rules, the "reject on sight" anti-pattern list and the screenshot
review gate apply to the Graph view and the changed Map unchanged. D4.1 (shell), D4.4 (Map) and
D4.5 (detail view) apply except where this design amends them (G1, G6, G7).

Facts from the code this design relies on:

- `get` takes 1 to 100 IDs (`validate_ids`, `src/ops/read.rs:78-83`) and drops repeated IDs.
  With two or more IDs, an unknown or purged ID (or a forgotten one without `include_forgotten`)
  comes back in `missing` (`:179-180`). **With exactly one ID it is an error `not_found`
  instead** (`:177-178`).
- `links` omits links whose other end is in a disallowed scope but keeps links whose other end no
  longer exists (`:85-123`, `LEFT JOIN`), so link ends can dangle after a purge. A self-link appears
  in both `outgoing` and `incoming`.
- `near_duplicates` returns only partners that are live and not expired, ordered by similarity
  descending (`:131-144`), and pairs are only recorded within one scope. A near-duplicate is
  therefore never in a disallowed scope.
- So every ID the Graph asks for comes from an allowed record's `links` or `near_duplicates`, and
  the batch reads cannot fail on scope policy.
- The UI API serves `get` (`src/ui.rs:139-149`) and dispatches every read with no-touch
  (`RequestContext::unary(.., true)`, `src/ui.rs:170`).
- `supersedes` and `derived_from` are the reserved relations (`src/ops/changes.rs:512`); any other
  relation is a lowercase snake_case token of at most 64 characters (`:456`, `:501`). memi has no
  built-in `split_from`.

## Goals / Non-Goals

Goals: the owner's four decisions — a centred Graph tab reached from `Show graph` in the detail
view; two hops with a cap of about 40 nodes and `N more`; near-duplicates as dotted, undirected,
similarity-labelled edges; one fixed colour per kind shared with the Map's Kind colouring.

Non-goals: as in the proposal (no whole-store graph, no simulated layout, no new route or
dependency, no link editing, no change to the Map's Scope, Scope group and State colourings).

## G1. Routes and navigation

- A `Graph` tab is added to the header after `Map`: `Overview Memories Recall Map Graph Activity`.
- Routes (D4.1 amended; the router accepts a second ID segment for `graph` only):

  | Route | Shows |
  |---|---|
  | `#graph` | the empty state (G8) |
  | `#graph/<centre>` | the graph centred on `<centre>`, detail closed |
  | `#graph/<centre>/<id>` | the graph centred on `<centre>`, detail of `<id>` open beside it |

- The `Graph` tab links to `#graph`.
- The centre node links to `#graph/<centre>/<centre>`: activating it opens the centre's detail, so
  a closed detail can always be reopened inside the Graph view. Every other node recentres (G6).
- The detail view's `Show graph` link (G6) points to `#graph/<id>/<id>`: the graph centred on the
  record with its detail still open.
- Inside the Graph view the detail's own links (lineage and near-duplicate items) use
  `#graph/<centre>/<id>`: they change the detail without recentring, as D4.5 does on every view.
  Its `Close` and Escape go to `#graph/<centre>`.
- Every route change is a hash navigation, so Back returns to the previous centre or detail.

## G2. Data flow

The Graph makes at most three `get` reads per centre, each with `include_forgotten: true` and
through the UI API (always no-touch). They are sequential, because each read needs the links of
the previous one. The shared detail view keeps its own reads (D4.5) and is not changed by this.

1. **Read 1, the centre:** `get { ids: [centre] }`. A `not_found` or other error shows a plain
   line instead of the graph: `Could not load memory <id>: <message>` (D6 states). Nothing else is
   read.
2. **Read 2, hop 1:** the centre's neighbours in the order below, first 100 IDs (the batch limit).
3. **Read 3, hop 2:** the neighbours of the drawn, readable hop-1 nodes that are neither the
   centre nor in hop 1, in the order below, first 100 IDs. Skipped when there are none.

The cap (below) is applied before each read: which hop-1 nodes are drawn depends only on the
centre's links and their order, which hop-2 nodes are drawn only on the drawn hop-1 records, and
never on what a read returns (a `missing` ID is still drawn, as an unavailable node). The drawn IDs
are the first of each batch, so they are always read, also when a centre has more than 100
neighbours; the rest of a batch only names entries of `N more`. Nothing is read twice and no read
is repeated or split.

A read with exactly one ID that fails with `not_found` is treated as `{ memories: [], missing: [id]
}`, since `get` answers a single unknown ID with an error rather than `missing`. Any other failure
of read 2 or 3 leaves those nodes unread (G4) and shows `Could not load linked memories:
<message>` above the plot; the centre still draws.

**Neighbours of one record**, deduplicated by ID, each kept at its first position:

1. `supersedes` outgoing, then incoming;
2. `derived_from` outgoing, then incoming;
3. every other relation by stored name, outgoing before incoming for the same name;
4. near-duplicates by similarity descending.

Within a group the IDs keep the order `get` returns: link ends by ID ascending, near-duplicates by
similarity descending and then ID descending. This is the group order of the detail view
(`relationGroups` in `web/ui/src/detail.ts`). Self-links are ignored in the graph; the detail view
still lists them.

**Hop 2 order:** walk the drawn hop-1 nodes in their order, and take each one's neighbours in the
order above.

**Edges** come from the `links` and `near_duplicates` of every record read (centre, hop 1,
hop 2).

- A link is one edge per distinct `(from, to, relation)`; it appears in both its ends' `links`.
- A near-duplicate is one edge per unordered pair.
- An edge is drawn when both ends are drawn nodes, so edges between two hop-1 or two hop-2 nodes
  appear too.

**Cap.** `GRAPH_NODE_LIMIT = 40` nodes including the centre. The drawn nodes are the centre, then
hop 1 in order, then hop 2 in order, until 40. Every other known neighbour is listed under
`N more` (G5), hop 1 first, in order:

- hop-1 and hop-2 nodes past the cap;
- IDs beyond 100 in either read, listed as bare IDs.

Neighbours of hop-1 nodes that were not drawn are not listed: hop 2 is only gathered from drawn
hop-1 nodes (read 3), so they are unknown.

**Missing ends.** An ID returned in `missing`, or unread because its read failed, is an
*unavailable* node (G4). It has no links of its own, so it adds no hop-2 neighbours.

The model is pure and lives in `web/ui/src/graph.ts`:

- `graphModel(centre, hop1, hop2)` takes the three `get` results and returns the nodes with their
  hop and order, the edges, and the `more` list;
- `hop1Ids` and `hop2Ids` compute the IDs of reads 2 and 3.

## G3. Layout

Deterministic, with no simulation and no randomness: the same model and plot size give the same
positions. `graphLayout(model, width, height)` in `graph.ts` returns one point per node.

- **Plot size:** the plot fills the main column width (minus the 220px legend column, G5) and the
  remaining viewport height, minimum 480px, measured from the plot's top like the Map (D4.4).
- **Centre:** the middle of the plot.
- **Radii:** the outer radius is `R2 = min(width, height) / 2 - 56` (room for labels). With hop-2
  nodes, `R1 = R2 / 2`; without, hop 1 sits at `R1 = 0.75 * R2`.
- **Radial tree** (`ringAngles` in `graph.ts`). Each hop-2 node has a *parent*: the drawn hop-1
  node it was first reached from in the hop-2 order (G2).
  - Each hop-1 node gets an angular sector of the circle, in model order, clockwise from the top.
    Its weight is `max(c, max(1, n2 / n1))` for its `c` drawn hop-2 children, so a sector grows
    with its children and a childless node still keeps an average share.
  - The first sector is centred on the top (`-90°`). Each hop-1 node sits in the middle of its
    sector on the ring of radius `R1`.
  - Its hop-2 children are spread evenly across the sector on the ring of radius `R2`, in model
    order: child `j` of `c` at `start + width * (j + 0.5) / c`.
  - Without hop 2 every weight is 1, so hop 1 is evenly spaced: node `i` at
    `-90° + 360° * i / n1`.
  - Children of different parents never interleave, so edges from hop 1 to hop 2 do not cross
    each other.
- **Edges:** straight lines between node edges.
  - The `k`-th extra edge between the same pair (for example `supersedes` and a near-duplicate) is
    a quadratic curve bowed `14px * ceil(k / 2)`, alternating sides, so parallel edges and their
    labels do not overlap.
  - Edges are drawn under nodes; edge labels are drawn over edges and under nodes.

The plot does not pan or zoom; recentring is the navigation.

## G4. Nodes

Each node is an SVG `<a href>` (focusable, activated by Enter or a click) holding a square and a
label.

- **Normal node:** a 16px square filled with its kind colour (G7), with no border.
- **Centre:** a 28px square filled with its kind colour and a 2px `--accent` outline drawn on its
  edge. Its label is in semibold.
- **Forgotten or superseded node:** visibly secondary. A hollow square, `--surface` fill with a
  2px border in the kind colour, and the label in `--muted`. Its state is always in the label
  text. Other states (invalidated, inactive, expired) draw as normal nodes with their state as
  text.
- **Unavailable node:** a 16px square with `--surface` fill and a 1px dashed `--border`.
  - Its label is the bare ID in monospace, with `unavailable` in `--muted` below it.
  - It is not a link and not focusable: there is nothing to centre on.
  - Its label is plain SVG text, so screen readers still reach it.
- **Labels:** 12px/16px text beside the square, to the right for nodes right of the centre and to
  the left (end-anchored) for the others. The centre's label is centred under its square, 12px
  below it, on a `--surface` knockout drawn over the edges and under the edge labels, so lines do
  not run through it and the arrowheads of incoming links stay visible (DEV-3).
  - Line 1 is the summary, cut to 32 characters with `…`.
  - Line 2, in `--muted`, is `scope kind state` (the scope in monospace).
  - Near the plot's edge a label is measured and fitted rather than clipped (DEV-4): the summary is
    cut further with `…`, the scope moves to its own line with `kind state` below it when line 2
    does not fit, and an unavailable node's ID wraps at a hyphen. Accessible names and titles keep
    the full text.
  - **Placement**, deterministic and greedy, in model order: each hop-1 label moves up or down by
    up to 32px in 8px steps (away from the centre's height first) to clear the node squares and
    the labels placed before it; then each edge label takes the first of the positions at
    `0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74, 0.18, 0.82` along its edge that clears the squares,
    the node labels and the edge labels before it, or the one with the least overlap.
  - The centre and hop-1 nodes always show their label. Hop-2 nodes show it on hover and on keyboard
    focus only, to keep 40 nodes legible (decided by the owner, see Decisions); their accessible
    name always carries the full label.
  - Every node link has the accessible name `<summary>, <scope>, <kind>, <state>`, and an SVG
    `<title>` with the full summary and ID.
- **Focus ring:** a 2px `--accent` square ring at 2px offset outside the node's square, drawn on
  `:focus-visible` (D6). The centre's accent outline sits on the square's edge and the focus ring
  outside it with a visible gap, so a focused centre shows both.
- The toolbar (D4.1) names the centre as text: `Centre` followed by the summary clamped to one
  line, then scope, kind and state in muted text.
  - On the right, the one-line summary: `14 nodes, 17 edges`, or `40 of 57 nodes, 61 edges` when
    capped.
  - It has no controls.

## G5. Edges, legend and `N more`

Edges use `--muted` strokes (6.3:1 light, 7.0:1 dark against `--surface`, D4.4), never a
category colour. The relation is carried by line style and a text label, never by colour alone.
Every edge always shows its line style (and arrowhead). Edges among the centre and hop-1 nodes
always show their text label; the label of an edge to a hop-2 node shows while that hop-2 node is
hovered or has keyboard focus, drawn over the nodes together with that node's label (G4; decided by
the owner, see Decisions):

| Relation | Stroke | Direction | Label |
|---|---|---|---|
| `supersedes` | solid, 1.5px | arrowhead at the `to` end (new → old) | `supersedes` |
| `derived_from` | dashed `6 4`, 1.5px | arrowhead at the `to` end (insight → source) | `derived_from` |
| near-duplicate | dotted `1.5 3`, 1.5px | none | similarity, 3 decimals, monospace (as in D4.5) |
| any other relation | dash-dot `8 3 2 3`, 1px | arrowhead at the `to` end | the stored relation name |

Every link is stored with a direction, so every link edge has an arrowhead; only near-duplicates,
which are unordered pairs, have none.

- Arrowheads are filled 8px triangles in `--muted`, ending at the target's square edge.
- Labels are 12px `--muted` at the edge midpoint (on the curve's apex for bowed edges), or further
  along the edge when the midpoint is taken (G4, Placement; a hop-2 edge's label is placed clear of
  everything always shown), with a 3px
  `--surface` text stroke (`paint-order: stroke`) so they stay legible over lines. It is a halo,
  not a shadow.
- Edges are presentational (`aria-hidden`); their relations are listed as text in the detail view
  of either end.

**Legend:** a 220px column right of the plot, as on the Map. With the detail open at 1200px and
wider (D4.5 side column), it becomes a wrapping row above the plot, as on the Map. It lists only
what the current graph shows, so nothing in it is unused:

- `EDGES`: a 32px sample line per style shown, with its name (`supersedes`, `derived_from`,
  `near-duplicate (similarity)`, `other relation (name)`);
- `KINDS`: a 12px swatch per kind shown, with the kind name;
- `NODES`: `centre`, `forgotten or superseded` and `unavailable` samples, when shown.

**`N more`:** a closed `<details>`, summary `N more`: under the legend column, or under the plot
when the legend is a row above it (G9).

- It lists each undrawn neighbour on one line: the summary clamped to one line as a link to
  `#graph/<id>` (or to `#graph/<id>/<id>` when the detail is open, G6), then `hop 1` or `hop 2`,
  scope, kind and state in muted text.
- An unread ID is shown as the bare ID; it is still a link when it was simply past the read limit.
  It is plain text when it came back `missing`.
- It is hidden when nothing is left over.

## G6. Recentring, detail view and keyboard

- **Recentring:** clicking a node other than the centre, or Enter on it, follows its link.
  - When the detail is open, the link is `#graph/<node>/<node>` and the detail follows the new
    centre.
  - When the detail is closed, the link is `#graph/<node>` and the detail stays closed. At 1024
    the drawer can then be closed once and the graph explored without it covering the plot.
  - `N more` links behave the same.
  - **Focus.** With the detail closed, focus moves to the new centre node once it is drawn. With
    the detail open, the detail changes record and its heading takes focus, as on every change of
    record in D4.5 (`MemoryDetail` already does this); this also keeps focus inside the drawer
    below 1200px, whose Tab cycle must not reach nodes under it. `MemoryDetail` is not changed for
    focus.
- **Centre node:** activating it goes to `#graph/<centre>/<centre>` and opens the centre's detail
  (focus to its heading, D4.5); when the detail is already open on the centre it does nothing.
- **Show graph:** the shared detail view (`web/ui/src/MemoryDetail.tsx`) gets a `Show graph` link
  in its header next to `Close`. It goes to `#graph/<id>/<id>`, on every view including Graph,
  where it recentres on the record shown in the detail. Its accessible name is `Show graph`.
- **Detail placement:** unchanged D4.5. At 1200px and wider it is the 480px side column; the plot
  takes the remaining main column, so the whole graph stays visible. Below 1200px it is the 440px
  overlay drawer over the right side of the plot.
  - `Close`, Escape and Back close it (to `#graph/<centre>`).
  - Closing returns focus to the centre node.
- **Keyboard:** Tab reaches the toolbar, the node links (centre, then hop 1 and hop 2 in model
  order), the legend, `N more` and its links.
  - Enter on a node recentres, Enter on the centre opens its detail; Escape closes the detail
    (D4.5).
  - There is no arrow-key navigation and no other shortcut.
  - The focus ring is visible on every node (G4).
- **Loading:** `Loading graph` as plain text in the plot area until read 1 returns. The centre is
  drawn as soon as read 1 returns, hop 1 after read 2, hop 2 after read 3. There is no animation
  between them, and node positions are recomputed for each step.

## G7. Fixed kind colours and the Map

One colour per kind from the existing flat palette in `web/ui/src/map.ts` (`palette`, as `[light,
dark]`). The slate grey (`SLATE`, index 7) is never used for a kind:

| Kind | Palette index | Light | Dark |
|---|---|---|---|
| `note` | 0 | `#2f6f9f` | `#6fb0e0` |
| `fact` | 1 | `#c2651a` | `#f0a050` |
| `preference` | 2 | `#3f8a4f` | `#7fcf8f` |
| `procedure` | 3 | `#1f8a8a` | `#5fcfcf` |
| `event` | 4 | `#a8860f` | `#e0c050` |
| `insight` | 6 | `#b0506a` | `#e890a8` |

- The mapping is a constant `KIND_COLORS` exported from `map.ts` and used by both views.
- The Graph's square fills use the resolved theme's entry, the same tokens the Map draws with (D6
  theme rule).
- Fills stay at least 3:1 against `--surface` in both themes, as asserted for the Map palette.

**Map change (D4.4 amended).** In Kind colouring, `groupRows` assigns each kind its `KIND_COLORS`
entry instead of the palette colour of its count rank. Nothing else changes:

- the legend still lists the kinds largest first with their counts;
- there are at most six kinds, so there is never an `Other` and no grey;
- a kind's colour is now independent of the data entirely.

Scope group, Scope and State colourings keep the rank-ordered palette and the `Other` rule of
D4.4.

The current text of the modified Map requirement, quoted from `openspec/specs/memory-ui/spec.md`:

> Map SHALL show PCA and UMAP modes and colour points by scope group, scope, kind or state.
> Clicking a point SHALL open its memory detail. The most recent playground results SHALL be
> highlighted where present in either projection. A compatible playground query point SHALL be
> shown in PCA only. Empty and unavailable projections SHALL be explained in plain text.

The current text of the modified detail requirement:

> One detail view SHALL serve every page. It SHALL show scope, kind, state, pinned, importance and
> version first, then a non-derived summary, the full text, source and every metadata key as
> stored, links grouped by relation, and near-duplicates. History, usage and embedding SHALL be
> collapsed sections. Linked and near-duplicate records SHALL open in the same view without
> recording access.

## G8. Empty state

`#graph` with no centre shows one plain line in the content area under an empty toolbar:
`Open a memory and choose Show graph to centre the graph on it.` No legend, plot or sample graph.

## G9. Wireframes

1440 px, detail open (side column, legend as a row above the plot):

```
+--------------------------------------------------------------------------------------------------+
| memi   Overview  Memories  Recall  Map  Graph  Activity                           Theme [Auto v] |
+--------------------------------------------------------------------------------------------------+
| Centre  Box1 GPU driver pinned to 550 ...  fleet:box1 insight live |  +------------------------+ |
|                                                  14 nodes, 17 edges|  | Memory detail          | |
| EDGES -- supersedes  - - derived_from  .... near-dup  -.-> other   |  |  Show graph  Close     | |
| KINDS [#] note [#] fact [#] event [#] insight   NODES [ ] secondary|  | fleet:box1 insight     | |
| +----------------------------------------------------------------+ |  | |live Pinned imp 0.90  | |
| |                       [#] Quantized gguf ...                   | |  | v3 created 2026-10-20  | |
| |                        fleet:box1 note live                    | |  |                        | |
| |       [#] Model load crashed ...      :                        | |  | Box1 GPU driver pinned | |
| |                 \ derived_from     : 0.981                     | |  | to 550 after the CUDA  | |
| |   [ ] Box1 uses the 560 ... --supersedes--> [##] centre        | |  | ... (full text)        | |
| |    fleet:box1 fact superseded     /    |  \                    | |  |------------------------| |
| |                     <-.- split_from    |   - - derived_from    | |  | LINKS                  | |
| |          [#] Box1 host notes ...   depends_on   [#] Insight .. | |  | Supersedes (1)         | |
| |                                 [#] The memi embedding ...     | |  | ...                    | |
| |        . (hop 2 on the outer ring, labels on hover/focus) .    | |  | > History (3 versions) | |
| +----------------------------------------------------------------+ |  +------------------------+ |
| > 3 more                                                           |                             |
+--------------------------------------------------------------------------------------------------+
```

1024 px, detail closed (legend column), then with the drawer open over the plot's right side:

```
+------------------------------------------------------------------------------------+
| memi   Overview  Memories  Recall  Map  Graph  Activity             Theme [Auto v] |
+------------------------------------------------------------------------------------+
| Centre  Box1 GPU driver pinned to ...  fleet:box1 insight live  14 nodes, 17 edges |
| +------------------------------------------------------------+ +----------------+  |
| |                    [#] Quantized gguf ...                  | | EDGES          |  |
| |      [#] Model load crashed ...    :                       | | -- supersedes  |  |
| |              \ derived_from      : 0.981                   | | - - derived_.. |  |
| |  [ ] Box1 uses ... --supersedes--> [##] centre             | | .... near-dup  |  |
| |                   <-.- split_from  |   \ derived_from      | | -.-> other     |  |
| |       [#] Box1 host notes ...  depends_on  [#] Insight ..  | | KINDS          |  |
| |                          [#] The memi embedding ...        | | [#] note ...   |  |
| +------------------------------------------------------------+ | > 3 more       |  |
|                                                                +----------------+  |
+------------------------------------------------------------------------------------+

+------------------------------------------------------------------------------------+
| memi   Overview  Memories  Recall  Map  Graph  Activity             Theme [Auto v] |
+------------------------------------------------------------------------------------+
| Centre  Box1 GPU driver pinned ...                 +-----------------------------+ |
| +------------------------------------------------+ | Memory detail               | |
| |                    [#] Quantized gguf ...      | |       Show graph  Close     | |
| |      [#] Model load crashed ...    :           | | fleet:box1 insight |live    | |
| |  [ ] Box1 uses ... --supersedes--> [##] centre | | Box1 GPU driver pinned to   | |
| |       [#] Box1 host notes ...  depends_on      | | 550 after the CUDA ...      | |
| |                          [#] The memi embed... | | LINKS ...                   | |
| +------------------------------------------------+ | (440px overlay drawer)      | |
|                                                    +-----------------------------+ |
+------------------------------------------------------------------------------------+
```

In the last capture the drawer lies over the right side of the plot and over the legend column;
both keep their size underneath it, and the toolbar summary is covered.

## G10. Testing

- **vitest** in `web/ui/src/graph.test.ts` for the pure model and layout:
  - neighbour order;
  - dedupe of links seen from both ends and of near-duplicate pairs;
  - self-links ignored;
  - hop-2 order by parent;
  - the cap of 40 and the `more` list, including IDs past 100;
  - `missing` IDs and a single-ID `not_found` as unavailable nodes;
  - edge style per relation;
  - identical layout for identical input, and the ring radii and angles.
- **vitest** in `web/ui/src/map.test.ts` for `KIND_COLORS`:
  - six distinct, non-slate entries;
  - Kind colouring independent of counts and row order;
  - the other colourings unchanged.
- **Playwright** `web/ui/e2e/graph.spec.ts` has one test per Graph scenario and the detail's
  `Show graph` scenario. `web/ui/e2e/map.spec.ts` gets `map_kind_colours_are_fixed`. No-touch is
  checked by reading the shown records' usage through the UI read API (`POST /api/get`, itself
  no-touch) before and after the usage flush interval, as `detail.spec.ts` does.
- **Fixture:** a new opt-in data set in `tests/ui_browser_fixture.rs`, `MEMI_UI_FIXTURE_GRAPH`
  (Playwright option `graphData`), applied on top of the rework data set (`MEMI_UI_FIXTURE_REWORK`).
  - It adds only links between existing rework records, so no memory or scope count of other
    tests changes.
  - It gives one record outside the hero record's `fleet:` scope more than 40 memories within two
    hops (for example 12 `depends_on` neighbours, each with 3 more), one with fewer than 40 within
    two hops, and one cross-scope link.
  - The hero record `…a001` already has a supersede chain, three `derived_from` sources, an
    incoming `derived_from` from an insight, `split_from` and `depends_on` links and a
    near-duplicate. The `project:memi` insight with a `derived_from` link to the absent
    `…0fffff` covers the unavailable node.
- **Screenshot gate (D6):** light and dark at 1440 and 1024, at most 2000px per side, in
  gitignored `web/ui/artifacts/`, checked against D6 and the anti-pattern list:
  - the Graph empty, centred with the detail open and closed, capped with `N more` open, and with
    an unavailable node;
  - the Map coloured by kind.

## Risks / Trade-offs

- **Dense neighbourhoods are crowded.** Forty nodes on two rings with labelled edges can overlap.
  The cap, the radial tree, hop-2 labels on focus, label sides by position, the greedy label
  placement and bowed parallel edges limit this. Hop-1 labels can still cross the edges to their
  own hop-2 children (their `--surface` halo keeps them legible). The `N more` list and recentring
  cover the rest. A smarter layout would need a simulation, which is a non-goal.
- **Three sequential reads.** Each is a local in-process read of at most 100 IDs. The centre draws
  after the first, so the view never waits on all three before showing something.
- **Hop-2 order follows hop 1.** A hop-2 node reachable from several hop-1 nodes sits in the sector
  of the first one only; its edges to the others can be long. Accepted for determinism.

## Follow-ups (not in this change)

None requested.

## Decisions

1. **Decided (owner): hop-2 labels on hover and keyboard focus only.** The two-line label of a
   hop-2 node is shown only on hover and keyboard focus; its square, its fill and its accessible
   name are always there, and the accessible name always carries the full label (G4). Up to 39
   permanent two-line labels on two rings would overlap at 1024; the centre and hop 1 always keep
   theirs.
   The text labels of edges to a hop-2 node follow the same rule (owner's decision (b) on DEV-5):
   they show while that node is hovered or keyboard-focused, their line style always; edges among
   the centre and hop 1 always show their label (G5).
2. **Decided (owner): test-only fixture change allowed.** The cap and edge scenarios need links
   that the browser fixture does not have. Task 3.1 adds the opt-in `MEMI_UI_FIXTURE_GRAPH` data
   set in `tests/ui_browser_fixture.rs` (G10). No product Rust code changes.

Settled in review, as details of the owner's decisions:

- Custom relations get an arrowhead like the reserved ones: every link is stored with a
  direction (G5).
- The cap is exactly 40 nodes including the centre (`GRAPH_NODE_LIMIT`), applied before reading
  (G2).
- Recentring keeps the detail open or closed; the centre node opens its detail (G1, G6).
- The `Graph` tab links to `#graph` with its one-line empty state; no last centre is remembered
  (G8).
- Kind colours: note blue, fact orange, preference green, procedure teal, event ochre, insight
  rose (index 6); brown (index 5) and slate are unused (G7).
- The `Graph` tab sits after `Map` (G1).
