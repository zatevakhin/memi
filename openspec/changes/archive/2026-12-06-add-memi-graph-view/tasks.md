# Tasks

Do not start implementation until the proposal, specs and design have been reviewed.

**Conventions:**
- Each milestone is usable on its own and is reviewed before starting the next.
- Scenario labels are `<capability> / <scenario title>`, from the delta spec. Each has one primary
  test, named after the scenario in snake_case, in the file listed. Inherited scenarios of the two
  modified requirements keep their existing tests in the files named.
- Design D6 of the archived `add-memi-ui` change stays binding (design Context).
- No server route, catalog operation, field, setting, `localStorage` key or dependency is added. The
  only Rust change is test-only, in `tests/ui_browser_fixture.rs`.
- Tests use the browser fixture (`tests/ui_browser_fixture.rs`) with a temporary `MEMI_HOME`, the
  fake embedder and ephemeral ports. They never use a real memi home, server, socket or
  embedding endpoint. Each browser test gets a new browser context. Playwright runs locally and in
  review, in Chromium, not in CI.
- **Screenshot gate (every task with a UI change):**
  - Playwright Chromium captures of each affected view, light and dark, at 1440 and 1024 px wide;
  - viewport or clipped captures of at most 2000 px per side, in gitignored `web/ui/artifacts/`;
  - checked against D6 (tokens, hierarchy, anti-pattern list) and the design G9 wireframes before
    ticking.
- When ticking a task, record under it the commands run with their pass/fail counts, the capture
  paths and the review result. Use bounded, noninteractive verification.

# Milestone G1: Fixed kind colours and the graph model

Usable on its own: the Map's Kind colouring uses the fixed kind colours, and the pure graph model
and layout exist with their tests. No Graph view yet.

## 1. Kind colours and graph model

- [x] 1.1 Fixed kind colours (design G7).
  - Export `KIND_COLORS` from `web/ui/src/map.ts`: kind to palette index, `note` 0, `fact` 1,
    `preference` 2, `procedure` 3, `event` 4, `insight` 6, never `SLATE`.
  - In Kind colouring, make `groupRows` use it instead of the count rank. The legend order (largest
    first, with counts) and the Scope group, Scope and State colourings are unchanged.
  - In `web/ui/src/map.test.ts`, test:
    - six distinct non-slate entries;
    - Kind colours independent of counts, ties and row order;
    - the other three groupings unchanged.

  Verify: `npm --prefix web/ui run test` (including `web/ui/src/map.test.ts`) and
  `npm --prefix web/ui run test:e2e -- map.spec.ts --reporter=line`. In `web/ui/e2e/map.spec.ts`
  cover:
  - memory-ui / Map kind colours are fixed (`map_kind_colours_are_fixed`)

  and keep, in `web/ui/e2e/map.spec.ts`:
  - memory-ui / Map changes projection and color grouping (`map_changes_projection_and_color_grouping`)
  - memory-ui / Map overlays the latest playground results (`map_overlays_the_latest_playground_results`)
  - memory-ui / Map handles unavailable data (`map_handles_unavailable_data`)

  Screenshot gate: the Map coloured by kind in PCA, with the detail closed and open.

  Done:
  - `npm --prefix web/ui run test`: 9 files, 103 passed (map.test.ts 36, 4 new: six distinct non-slate kind
    colours, kind colours independent of counts/ties/order, kind legend largest first, the other three
    groupings unchanged). `tsc --noEmit -p web/ui`: clean.
  - `npm --prefix web/ui run test:e2e -- map.spec.ts --reporter=line`: 8 passed, including
    `map_kind_colours_are_fixed` (stored data and a stub with the kinds rotated so every count and rank
    moves; legend swatches, canvas colours and isolated points in the fixed colour, light and dark) and
    the kept `map_changes_projection_and_color_grouping`, `map_overlays_the_latest_playground_results`
    and `map_handles_unavailable_data`.
  - Captures (rework data, PCA, Kind): `web/ui/artifacts/map-pca-kind-{light,dark}-{1440,1024}.png` and
    `web/ui/artifacts/map-pca-kind-detail-{light,dark}-{1440,1024}.png`. Reviewed at full size: flat
    squares, fact orange, note blue, procedure teal, preference green, event ochre, insight rose, no grey;
    the legend keeps largest first with counts (a row above the plot with the side column at 1440, the
    drawer over the plot at 1024). Nothing else changed against the existing Map captures.

- [x] 1.2 Graph model and layout (design G2, G3, G5) in `web/ui/src/graph.ts`, pure functions
  without React:
  - `hop1Ids` and `hop2Ids` (the IDs of reads 2 and 3, at most 100 each);
  - `graphModel` (nodes with hop and order, edges with relation, direction, style and label, the
    `N more` list);
  - `graphLayout` (positions for a plot size);
  - `GRAPH_NODE_LIMIT = 40`.

  Reuse the relation order of `relationGroups` (`web/ui/src/detail.ts`). Treat a single-ID
  `not_found` as `missing`.

  In `web/ui/src/graph.test.ts`, test:
  - neighbour order (reserved relations, custom by name, near-duplicates by similarity, ties by ID);
  - dedupe of a link seen from both ends and of a near-duplicate pair;
  - self-links ignored;
  - hop-2 order by parent, gathered only from drawn hop-1 nodes;
  - the cap of 40 with the `more` list, hop 1 first;
  - IDs past 100 as bare IDs;
  - `missing` and single-ID `not_found` as unavailable nodes without links;
  - edges only between drawn nodes;
  - style, arrowhead (every link, no near-duplicate) and label per relation, with similarity to 3
    decimals;
  - identical layout for identical input;
  - ring radii and angles with and without hop 2;
  - bowed parallel edges.

  Verify: `npm --prefix web/ui run test` (including `web/ui/src/graph.test.ts`). No scenario test
  and no capture yet: the model has no view until task 3.2 (DEV-1).

  Done:
  - `web/ui/src/graph.ts`: `GRAPH_NODE_LIMIT = 40`, `GET_LIMIT = 100`, `neighbours` (on `relationGroups`,
    self-links dropped), `hop1Ids`, `hop2Ids`, `notFoundAsMissing` (one-ID `not_found` as `missing`),
    `graphModel(centre, hop1, hop2)` (each read a `get` result, `'pending'` or `'failed'`), `edgeStyle`
    and `graphLayout(model, width, height)`.
  - `npm --prefix web/ui run test`: 10 files, 115 passed (graph.test.ts 12, covering every listed case).
    `tsc --noEmit -p web/ui`: clean. No scenario test and no capture (DEV-1).
  - Review (G1): added `handles_degenerate_inputs` (graph.test.ts) and
    `puts_an_unknown_kind_into_other_and_keeps_the_known_kinds_fixed` (map.test.ts).
    `npm --prefix web/ui run test`: 10 files, 117 passed (map.test.ts 37, graph.test.ts 13); all e2e
    headless: 27 passed.

## 2. Docs (G1)

- [x] 2.1 Update the `Map` section of `docs/ui.md`: Kind colouring uses one fixed colour per kind,
  named per kind; the other colourings are unchanged. The Graph is not named here until it ships:
  task 4.1 adds that the Graph uses the same kind colours (DEV-2).

  Verify: `cargo test --features test-hooks --test docs` and a reviewer read of the paragraph
  against design G7. No new command is documented.

  Done: `docs/ui.md` `Map`, the `Colours` item: by Kind one fixed colour per kind (note blue, fact orange,
  preference green, procedure teal, event ochre, insight rose), never grey; Scope group, Scope and State
  unchanged. The Graph is not named until task 4.1 (DEV-2). `cargo test --features test-hooks --test docs`:
  9 passed.

# Milestone G2: Graph view

## 3. Graph view

- [x] 3.1 Graph data set in `tests/ui_browser_fixture.rs` (test-only).
  - Add an opt-in `MEMI_UI_FIXTURE_GRAPH`, Playwright option `graphData`, applied on top of the
    rework data set.
  - It adds only links between existing rework records: one record outside the hero record's
    `fleet:` scope with more than 40 memories within two hops, one with fewer, and one cross-scope
    link.
  - No memory, scope, near-duplicate or embedding count of existing tests changes.

  Verify: `npm --prefix web/ui run test:e2e --reporter=line`: every existing spec still passes.

  Done:
  - `tests/ui_browser_fixture.rs`: `seed_graph`, applied inside `seed_rework` when `MEMI_UI_FIXTURE_GRAPH` is set,
    adds only links before the import: `GRAPH_CAPPED` (`…0000000000d8`, in a `project:` scope) `depends_on` 12
    records of its own scope, each `depends_on` 3 records of six other scopes (one unprefixed, three `project:`,
    two `fleet:`; 49 memories within two hops); `GRAPH_SMALL` (`…0000000000e9`, in another `project:` scope)
    `depends_on` 3 records of its own scope, two `monitors` one more each, one `runs_on` a record in a `fleet:`
    scope (7 memories, the cross-scope link). The IDs are asserted in the fixture. `web/ui/e2e/fixture.ts`: option `graphData`.
  - `npm --prefix web/ui run test:e2e -- --reporter=line` (before any view change): 27 passed. No existing spec uses
    `graphData`, so no count they assert can change.

- [x] 3.2 Graph view (design G1 to G6, G8) in `web/ui/src/Graph.tsx`, using `graph.ts`:
  - the `Graph` tab after `Map`, and the routes `#graph`, `#graph/<centre>` and
    `#graph/<centre>/<id>` in `web/ui/src/main.tsx`;
  - the empty line and the toolbar with the centre and node and edge counts;
  - the three no-touch `get` reads with `include_forgotten`, the cap applied before each read, with
    plain loading and error text;
  - SVG nodes (kind fill, centre outline, hollow forgotten or superseded nodes, unavailable nodes,
    labels, accessible names, focus ring) and edges (styles, arrowheads, labels);
  - the legend (column, or a row with the detail open at 1200px and wider) and `N more`;
  - the centre node opening its detail (`#graph/<centre>/<centre>`);
  - recentring by click or Enter on another node, keeping the detail open or closed, with focus on
    the new centre node when the detail is closed and on the detail heading (unchanged
    `MemoryDetail`) when it is open;
  - the shared detail beside the graph (side column at 1200px and wider, drawer below), with
    `Close`, Escape and Back to `#graph/<centre>` and focus returned to the centre node.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- graph.spec.ts
  --reporter=line`. In `web/ui/e2e/graph.spec.ts` cover:
  - memory-ui / Graph opens centred and recentres (`graph_opens_centred_and_recentres`)
  - memory-ui / Graph detail follows the page width (`graph_detail_follows_the_page_width`)
  - memory-ui / Graph shows two hops and caps the rest (`graph_shows_two_hops_and_caps_the_rest`)
  - memory-ui / Graph reads leave usage unchanged (`graph_reads_leave_usage_unchanged`)
  - memory-ui / Graph edges follow the relation (`graph_edges_follow_the_relation`)
  - memory-ui / Graph shows missing targets as unavailable (`graph_shows_missing_targets_as_unavailable`)
  - memory-ui / Graph kind colours match the Map (`graph_kind_colours_match_the_map`)

  Also run `npm --prefix web/ui run test:e2e -- map.spec.ts --reporter=line`; it must pass
  unchanged, including `map_kind_colours_are_fixed`.

  Screenshot gate:
  - the Graph empty;
  - centred on the hero record with the detail open and closed;
  - capped with `N more` open;
  - centred on the insight with an unavailable node;
  - a focused hop-2 node with its label.

  Done:
  - `web/ui/src/Graph.tsx` (view, sequential reads with `read` so a one-ID `not_found` reaches `notFoundAsMissing`),
    routes and the `Graph` tab in `web/ui/src/main.tsx`, styles in `web/ui/index.css`; `useFillHeight` exported from
    `web/ui/src/Map.tsx`. Deviations DEV-3 (centre label under its square), DEV-4 (labels fitted to the plot), DEV-5
    (hop-2 edge labels on hover and focus).
  - `npm --prefix web/ui run test`: 10 files, 117 passed. `tsc --noEmit -p web/ui`: clean.
  - `npm --prefix web/ui run test:e2e -- graph.spec.ts --reporter=line`: 8 passed (the 7 scenarios above and
    `detail_opens_the_graph_from_every_view`). Full `npm --prefix web/ui run test:e2e -- --reporter=line`: 35 passed,
    including `map.spec.ts` unchanged with `map_kind_colours_are_fixed`.
  - `web/ui/e2e/fixture.ts`: `screenshots` picks the Theme select by role and exact name, since node accessible names
    can contain the word `theme`.
  - Captures in `web/ui/artifacts/`, each `-{light,dark}-{1440,1024}.png`: `graph-empty`, `graph-hero` (detail closed),
    `graph-hero-detail`, `graph-capped-more`, `graph-unavailable`, `graph-hop2-focus`. Reviewed at full size: flat
    squares in the fixed kind colours, accent outline on the centre, hollow superseded node, dashed unavailable node
    with its wrapped bare ID, muted edges with labels on a surface halo, legend column (row above the plot with the
    side column at 1440), drawer over the plot at 1024, no clipped label. Known density: with 12 hop-1 nodes the
    G3 hop-1 ring (`R2 / 2`) puts some neighbouring hop-1 labels against each other (`graph-capped-more`), as
    design Risks expects.
  - Review (G2): hop 2 was spread evenly round the outer ring, so in the capped graph most hop-1 to hop-2 edges
    crossed the plot. `graphLayout` now places a radial tree (`ringAngles`, design G3 amended): each hop-1 node a
    sector weighted by its drawn children, its children inside it; the model records each hop-2 node's `parent`.
    Label placement (`placeBoxes`, `edgePoint`, design G4 Placement): hop-1 labels move up to 32px to clear squares
    and earlier labels, edge labels slide along their edge. The centre's knockout hid the arrowheads of links
    entering the centre from below; the centre label now sits 12px below the square and the knockout under the
    edge labels. `graph.test.ts` gains `places_hop_2_in_its_parents_sector_as_a_radial_tree` and
    `finds_points_along_edges_and_places_labels_greedily`; the ring-angle test follows the sectors.
    Before captures: `web/ui/artifacts/before-review/graph-*.png`; after: the same names in `web/ui/artifacts/`.
    DEV-5 resolved by the owner's decision (b): the spec requirement "Graph edges name their relation" and its
    scenario now say that edges to a hop-2 node show their label on hover and keyboard focus, and
    `graph_edges_follow_the_relation` asserts it (on the hero all labels show; recentred on the record it
    supersedes, hop-2 edge labels show only on hover and keyboard focus, and not after a click, leave and Back).
    After review: `npm --prefix web/ui run test` 10 files, 119 passed; `tsc` clean; full e2e 35 passed;
    `graph.spec.ts` 3 more runs 8 passed each and the cap test 5 repeats passed (the 4-vs-3 `get` count seen once
    did not recur).

- [x] 3.3 `Show graph` in the shared detail view (design G6).
  - Add a `Show graph` link to the header of `web/ui/src/MemoryDetail.tsx`, next to `Close`, to
    `#graph/<id>/<id>` on every view.
  - Inside the Graph view the detail's item links use `#graph/<centre>/<id>`.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- graph.spec.ts
  detail.spec.ts memories.spec.ts --reporter=line`. In `web/ui/e2e/graph.spec.ts` cover:
  - memory-ui / Detail opens the graph from every view (`detail_opens_the_graph_from_every_view`)

  and keep, in `web/ui/e2e/detail.spec.ts`:
  - memory-ui / Detail puts the record essentials first (`detail_puts_the_record_essentials_first`)
  - memory-ui / Detail navigates lineage and near-duplicates (`detail_navigates_lineage_and_near_duplicates`)

  and in `web/ui/e2e/memories.spec.ts`:
  - memory-ui / Memory detail shows lineage and versions (`memory_detail_shows_lineage_and_versions`)

  Also rerun `map.spec.ts` (Map kind colours unchanged) and `npm --prefix web/ui run test`
  (`graph.test.ts`, `map.test.ts`).

  Screenshot gate: the detail with `Show graph` open from Memories, Recall and Map.

  Done:
  - `web/ui/src/MemoryDetail.tsx`: `Show graph` (`#graph/<id>/<id>`) beside `Close` in the header; the Graph passes
    `#graph/<centre>/<id>` item links. `detail_opens_the_graph_from_every_view` opens details by URL on four views
    (DEV-6).
  - `npm --prefix web/ui run test`: 117 passed. Full e2e run: 35 passed, including `graph.spec.ts`
    (`detail_opens_the_graph_from_every_view`), `detail.spec.ts` (`detail_puts_the_record_essentials_first`,
    `detail_navigates_lineage_and_near_duplicates`), `memories.spec.ts` (`memory_detail_shows_lineage_and_versions`)
    and `map.spec.ts`.
  - Captures: `web/ui/artifacts/detail-memories-history-*`, `detail-recall-*`, `detail-map-*` (light and dark, 1440
    and 1024): `Show graph` and `Close` right-aligned on the heading's line, plain links, nothing else changed.

## 4. Docs (G2)

- [x] 4.1 Add a `Graph` section to `docs/ui.md` and name the view under `Views`:
  - opening it from `Show graph`;
  - the centre, two hops and the 40-node cap with `N more`;
  - recentring by click or Enter, the centre node opening its detail, and Back;
  - the edge styles and labels, node fills, the hollow forgotten or superseded nodes, and
    unavailable nodes;
  - that node fills use the same fixed kind colours as the Map's Kind colouring, stated in both the
    `Graph` section and the `Colours` item of the `Map` section (DEV-2);
  - the detail placement;
  - that it only reads, without recording usage.

  Update `Detail view` for the `Show graph` link.

  Verify: `cargo test --features test-hooks --test docs` and a reviewer read of the guide against
  design G1 to G8. No new command is documented.

  Done: `docs/ui.md`: `Graph` named under `Views`; new `Graph` section (opening, size and `N more`, layout,
  navigation, nodes with the Map's kind colours, edges, detail placement, reads only); `Detail view` names the Graph
  and `Show graph`; the Map `Colours` item says the Graph uses the same colours. `cargo test --features test-hooks
  --test docs`: 9 passed.
  - Whole-change review: the opening line of `docs/ui.md` and the README `Web UI` paragraph now name the Graph.
    Leftovers removed: the unused `data-secondary` attribute, the `RING_MARGIN` and `overlaps` exports, and the
    legend's copy of the edge styles (now `EDGE_STYLES` in `graph.ts`). `npm --prefix web/ui run test` 10 files,
    119 passed; `tsc` clean; `cargo test --features test-hooks --test docs` 9 passed; `graph.spec.ts map.spec.ts
    detail.spec.ts memories.spec.ts` 22 passed; the cap test 5 repeats passed; full e2e twice, 35 passed each.
