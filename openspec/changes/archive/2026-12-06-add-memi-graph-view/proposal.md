# Proposal: add a centred memory graph to the web UI

## Why

The shared detail view lists one memory's links and near-duplicates, one level deep. To see how a
supersede chain, an insight's sources and the records around them connect, the owner has to follow
links one at a time and keep the picture in their head. A small graph centred on one memory, two
hops deep, shows that neighbourhood at once, from data the UI already reads.

## What Changes

- **Graph view.** A new `Graph` tab in the navigation, a full-width view centred on one memory
  (`#graph/<id>`). It shows the centre, its neighbours (links in both directions and
  near-duplicates) and their neighbours: at most 40 nodes, the rest listed under `N more` as plain
  links. Clicking another node, or Enter on it, recentres the graph on that node; the centre node
  opens its detail. Without a centre the view shows one plain line saying how to open a graph.
- **Reads.** At most three no-touch `get` batches per centre (centre, hop 1, hop 2), with
  `include_forgotten`, like the detail view's item read. A link target that cannot be read is an
  unavailable node labelled with its bare ID.
- **Drawing.** Plain SVG with a deterministic layout: the centre in the middle, hop 1 on a ring,
  hop 2 on an outer ring. Nodes are flat squares filled with their kind's colour; the centre has an
  accent outline; forgotten and superseded nodes are drawn hollow; scope, kind and state are given
  as text. Each edge has its own line style and a text label: `supersedes` solid,
  `derived_from` dashed and other relations thin dash-dot with their stored name, each with an
  arrowhead at the link's target; near-duplicates dotted and undirected with their similarity. A small legend names the edge
  styles and kind colours shown.
- **Detail view.** The shared detail view gains a `Show graph` link, so the graph opens from
  Memories, Recall, Map, Activity and Overview. On the Graph view the detail sits beside the graph
  as on the other views: a side column at 1200 px and wider, an overlay drawer below.
- **Fixed kind colours.** Each kind (note, fact, preference, procedure, event, insight) gets one
  fixed colour from the existing Map palette, never the slate grey. The Map's Kind colouring
  switches to these colours, so Map and Graph agree.

## Non-goals

- A whole-store graph, or any graph not centred on one memory.
- Force-directed or other simulated layouts, or any randomness in the layout.
- A new server route, catalog operation, field, setting or `localStorage` key; any Rust change
  outside test fixtures; a new dependency (graph or chart library).
- Creating, editing or removing links from the UI.
- Fixed colours for the Map's Scope, Scope group or State colourings; they stay as they are.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `memory-ui`: the Graph view, the `Show graph` link in the shared detail view, and fixed kind
  colours in the Map.

## Impact

- **Browser HTTP:** the Graph reads only the existing `POST /api/get` of the UI listener, which
  already forces no-touch and honours the scope policy. The Map keeps `POST /api/map` unchanged.
  New hash routes `#graph`, `#graph/<id>` and `#graph/<id>/<detail id>` exist only in the browser.
  No new `localStorage` key.
- **CLI, MCP and control protocol:** no change. No new protocol method, MCP tool or resource.
- **Server:** no new route or operation; no Rust change outside `tests/ui_browser_fixture.rs`,
  which gains an opt-in graph data set for browser tests.
- **Dependencies and build:** none added. The Graph is React and plain SVG in the existing
  `web/ui` bundle.
- **Store and embedding endpoint:** unchanged; the Graph sends no embedding requests.
