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
- Ruling: resolved by the user's decision (a): keep Embedding Atlas 0.27 and document the Chromium flags; no fallback renderer and no replacement. D5 now states the browser requirement (WebGPU with `shader-f16`; on Linux Chromium `--enable-unsafe-webgpu --enable-features=Vulkan` plus `--use-webgpu-power-preference=force-low-power` or `--enable-dawn-features=vulkan_enable_f16_on_nvidia`). The in-app alert now reads "The map renderer is unavailable: it needs WebGPU with shader-f16 and <reason>; see docs/ui.md." Task 6.1 requires `docs/ui.md` to document the requirement and flags; task 5.1 records that `map.spec.ts` runs headed on Xvfb with the Vulkan launch and the other specs headless. Earlier review facts (U4): Embedding Atlas 0.27.0 `EmbeddingView` has no WebGL path and no option for one (`dist/chunk-CW1KkFbX.js` `WX()` requests the default adapter and requires `shader-f16`; on failure it shows \"WebGPU is unavailable\"). The WebGL 2 fallback (\"WebGPU is unavailable. Falling back to WebGL.\") exists up to 0.23.0 and was removed in 0.24.0; 0.23.0 has no `layers` prop on `EmbeddingView` and no `initializeMethod` UMAP option (D5 uses both). `createUMAP` runs on the CPU (WASM) unless `gpu: true`, which the Map does not set. Probes of the system Chromium 158 on this host (RTX 5080 Laptop + Radeon 880M, Xvfb, own profile): default flags give `navigator.gpu` but no adapter (Vulkan disabled), WebGL 2 hardware; `--enable-unsafe-webgpu` alone gives only the SwiftShader fallback adapter without `shader-f16`; adding `--enable-features=Vulkan` gives the NVIDIA adapter without `shader-f16` as default (the AMD low-power adapter has it, but Atlas does not ask for low power); adding either `--use-webgpu-power-preference=force-low-power` (AMD) or `--enable-dawn-features=vulkan_enable_f16_on_nvidia` (NVIDIA) gives a default adapter with `shader-f16`. With default flags the Map shows the plain unavailable alert.

## DEV-3: Atlas canvas keeps its own white/black background
- Ref: design D6 token table (`--background` "Page and map surround"), D6 Theme
- Planned: map surround from the D6 tokens, Atlas theme following the resolved theme.
- Implemented: `config.colorScheme` and the `theme` object follow the resolved light/dark choice, and the plot sits in a 1px `--border` frame on the `--background` page. Atlas hard-codes the canvas clear colour (`#fff` light, `#000` dark, `chunk-CW1KkFbX.js` `backgroundColor`) and exposes no option for it, so inside the frame the canvas is pure white or black rather than `--surface`. The point colours (palette in `src/map.ts`) and the overlay colours (`--text`, `--bad`) are chosen to read on both. Atlas also draws points with some transparency that `opacity: 1` does not remove, so plotted colours are a little paler than the legend swatches.
- Why: not configurable in the library; replacing it would mean forking the renderer.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved in review. The canvas is now blended over a `--surface` frame (`mix-blend-mode: multiply` in light, `screen` in dark; both are identities on Atlas's white/black clear colour), so the plot surface is the D6 token in both themes and the point colours shift by at most a few levels. The residual paleness comes from Atlas's built-in point alpha (`pointAlpha: .7`), which has no public option; the points still read in both themes and the legend pairs every colour with text.

## DEV-4: UMAP WebAssembly ships inline, not as a separate asset
- Ref: task 5.1 instruction "check ... that the WASM asset is embedded and served by rust-embed with the right MIME type (`application/wasm`)"
- Planned: a `.wasm` file under `dist/assets` served as `application/wasm`.
- Implemented: Vite inlines the UMAP module into the lazily loaded `react-*.js` chunk as a `data:application/wasm;base64,...` URL, so `dist` has no `.wasm` file and `application/wasm` is never served. The e2e test asserts that every `/assets/` response (the renderer chunk, the three Atlas worker scripts, the CSS) is 200 with a script or CSS type, and UMAP runs from it in Chromium. Sizes: `index-*.js` 267 kB (83 kB gzip, loaded by every view), `react-*.js` 5.3 MB (1.6 MB gzip, loaded only by Map), `embedding.worker` 2.5 MB, `clustering.worker` 274 kB, `search.worker` 52 kB, shared chunks 225 kB; `dist` is about 8.6 MB and is embedded in the binary.
- Why: the library's build inlines it.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. No spec requirement or design decision names a separate WASM asset or `application/wasm`; the asset requirement is that bundled assets are served, which the e2e test checks. Avoiding the inline data URL would need a fork of the package build; the cost is the base64 overhead (about a third of the 2.5 MB module) inside a chunk only the Map loads.

## DEV-5: Atlas peer dependencies are installed but unused
- Ref: design D4/D5 ("does not need Mosaic or DuckDB", "no charting stack")
- Planned: only the standalone view.
- Implemented: `embedding-atlas` 0.27.0 declares `@uwdata/mosaic-*`, `vgplot` and `@duckdb/duckdb-wasm` as non-optional peer dependencies, so npm installs them and they appear in `package-lock.json`. Nothing imports `EmbeddingAtlas`; the built chunks contain no DuckDB (checked), and `npmDepsHash` in `flake.nix` was recomputed with `prefetch-npm-deps` (`sha256-WeXRLjeH3u+sDAHs+KDJWX6cKpc/qzorPqHyd6vxWEU=`). The Nix package build was not run.
- Why: npm resolves non-optional peers; `--legacy-peer-deps` would make `npm ci` in `build.rs` and Nix disagree with the lockfile.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. D5 says the view does not need Mosaic or DuckDB, and none of it is bundled (no `duckdb` in `dist/assets`). The cost is install-time only (about 13 MB `@uwdata` and 84 MB `@duckdb` in `node_modules`); dropping them would need `legacy-peer-deps` plus a regenerated lockfile and `npmDepsHash` that cannot be verified here without a Nix build. The renderer stays (DEV-2 decision (a)), so the peers stay as install-time dependencies.

## DEV-6: Browser fixture and screenshot helper changes
- Ref: task 3.1 harness (`tests/ui_browser_fixture.rs`, `web/ui/e2e/fixture.ts`)
- Planned: the existing seed for all specs.
- Implemented: an opt-in `MEMI_UI_FIXTURE_MAP` (Playwright option `mapData`) seeds about 50 more memories in five topics, scopes and kinds, with some invalidated and one superseded, and gives the 22 near-duplicate facts distinct vectors inside the platform topic instead of one stacked point (still cosine above 0.99). The other specs use the unchanged seed. The `screenshots()` overflow check now polls `scrollWidth <= viewport width` instead of `scrollWidth == width`, because headed Chromium shows a classic scrollbar that narrows the client width.
- Why: the base seed puts 22 facts at one point and has too few memories to make the Map readable.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The seed is test-only and opt-in (only `map.spec.ts` uses it); the other specs keep the unchanged seed and pass headless (9 passed). D7 asks for deterministic fixtures, which this keeps. The overflow check still fails on any page wider than the viewport.
