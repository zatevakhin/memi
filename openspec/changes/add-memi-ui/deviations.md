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
