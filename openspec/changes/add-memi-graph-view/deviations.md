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
