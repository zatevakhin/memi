# Deviations

## DEV-1: Map has no scope selector
- Ref: task 5.1 instruction "fetch `/api/map` (scope selection like other views)"; design D5
- Planned: scope selection like other views.
- Implemented: no selector. `POST /api/map` takes only `query` and returns every scope the server policy allows (D5, `src/ui/map.rs`), and PCA is fitted on that whole set. Scope is a colour grouping (Color by Scope) with a per-scope count in the legend. Filtering in the browser would change nothing the PCA basis was fitted on and would need a second UMAP run per choice.
- Why: the specified API and the Map requirements have no scope parameter; adding a filter would be unrequested UI.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The Map requirement and D5 define no scope filter (D5 population is every allowed memory, and the PCA basis is fitted on that set); a client-side filter would be a setting for something the API does not have (D6 reject list). D4's Map row now states that scope is a colour grouping, not a selector.

## DEV-2: Map e2e needs headed Chromium on a virtual display with a Vulkan GPU
- Ref: task 5.1 Verify; design D7 ("Exercise real Atlas and WASM in Chromium for Map")
- Planned: `npm --prefix web/ui run test:e2e -- map.spec.ts` in the existing Chromium launch.
- Implemented: Embedding Atlas 0.27 `EmbeddingView` has no WebGL fallback. It calls `navigator.gpu.requestAdapter()` and requires the `shader-f16` feature. Headless Chromium has no adapter, and headless SwiftShader/lavapipe CPU adapters are blocklisted by Chromium ("CPU adapters not fully tested", crbug.com/40057808) even with `--enable-unsafe-webgpu --use-webgpu-adapter=swiftshader --enable-unsafe-swiftshader`. What works on this NixOS host (Chromium 158, NVIDIA RTX 5080 Laptop, driver 595): headed Chromium on Xvfb with `--enable-unsafe-webgpu --enable-features=Vulkan --use-angle=vulkan --ignore-gpu-blocklist --disable-vulkan-surface --disable-gpu-sandbox --enable-dawn-features=vulkan_enable_f16_on_nvidia`, `VK_ICD_FILENAMES=/run/opengl-driver/share/vulkan/icd.d/nvidia_icd.json`, and `LD_LIBRARY_PATH` including `/run/opengl-driver/lib`. Without the Dawn toggle the NVIDIA adapter omits `shader-f16` and Atlas refuses it. `web/ui/playwright.config.ts` applies these when `MEMI_UI_VULKAN_ICD` is set and runs headed when `MEMI_UI_HEADED=1`. Command: `nix shell nixpkgs#xvfb-run -c xvfb-run -a -s '-screen 0 1600x1200x24' env MEMI_UI_HEADED=1 MEMI_UI_VULKAN_ICD=/run/opengl-driver/share/vulkan/icd.d/nvidia_icd.json npm --prefix web/ui run test:e2e -- map.spec.ts`. In the default headless launch `map.spec.ts` fails with a message naming this requirement; every other spec passes headed or headless. A host with no GPU cannot run the Map e2e. The browser gets a plain `The map renderer is unavailable: ...` alert when WebGPU or `shader-f16` is missing (tested by hiding `navigator.gpu`).
- Why: the renderer is WebGPU-only; no verified software path exists.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved by the user's decision to replace the renderer (task 5.2). The Map is now our own Canvas 2D scatter and needs no WebGPU, `shader-f16`, headed browser, Xvfb or Vulkan; `map.spec.ts` runs in the default headless launch with every other spec, and the headed launch path is gone from `web/ui/playwright.config.ts`. D5 no longer has a "Browser requirement" bullet. The earlier decision (a) (task 5.1 notes in `tasks.md`) and the flags above are history.

## DEV-3: Atlas canvas keeps its own white/black background
- Ref: design D6 token table (`--background` "Page and map surround"), D6 Theme
- Planned: map surround from the D6 tokens, Atlas theme following the resolved theme.
- Implemented: `config.colorScheme` and the `theme` object follow the resolved light/dark choice, and the plot sits in a 1px `--border` frame on the `--background` page. Atlas hard-codes the canvas clear colour (`#fff` light, `#000` dark, `chunk-CW1KkFbX.js` `backgroundColor`) and exposes no option for it, so inside the frame the canvas is pure white or black rather than `--surface`. The point colours (palette in `src/map.ts`) and the overlay colours (`--text`, `--bad`) are chosen to read on both. Atlas also draws points with some transparency that `opacity: 1` does not remove, so plotted colours are a little paler than the legend swatches.
- Why: not configurable in the library; replacing it would mean forking the renderer.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved by the user's decision to replace the renderer (task 5.2): the Atlas canvas no longer exists. Our canvas is transparent over a `--surface` frame, so the plot background is the D6 token in both themes and points are drawn in the exact palette colours; the `mix-blend-mode` workaround is removed.

## DEV-4: UMAP WebAssembly ships inline, not as a separate asset
- Ref: task 5.1 instruction "check ... that the WASM asset is embedded and served by rust-embed with the right MIME type (`application/wasm`)"
- Planned: a `.wasm` file under `dist/assets` served as `application/wasm`.
- Implemented: the UMAP module of Embedding Atlas (imported through the `embedding-atlas-umap` Vite alias to `embedding-atlas/dist/umap.js`) carries the WASM as an inline `data:application/wasm;base64,...` URL inside the lazily loaded `umap-*.js` chunk, so `dist` has no `.wasm` file and `application/wasm` is never served. The e2e test asserts that every `/assets/` response (the `umap-*.js` chunk, the canvas chunk, the CSS) is 200 with a script or CSS type, that the UMAP chunk loads, and that no worker or `react-*` renderer chunk is requested. Sizes after the renderer replacement: `index-*.js` 267 kB (83 kB gzip, loaded by every view), `umap-*.js` 2.49 MB (653 kB gzip, loaded when UMAP first runs), `MapCanvas-*.js` 5 kB; `dist` is 2,780,434 bytes (was 8,655,037) and 740,777 bytes are embedded after gzip (was 2,510,762).
- Why: the library's build inlines it.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. No spec requirement or design decision names a separate WASM asset or `application/wasm`; the asset requirement is that bundled assets are served, which the e2e test checks. The base64 overhead (about a third of the 2.5 MB module) is now in a chunk loaded only when UMAP runs. Updated for task 5.2: the WebGPU renderer chunk and the three Atlas workers are no longer built.

## DEV-5: Atlas peer dependencies are installed but unused
- Ref: design D4/D5 ("does not need Mosaic or DuckDB", "no charting stack")
- Planned: only the UMAP module (task 5.2; originally only the standalone view).
- Implemented: `embedding-atlas` 0.27.0 declares `@uwdata/mosaic-*`, `vgplot` and `@duckdb/duckdb-wasm` as non-optional peer dependencies, so npm installs them and they appear in `package-lock.json`. Nothing imports `EmbeddingAtlas` or `EmbeddingView`, only the UMAP module; the built chunks contain no DuckDB (checked). `package-lock.json` and `npmDepsHash` in `flake.nix` are unchanged by task 5.2 (the package stays, so its peers stay installed). The Nix package build was not run.
- Why: npm resolves non-optional peers; `--legacy-peer-deps` would make `npm ci` in `build.rs` and Nix disagree with the lockfile.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. D5 says the view does not need Mosaic or DuckDB, and none of it is bundled (no `duckdb` in `dist/assets`). The cost is install-time only (about 13 MB `@uwdata` and 84 MB `@duckdb` in `node_modules`); dropping them would need `legacy-peer-deps` plus a regenerated lockfile and `npmDepsHash` that cannot be verified here without a Nix build. The package stays for its UMAP WASM, so the peers stay as install-time dependencies.

## DEV-6: Browser fixture and screenshot helper changes
- Ref: task 3.1 harness (`tests/ui_browser_fixture.rs`, `web/ui/e2e/fixture.ts`)
- Planned: the existing seed for all specs.
- Implemented: an opt-in `MEMI_UI_FIXTURE_MAP` (Playwright option `mapData`) seeds about 50 more memories in five topics, scopes and kinds, with some invalidated and one superseded, and gives the 22 near-duplicate facts distinct vectors inside the platform topic instead of one stacked point (still cosine above 0.99). The other specs use the unchanged seed. The `screenshots()` overflow check now polls `scrollWidth <= viewport width` instead of `scrollWidth == width`, because headed Chromium shows a classic scrollbar that narrows the client width.
- Why: the base seed puts 22 facts at one point and has too few memories to make the Map readable.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The seed is test-only and opt-in (only `map.spec.ts` uses it); the other specs keep the unchanged seed and pass headless (9 passed). D7 asks for deterministic fixtures, which this keeps. The overflow check still fails on any page wider than the viewport.

## DEV-7: One item read for links and near-duplicates
- Ref: design D4.5 "Item reads"; task 8.2
- Planned: linked IDs and near-duplicate IDs read in two separate no-touch `get` batches, so one failing batch does not blank the other.
- Implemented: one no-touch `get` batch (`include_forgotten`) for every linked and near-duplicate ID (`relatedIds` in `web/ui/src/detail.ts`, `Lineage` in `web/ui/src/MemoryDetail.tsx`). `links` already omits link targets in disallowed scopes, and `record_duplicates` (`src/retrieval/similar.rs`) records near-duplicates only within one scope, which never changes, so the combined read cannot fail on policy. IDs in `missing` (purged sources) are shown as their bare ID. D4.5 and task 8.2 are updated to match. `detail_puts_the_record_essentials_first` asserts exactly two `get` requests when a detail opens: the record and the one batch.
- Why: owner-approved correction: one item read.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The owner approved the correction, D4.5 "Item reads" and task 8.2 already state it, and the premise holds in the code: `record_duplicates` only pairs memories with the same `scope_id` (`src/retrieval/similar.rs`), and `links` omits disallowed targets. The e2e asserts exactly two `get` requests per opened detail, and the no-touch check in `detail_navigates_lineage_and_near_duplicates` passes.

## DEV-8: Defaulted summary is recognised by comparison
- Ref: design D4.5 Order item 2 ("only when it is not derived from the text (`summary_defaulted` false)")
- Planned: hide the summary when `summary_defaulted` is true.
- Implemented: the `get` response has no `summary_defaulted` field (it is stored and exported, not returned by reads), and the rework adds no server field. `summaryIsDerived` in `web/ui/src/detail.ts` mirrors `default_summary` in `src/model.rs` (the first 200 characters plus `…` when the text is longer) and hides the summary when it equals that. A written summary identical to the derived one is also hidden; it repeats the text's start, so nothing is lost. Version snapshots use the same rule.
- Why: no read field exists, and adding one is outside the rework's scope.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The rework adds no server field (D4 rework intro), and the Detail scenario asks only that the text is shown once. `summaryIsDerived` counts with `Array.from`, i.e. Unicode scalar values, as `text.chars().take(200)` does in `default_summary`; `detail.test.ts` covers a two-byte character at the 200 boundary and 201 astral characters (where a UTF-16 count would cut at 100). D4.5 Order item 2 now states the comparison instead of `summary_defaulted`.

## DEV-9: Extra e2e tests and viewport screenshots
- Ref: task 8.1/8.2 Verify; D6 Review; `web/ui/e2e/fixture.ts`
- Planned: the named scenarios in `detail.spec.ts` and the existing specs; screenshots of the five views and the detail.
- Implemented: `web/ui/e2e/views.spec.ts` (`views_follow_the_shell_and_hierarchy_rules`) opens the five views on the rework data set, asserts the D4.1 shell (active tab, no `h1` or repeated view title, toolbar directly below the header), muted zeros, one uppercase label level and the two-line clamp, and takes the 8.1 captures. `detail.spec.ts` has a fourth test, `detail_screenshots_from_memories_recall_and_map`, for the 8.2 captures of the hero record (lineage, near-duplicate, metadata, open history) from Memories, Recall and Map. `screenshots()` now takes viewport captures (1000 px high) instead of full-page ones, so every capture is at most 2000 px per side. The rework data set is opt-in (`MEMI_UI_FIXTURE_REWORK`, Playwright option `reworkData`); it is added to the base seed, which the other specs keep unchanged.
- Why: the screenshot gate needs captures with the rework data set, which no named scenario covers; full-page captures of the long views exceeded 2000 px.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. D6 Review allows viewport or clipped captures of at most 2000 px per side, and the task conventions allow tests beyond the scenario tests; each named scenario still has its one primary test. The two extra tests only add assertions and captures, and the rework data set stays opt-in. Viewport captures show the first 1000 px of each view; the Overview's lower tables are not captured, which U6 (Overview rebuild) should cover with clipped captures. Task 8.1 and 8.2 Verify now name the two tests.

## DEV-10: Filters disclosure is a button, not `<details>`
- Ref: design D6 Hierarchy ("Disclosure (`<details>`) for secondary content, with a plain triangle marker"); D4.7 (closed `Filters` section in the toolbar row); task 9.1
- Planned: a closed `<details>` `Filters` in the Memories toolbar row.
- Implemented: a `<button aria-expanded aria-controls="memory-filters">` with a plain `▸`/`▾` marker and the summary text (`Filters`, or `Filters: kind fact, near duplicates`) sits in the toolbar row; when open, the filter controls (`role=group`, name `Filters`) form a full-width row below the toolbar, above the table (`web/ui/src/Memories.tsx` `Controls`/`FilterPanel`). A native `<details>` renders its content inside its own box, so in the toolbar row the open controls would start halfway across the page and push the row apart. Behaviour matches the WAI-ARIA disclosure pattern (Enter/Space toggle, state announced); a long summary ellipsizes with the full text in its title so the row stays one line at 1024 px.
- Why: keep the summary in the one-line toolbar of the D4.7 wireframe and the open controls aligned under it.
- Contradicts a requirement or design decision: yes (D6 names `<details>` as the disclosure element)
- Status: accepted
- Ruling: accepted. D6's intent is a quiet disclosure with a plain triangle marker whose summary names what is active; the button keeps exactly that look and the WAI-ARIA disclosure behaviour (checked in `memory_filters_compose_across_pages` and the `memories-filters-open-*` captures), and no spec requirement names the element. A `<details>` in the toolbar row would open its controls inside the row. D6 Hierarchy now allows a `<button aria-expanded>` where the summary sits in a toolbar row and the content opens in its own row, and D4.7 says so. Recall's Filters (D4.6, U7) keep `<details>`.

## DEV-11: The folded picker row holds listed zero-live scopes, not the empty and forgotten-only ones
- Ref: spec scenarios `Picker filters and groups scopes` and `Overview groups scopes by prefix`; D4.2 Counts; task 8.1 fixture; `tests/ui_browser_fixture.rs` `seed_rework`
- Planned: the empty scope and the forgotten-only scope appear in the folded `N scopes without live memories` row.
- Implemented: with part B on main, `scopes` (and per-scope `stats`) omit empty and forgotten-only scopes entirely; they only list zero-live scopes that hold other non-forgotten records. The rework fixture now also imports two such scopes, `project:legacy` (three superseded records, a `project:` group member) and `inbox` (two expired records, ungrouped), with fixed IDs after all generated data so nothing else in the seed changes. The fold row shows those two (`2 scopes without live memories`); `picker_filters_and_groups_scopes` asserts that `project:fleet`, `project:flkr` (forgotten-only) and `scratch`, `project:archive` (empty) are not listed at all. The picker still lists only what `scopes` returns.
- Why: B hides empty and forgotten-only scopes, so they cannot appear in the picker or the Overview scope table.
- Contradicts a requirement or design decision: yes (scenario wording: "the empty and forgotten-only scopes appear only after expanding the row")
- Status: accepted
- Ruling: accepted. The requirement ("folds scopes without live memories into one expandable row") is unchanged and met; the scenario wording predates B, which is on main and removes empty and forgotten-only scopes from `scopes` and per-scope `stats`, so the old wording cannot be satisfied by any UI that lists only what `scopes` returns (D4.2 Policy). The two scenarios (`Picker filters and groups scopes`, `Overview groups scopes by prefix`) now name the empty and forgotten-only scopes as not listed and the two superseded/expired-only scopes as the folded ones, and D4.2 Counts says the same. The fixture keeps the empty and forgotten-only scopes D7 asks for, and both tests assert they are absent.

## DEV-12: Memories controls apply on change; kind and pinned now reach the server
- Ref: D4.7; task 9.1; `web/ui/src/memories.ts` `listParams`
- Planned: D4.7 lists the controls; it does not say when they apply (U2 had an `Apply filters` button).
- Implemented: there is no Apply button. The picker, Order, Kind, State, Pinned and Has near duplicates apply on change; Text contains and Stale for apply on Enter or when they lose focus. Every change restarts paging. In single mode the picker opens with the group of the chosen scope expanded. The table keeps its Pin column (the D4.7 wireframe shows none). `listParams` sent `kind` and `pinned` inside a `filters` object, which the catalog's flattened `list` arguments ignore, so those two filters had no effect since U2; they are now top-level arguments, and the e2e test asserts them in the request. Extra captures `memories-picker-open-*` and `memories-filters-open-*` show the unsearched popover and the open Filters row.
- Why: the D4.7 toolbar has no Apply button; the filter bug was found while rebuilding the toolbar.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. D4.7 names no Apply button and no apply rule; apply-on-change keeps the common case one row, every change restarts paging as the Memories requirement asks, and the draft inputs avoid one request per key. The Kind/Pinned fix is correct: `ListRequest` (`src/ops/read.rs`) has `#[serde(flatten)] filters: Filters`, so `kind` and `pinned` are top-level and the old nested `filters` object was silently ignored; `memory_filters_compose_across_pages` asserts them in the request. The Pin column is existing data, not new UI. D4.7 now states the apply rule.

## DEV-13: Overview links carry Memories criteria in the hash, and Overview opens the detail at `#overview/<id>`
- Ref: design D4.1 ("Routes stay `#<view>` and `#<view>/<id>`"); D4.3 Needs attention and Newest memories; task 9.2; `web/ui/src/main.tsx` `route`
- Planned: the near-duplicate row links to Memories with that filter and `All scopes`; a newest-memory row opens the detail; no route change is named.
- Implemented: the link is `#memories?scope=*&near_duplicates=1`. Memories reads the scope and the near-duplicate flag once (`presetCriteria` in `web/ui/src/memories.ts`), then replaces the URL with `#memories`, so Back returns to Overview and later filter changes are not reset. Any other query key is ignored. Overview opens the shared detail at `#overview/<id>` (side column from 1200 px, drawer below), and Close returns focus to the row's link. The link text is `Show in Memories`, not `Memories`, so it does not share its accessible name with the Memories tab.
- Why: the link must work as a real link (keyboard, new tab), and the detail must open in place.
- Contradicts a requirement or design decision: yes (D4.1 lists only `#<view>` and `#<view>/<id>`; the query form is transient and dropped from the URL on arrival)
- Status: accepted
- Ruling: accepted. D4.3 asks for a link to Memories with the filter and `All scopes`; a real link needs the criteria in the URL, and dropping them on arrival keeps the saved routes to `#<view>` and `#<view>/<id>` (D4.1's intent: Back closes or changes the detail). `#overview/<id>` is the D4.1 `#<view>/<id>` form. Only `scope` and `near_duplicates` are read; the scope is sent as the `list` scope argument, which the server checks against policy. D4.1 now describes the transient form. The link text `Show in Memories` avoids a second accessible name `Memories`.

## DEV-14: Totals line coverage, Overview tests and captures
- Ref: design D4.3 Totals line ("embedded/live with a 4px meter"); task 9.2 Verify; `web/ui/e2e/overview.spec.ts`
- Planned: embedded over live in the totals line; the Overview screenshot gate.
- Implemented: the totals line shows `embedded <embedded>/<embedded + pending + failed>` from `embeddings.status`, the same coverage as the Embeddings and server block. `embeddings.status` counts are not limited to live records (316/317 against 315 live in the rework fixture), so embedded over live could exceed 100%. `overview_reflects_the_running_server` now checks the totals line, every scope row with groups expanded, the state and kind rows, the compact embeddings/server rows and the closed `More server details`; it takes no captures. `overview_groups_scopes_by_prefix` takes the gate captures with `screenshots(..., { height: 'fit' })`, a viewport as tall as the page at each width (1000 to 1242 px, at most 2000), so the whole view is captured. The old `overview-*-{1440,1024}.png` names are replaced by `overview-collapsed-*` and `overview-expanded-*`.
- Why: a coverage ratio needs a denominator from the same read; the 1000 px captures of U5 missed the lower Overview.
- Contradicts a requirement or design decision: yes (D4.3 says embedded/live)
- Status: accepted
- Ruling: accepted. The Overview requirement asks for embedding coverage, not a specific ratio; `embeddings.status` counts records beyond the live ones (316 embedded against 315 live in the fixture), so embedded/live would read over 100 % and mix two reads. The meter is a real `<meter>` with `value` embedded and `max` the same denominator, so it carries the coverage (D6 thin meters). D4.3 now names embedded/(embedded + pending + failed). The `fit` captures stay within the D6 2000 px limit (asserted in `overviewScreenshots`).

## DEV-15: The Score meter replaces the Fused bar
- Ref: design D4.6 Results ("Score in semibold with a 4px meter, then Keyword, Semantic, Fused, Importance, Activation and Pinned as today") and its wireframe; task 10.1; `web/ui/src/Recall.tsx` `Row`, `scoreShare` in `web/ui/src/recall.ts`
- Planned: a 4px meter under Score; the other columns as today (U3 drew a bar under Fused).
- Implemented: each row has one 4px meter, under Score, as in the D4.6 wireframe; the Fused column is a plain number like Importance, Activation and Pinned. The meter is the score over the sum of the four weights from `explain` (the bound of the final score; 1 when no explanation is returned), clamped to 0..1. Numbers are unchanged and still come from the server; `playground_displays_the_actual_explanation` asserts exactly one meter per row, in the Score cell.
- Why: two bars per row would be a decorative repeat of the same relevance signal; the wireframe shows only the Score meter.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The Recall requirement asks for the fused/RRF score, which stays as a number from `explain`; no requirement names a Fused bar, and the D4.6 wireframe draws only the Score meter. The bound is right: `src/retrieval.rs` computes the score as `relevance*w_r + importance*w_i + activation*w_a + pinned*w_p` with each factor in 0..1, so the sum of the weights is its maximum and the meter is a real share, not decoration. In the captures it is a flat 4px two-tone bar (accent share on a `--border` remainder), no gradient or radius. The review removed the now-unused `bar` field of `Contribution` (`web/ui/src/recall.ts`). D4.6 Results now names the one Score meter, its bound and the other columns as plain numbers.

## DEV-16: Recall filter summary wording, apply rule, test helpers and captures
- Ref: design D4.6 Filters ("its summary names the active non-default filters as text, e.g. `Filters: kind fact, since 2026-10-01, limit 20`"); task 10.1 Verify and screenshot gate; `web/ui/e2e/fixture.ts`, `web/ui/e2e/*.spec.ts`
- Planned: D4.6 gives the summary by example only and does not say when the filters apply; the named scenarios in `recall.spec.ts`.
- Implemented: `filterSummary` (`web/ui/src/recall.ts`) names, in form order, `kind <k>`, `pinned`/`not pinned`, `importance <n>+`, `since <t>`, `until <t>`, `topics a, b`, `entities x`, `also <states>`, `no insights` and `limit <n>` (only when not the default 10; an empty limit is the catalog default). Query, scopes and mode are on the common row and are not repeated. Filters apply on Run or Enter, like the rest of the form (no request per change). Enter in the picker's search box does not run recall. A shared `recallForm(page)` helper in `web/ui/e2e/fixture.ts` drives the form (picker choice by exact name, Filters open/close, limit) and replaces the old checkbox/`Run recall` steps in `detail.spec.ts`, `map.spec.ts` and `views.spec.ts`. `views_follow_the_shell_and_hierarchy_rules` now also tabs to the first row link of Overview's Newest memories, Memories and Recall and asserts the 2px ring and underline (the `:focus-visible` carry-over); `playground_displays_the_actual_explanation` asserts that a pointer-returned focus shows neither. `memory_detail_shows_lineage_and_versions` asserted the old behaviour (the link underlined after `Close` was clicked with the pointer); it now asserts no underline then, and underline plus ring after Tab/Shift+Tab. The four gate captures (`recall-{empty,results,filters-open,detail}-*`) are taken in `recall_common_case_is_one_row` on the rework data set; the playground scenario no longer takes `recall-results`.
- Why: the design fixes the summary format by example, not every term; the gate needs the rework data set's groups for a realistic picker label.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The summary terms match the D4.6 example (`Filters: kind fact, limit 20` is asserted) and name only non-default filters, as the Recall form requirement asks; apply-on-Run/Enter is what the requirement says (Enter in the query runs recall). The helper, the extra focus assertions and the moved captures add checks without replacing a named scenario: `recall.spec.ts` keeps one test per scenario of task 10.1. The review fixed one defect in the Enter rule: the form called `preventDefault` for Enter on any element inside the picker popover, which also cancelled Enter on its expand and fold buttons (keyboard users could only use Space); now only the popover's inputs are stopped, and `recall_common_case_is_one_row` asserts that Enter on a checkbox runs nothing and Enter on `Expand fleet:` expands it (this fails on the previous rule). D4.6 now lists the summary terms and states the apply and Enter rules.
