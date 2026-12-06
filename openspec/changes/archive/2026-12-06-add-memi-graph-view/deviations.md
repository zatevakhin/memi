# Deviations

## DEV-1: Milestone G1 has no Graph scenario test
- Ref: tasks.md, Milestone G1 (tasks 1.1, 1.2, 2.1)
- Planned: each milestone's Verify includes `web/ui/src/graph.test.ts`, the Playwright
  `web/ui/e2e/graph.spec.ts` with one test per scenario, `map.spec.ts`/`map.test.ts` for the fixed
  kind colours, the screenshot gate and a `docs/ui.md` update.
- Implemented: G1 (fixed kind colours and the pure graph model) runs `graph.test.ts`, `map.test.ts`,
  `map.spec.ts` (`map_kind_colours_are_fixed`), the screenshot gate on the Map and a `docs/ui.md` Map
  update. It has no `graph.spec.ts` tests because the Graph view does not exist until G2. G2 runs
  every item, including all Graph scenarios in `graph.spec.ts`.
- Why: a scenario test needs the view; the rules forbid throwaway views for milestones.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Every Graph scenario still has exactly one test in `graph.spec.ts`, run in task
  3.2 and 3.3; G1's only scenario (`map_kind_colours_are_fixed`) is tested in G1. No requirement
  or design decision asks for a Graph browser test before the view exists, and tasks.md (task 1.2)
  already states the split, so no file needed a further change.

## DEV-2: The Map section of docs/ui.md does not name the Graph yet
- Ref: tasks.md, task 2.1
- Planned: the `Map` section says Kind colouring uses one fixed colour per kind, "the same as the
  Graph will use".
- Implemented: the `Map` section names the fixed colour of each kind and says no kind is grey, and
  that the other colourings keep the count ranking and `Other`. It does not mention the Graph, which
  does not exist until Milestone G2; task 4.1 (Graph section) adds that the Graph uses the same
  colours.
- Why: the user guide describes the shipped UI; a reference to a view that is not there yet would be
  wrong for anyone reading the docs at Milestone G1.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. No spec requirement or design decision asks the guide to name the Graph before
  it ships; design G7 only fixes the colours, which the paragraph states per kind, and they match
  `KIND_COLORS`. tasks.md now says so in task 2.1, and task 4.1 requires the Graph section and the
  Map `Colours` item to state that the Graph uses the same kind colours, so Milestone G2 adds it.

## DEV-3: The centre's label sits under its square
- Ref: design.md G4 (Labels: "to the right for nodes right of the centre and to the left (end-anchored) for the others"); task 3.2
- Planned: every label beside its square; the centre, not right of itself, would get its label on the left.
- Implemented: the centre's two-line label is centred under its square, on a `--surface` knockout rectangle (no border) so edges do not run through it. Hop-1 and hop-2 labels follow G4 unchanged.
- Why: on the left, the 200 px centre label covered the midpoint labels of the hop-1 edges (in the hero graph `split_from` sat on top of it). Under the square it is clear of every hop-1 edge label, which sit at half the hop-1 radius.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. No spec requirement fixes the label side; the design G4 Labels item now describes the centre label under its square on a `--surface` knockout. Review fix: the knockout started 3px under the square and hid the arrowheads of links entering the centre from below (hero graph: the incoming `derived_from` and `depends_on`); the label now sits 12px below the square and the knockout is drawn under the edge labels, so every arrowhead and every edge label near the centre stays visible.

## DEV-4: Labels near the plot's edge are cut shorter or wrapped, never clipped
- Ref: design.md G3 (`R2 = min(width, height) / 2 - 56`), G4 (summary cut to 32 characters; unavailable label is the bare ID); task 3.2
- Planned: a 32-character summary line and a `scope kind state` line beside each node.
- Implemented: G3's radii leave 56 px outside the outer ring, enough for two lines vertically but not for a 200 px label at the left and right of the rings, so labels were clipped by the plot's edge (seen at 1024 and with the detail open at 1440). Labels are measured (canvas `measureText`): the summary is cut further with `…` to fit, the scope moves to its own line with `kind state` below it when line 2 does not fit, and an unavailable node's bare ID wraps at a hyphen instead of being cut. The accessible name and `<title>` keep the full text. The layout itself (`graphLayout`) is unchanged.
- Why: clipped text at the plot border; G3 is a reviewed design decision, so the labels adapt rather than the radii.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. It keeps every label inside the plot and the full text in accessible names and titles; no requirement fixes the cut length. Design G4 now describes the fitting. The layout change made in review (radial tree, see G3) keeps the 56px margin, so the fitting is still needed.

## DEV-5: Labels of edges to hop-2 nodes show on hover and keyboard focus only
- Ref: specs/memory-ui/spec.md, Requirement "Graph edges name their relation" ("Each edge SHALL show its relation by line style and text"); design.md G5 (labels at every edge midpoint); task 3.2
- Planned: every edge always shows its text label.
- Implemented: edges between the centre and hop 1, and between hop-1 nodes, always show their label. An edge with a hop-2 end always shows its line style and arrowhead, and its label is drawn, over the nodes, while that hop-2 node is hovered or has keyboard focus, together with that node's label (the owner's decision 1 for hop-2 labels). The legend names every style shown.
- Why: in the capped fixture graph (39 edges, 27 of them to hop 2) the always-on `depends_on` labels piled up into an unreadable band across the plot; the owner already decided the same for hop-2 node labels to keep 40 nodes legible. Restoring always-on labels is one condition in `Plot` (`web/ui/src/Graph.tsx`).
- Contradicts a requirement or design decision: yes (the relation is always given by line style and in the legend, but its text only on hover or focus for hop-2 edges)
- Status: resolved
- Ruling: resolved by the owner's decision (b), hover and focus. In review the always-on alternative was tried on the radial-tree layout with greedy label placement: at 1440 most of the 39 labels fit, but at 1024 the 27 extra `depends_on` labels piled onto hop-1 labels and each other. The owner chose to keep the code's behaviour and amend the spec: the requirement "Graph edges name their relation" now says every edge shows its relation by line style, edges among the centre and hop 1 always show their text label, and the label of an edge to a hop-2 node shows while that node is hovered or keyboard-focused. Its scenario says the same and `graph_edges_follow_the_relation` asserts it: every inner edge label is present, every hop-2 edge is drawn without a label, and a hop-2 edge's label appears with its relation name while its hop-2 node is hovered and while it has keyboard focus, and is gone after each. design.md G5 and Decision 1 describe it.

## DEV-6: `detail_opens_the_graph_from_every_view` opens most details by URL
- Ref: specs/memory-ui/spec.md, Scenario "Detail opens the graph from every view"; task 3.3
- Planned: open a memory's detail from Memories, Recall, Map, Activity and Overview and choose `Show graph` each time.
- Implemented: Recall opens the detail by clicking a result; Memories, Map, Activity and Overview open it at `#<view>/<id>` (the route each of them uses for its own detail). Every time the test checks the `Show graph` href, follows it and checks the Graph tab, the centre and the open detail. Opening details by click from each view is already covered by those views' own specs.
- Why: the hero record is not reliably among Overview's 8 newest or the Activity log without extra fixture writes; the scenario's subject is `Show graph`, which is identical on every view.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The requirement is that `Show graph` opens the Graph centred on the record from the detail on every view; the test checks the link, follows it and checks the tab, centre and open detail on all five views and inside the Graph. `#<view>/<id>` is the route each view uses for its own detail, and opening by click on those views is covered by their own specs. No requirement or design decision is contradicted; tasks.md task 3.3 already records it.
