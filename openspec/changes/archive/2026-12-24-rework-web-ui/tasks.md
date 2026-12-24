## 1. Server reads

- [x] 1.1 Allow `entity.list` and `entity.show`. Verify UI serves the graph read, UI refuses mutations and UI entity reads follow policy and leave usage unchanged in `tests/ui_api.rs`.
- [x] 1.2 Add `POST /ui/api/overview`. Verify Overview describes a package with unknown names, An empty store has an empty overview and activity, and UI reads reveal nothing of hidden scopes in `tests/ui_reads.rs`.
- [x] 1.3 Add `POST /ui/api/entities`. Verify Entities are ordered by use, filtered and paged in `tests/ui_reads.rs`.
- [x] 1.4 Add `GET /ui/api/activity`. Verify the scenarios of "The activity read hands over from history to live events", "The activity read filters before it counts" and "Activity events are recognisable changes" in `tests/ui_reads.rs`; Activity recovers from an expired cursor needs `--features test-hooks`.
- [x] 1.5 Return each record's type on the Map. Verify Projection is deterministic and policy filtered in `tests/ui_map.rs`.
- [x] 1.6 Describe the reads in `docs/ui.md`. The current UI still builds and passes its tests, so no scenario of the old pages changes yet.
- [x] 1.7 Send what a title is made of with `overview` and `activity`, and let `entities` take `keys`. Verify Overview describes a package with unknown names and Entities are ordered by use, filtered and paged in `tests/ui_reads.rs`.
- [x] 1.8 Add `records`, `search`, `tally` and `failed` for Search and the tables, `changes` and `relations` for the entity page. Verify the scenarios of "The search reads narrow query and recall for the page", "The tally and failed reads count and name records" and "The entity reads page through changes and relations" in `tests/ui_reads.rs` and `tests/mcp.rs`, and UI reads reveal nothing of hidden scopes with them.
- [x] 1.9 Return live neighbours first from `graph`. Verify Graph has live neighbours first in `tests/graph.rs`.
- [x] 1.10 Leave forgotten records out of the Map. Verify Projection leaves out forgotten memories in `tests/ui_map.rs`.
- [x] 1.11 Count in `entities` what is not current. Verify Entities count what is not current by state in `tests/ui_reads.rs`.
- [x] 1.12 List every group in `overview`, and page through entities in the order of its members. Verify Overview lists every group, Overview cuts pairs of topics and completes those of one, and Entities go on where the overview stops in `tests/ui_reads.rs`.

## 2. Foundation

- [x] 2.1 Decide the look on the test stores: an empty one, plain notes, and a layout nobody here designed. No scenario.
- [x] 2.2 Replace React with SvelteKit and Bits UI in `web/ui`, with the build, Nix and CI steps that depend on it. Cover Auto follows the browser scheme and Saved choice wins before first paint in `web/ui/e2e/shell.spec.ts`; Embedded page and catalog reads stays in `tests/ui_api.rs`.
- [x] 2.3 Colours, letters, scope names, routing, Ctrl+K and the record panel. Cover the scenarios of "Marks come from what the store contains", "Scope names are opaque", "Search is reachable from every page", "Addresses restore the page" and "One detail panel shows a record everywhere" in `web/ui/e2e/shell.spec.ts` and `web/ui/e2e/detail.spec.ts`.
- [x] 2.4 One shared stream with collected refreshes. Cover the scenarios of "Pages stay current without moving under the reader" in `web/ui/e2e/live.spec.ts`.

## 3. Pages

- [x] 3.1 Home. Cover the scenarios of "Home answers what changed, what is here and what needs attention" and "Missing information has its own review path" in `web/ui/e2e/home.spec.ts` and `web/ui/e2e/search.spec.ts`.
- [x] 3.2 Search and the scope picker. Cover the scenarios of "Search finds and filters records in one page" and "The scope picker scales with many scopes" in `web/ui/e2e/search.spec.ts`.
- [x] 3.3 Views and the reference page. Cover the scenarios of "Every type has a table and every view a form", "A view runs the same question as an agent" and "Package definitions have a reference page" in `web/ui/e2e/views.spec.ts`, and Compare a view with an agent also in `tests/ui_api.rs`.
- [x] 3.4 Graph and the entity page. Cover the scenarios of "Graph opens with the shape of the store", "Graph leads from a type to its neighbours" and "An entity has its own page" in `web/ui/e2e/graph.spec.ts` and `web/ui/e2e/entity.spec.ts`.
- [x] 3.5 Map, Context and Activity. Cover the scenarios of "Map shows the projection with the store's marks", "Map gives every group a mark and fits the plot", "Map can be paused" and "Map remembers its settings" in `web/ui/e2e/map.spec.ts`, of "Map names the regions where records stand close together" in `web/ui/src/lib/map/regions.test.ts`, of "People can inspect task context without changing it" in `web/ui/e2e/context.spec.ts` and of "Activity opens with recent events" in `web/ui/e2e/activity.spec.ts`.
- [x] 3.6 The status of the server on Home, in the header and in the panel. Cover the scenarios of "The status of the server is in sight", "Server details open in the panel" and "The status stays current" in `web/ui/e2e/server.spec.ts`, and the words of each state in `web/ui/src/lib/status/says.test.ts`.
- [x] 3.7 Set apart what is not current. Cover the scenarios of "Graph sets apart what is not current" in `web/ui/e2e/graph.spec.ts`, of "Map hides what is not current until asked" in `web/ui/e2e/map.spec.ts` and Records that are not current are counted by state in `web/ui/e2e/home.spec.ts`.
- [x] 3.8 Let every number lead to everything it counts. Cover the scenarios of "Every number leads to everything it counts" in `web/ui/e2e/numbers.spec.ts`.

## 4. Completion

- [x] 4.1 Verify A package installed into a running store works everywhere and A store of plain notes in `web/ui/e2e/unfamiliar.spec.ts` with `tests/fixtures/unfamiliar.toml`.
- [x] 4.2 Remove `GET /ui/api/events` with `tests/ui_events.rs`. Verify UI refuses mutations in `tests/ui_api.rs`.
- [x] 4.3 Rewrite `docs/ui.md` and the UI part of `README.md`, and the Purpose of `memory-ui` when this change is archived. Verify Documented UI examples work in `tests/docs.rs`.
