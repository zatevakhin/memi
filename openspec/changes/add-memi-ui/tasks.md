# Tasks

Do not start implementation until the proposal, specs and design have been reviewed.

**Conventions:**
- Each milestone is usable on its own and is reviewed before starting the next (design D7).
- Scenario labels are `<capability> / <scenario title>`, from the delta specs. Each has one primary
  test, named after the scenario in snake_case, in the file listed. Preserve inherited scenarios
  in the named existing tests. Additional unit tests need not duplicate a scenario test.
- Tests use `TestServer` (`tests/support/server.rs`), a temporary `MEMI_HOME`, the deterministic
  fake embedder (`tests/support/fake_embedder.rs`), and ephemeral ports. Never rely on a real memi
  home, server, socket or embedding endpoint. Browser tests get a new browser context per test.
- Integration tests run the shared `target/debug/memi` (`CARGO_BIN_EXE_memi`). Never run a cargo
  command with another feature set (e.g. `--no-default-features`) concurrently in the same target
  directory; give it its own `--target-dir` (the Playwright setup uses `target/e2e`).
- Run Playwright in Chromium locally and in review, not in CI. The screenshot gate in design D6
  is mandatory for each view task: light and dark at both 1440 and 1024 px wide, saved under
  gitignored `web/ui/artifacts/`; check each against the UI contract and anti-pattern list.
- When ticking a task, record the commands run and pass/fail counts under it, plus screenshot
  paths and review results where applicable. Use bounded, noninteractive verification.

# Milestone U1: Server side

Usable with HTTP clients and the existing CLI/MCP interfaces; use a minimal static page only as
needed for asset tests. No throwaway views.

## 1. Listener, runtime configuration and packaging

- [x] 1.1 Add listener enablement, address flags/env/config, lifecycle readiness and shutdown,
  restart option retention, and status/config reporting (D1). Bind port 0 in tests; check the
  configured default port separately from the ephemeral bind to avoid competing for a fixed port.

  Verify: `cargo test --features test-hooks --test ui_listener --test lifecycle`. In
  `tests/ui_listener.rs` cover:
  - memory-server / UI is off by default
  - memory-server / UI binds to loopback by default
  - memory-server / UI host and port follow precedence
  - memory-server / Start and restart keep the web UI available
  - memory-server / Restart can enable or move the UI
  - memory-server / UI bind failure prevents readiness
  - memory-server / Status reports the live UI URL
  - memory-cli / Server UI settings are shown

  Preserve `memory-server / Healthy server` and `memory-server / Endpoint down` in
  `tests/lifecycle.rs`.

  - Passed: `cargo test --features test-hooks --test ui_listener --test lifecycle` (26 passed, 0 failed).

- [x] 1.2 Add the default-on `ui` feature, `rust-embed` assets, the `build.rs` npm fallback, Nix
  `buildNpmPackage` with a real `npmDepsHash` and `dist` copy, and a `setup-node` CI step (D1).
  Add the `web/ui` package with React 19/Vite/TypeScript/vitest, commit its npm lockfile, and
  ignore `dist/` and `artifacts/`. Keep CI at fmt, Clippy and Rust tests; no Playwright step.

  Verify: with no `dist/`, `cargo build` runs `npm ci` and `npm run build`; check that a build
  with prebuilt `dist/` skips both. Check that the Nix package derivation evaluates and its Rust
  source comes from the derivation that includes `dist/`. Run `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, and `cargo test --features test-hooks`. In
  `tests/ui_build.rs` cover:
  - memory-server / Embedded assets need no runtime frontend
  - memory-server / Featureless build rejects UI enablement

  Exercise the first with `cargo test --test ui_build` and the second with
  `cargo test --no-default-features --test ui_build`, with `dist/` absent and neither Node nor npm
  on the build `PATH` for the no-default-features case.

  - Passed: `cargo build -vv` without `dist/` ran `npm ci --no-audit --no-fund` and `npm run build`; `cargo build` with `dist/` and without Node/npm reused the assets.
  - Passed: `prefetch-npm-deps web/ui/package-lock.json` produced the pinned hash; `nix eval --raw .#packages.x86_64-linux.default.{drvPath,src.drvPath,src.buildCommand}` verified the Rust source copies the frontend package's `dist/`. Nix package build not run.
  - Passed: `cargo test --test ui_build` and `cargo test --no-default-features --test ui_build` (3 passed, 0 failed each; the latter without `dist/`, Node or npm).
  - Passed: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo clippy --all-targets --features test-hooks -- -D warnings`.
  - Passed: `cargo test --features test-hooks` (334 passed, 0 failed, 5 ignored).

## 2. Read-only catalog API and map projection

- [x] 2.1 Serve the explicit in-process JSON read allowlist and enforce no-touch and explain at
  the HTTP boundary (D2). Specify and test the existing CLI/protocol `get` no-touch path; advertise
  `no_touch` on `memory_get`. Add the shared `list.text_contains` read argument. Compare counters
  and timestamps after a usage flush, not only immediately after the request.

  Verify: `cargo test --features test-hooks --test ui_api --test records --test mcp`. In
  `tests/ui_api.rs` cover:
  - memory-ui / Embedded page and catalog reads
  - memory-ui / UI refuses mutations
  - memory-ui / UI honors the existing scope policy
  - memory-ui / UI probes leave usage unchanged

  In `tests/records.rs` cover:
  - memory-records / Batch get reports missing IDs
  - memory-records / Single unknown ID is an error
  - memory-records / Literal text narrows the ordered list before paging

  In `tests/mcp.rs` cover:
  - memory-records / No-touch get works across surfaces

  - Passed: `cargo test --features test-hooks --test ui_api --test records --test mcp` (99 passed, 0 failed).

- [x] 2.2 Adapt `events.follow` into SSE and preserve its ordering, cursor behavior, scope policy
  and content-free payload (D3). Close the follow on disconnect and preserve the shutdown reason.

  Verify: `cargo test --features test-hooks --test ui_events --test ui_listener`. In
  `tests/ui_events.rs` cover:
  - memory-ui / SSE sends only change events
  - memory-ui / SSE resumes after the last sequence
  - memory-ui / SSE reports a retention gap

  In `tests/ui_listener.rs` cover:
  - memory-server / Stopping the server closes the UI

  - Passed: `cargo test --features test-hooks --test ui_events --test ui_listener --test events` (30 passed, 0 failed).

- [x] 2.3 Add the `POST /api/map` route of the UI listener (not a catalog operation): scope-filter
  a consistent generation, aggregate chunk vectors, fit PCA, encode compact Float32 matrices, and
  optionally project a query within the existing semantic budget (D5).

  Verify: `cargo test --features test-hooks --test ui_map --test mcp --test protocol`. Assert that
  the semantic call uses the configured query template, and that `parity_check` in `tests/mcp.rs`
  and `catalog_protocol_and_cli_parity` in `tests/protocol.rs` pass unchanged (the catalog gains
  no operation). In `tests/ui_map.rs` cover:
  - memory-ui / Projection is deterministic and policy filtered
  - memory-ui / Projection follows changed embeddings
  - memory-ui / Empty or degenerate projection is finite
  - memory-ui / Query projection shares the displayed basis
  - memory-ui / Query projection respects the semantic budget

  - Passed: `cargo test --features test-hooks --test ui_map --test mcp --test protocol` (59 passed, 0 failed), including the unchanged MCP and protocol parity tests.

# Milestone U2: Shell, Overview and Memories

Ship an actual browser app for browsing status and records, without links to unimplemented views.

## 3. Shell, theme and browsing

- [x] 3.1 Build the app shell, D6 tokens, first-paint theme resolution and switch, and Overview.
  Add the local Chromium harness: a Rust fixture in `tests/ui_browser_fixture.rs` using
  `TestServer` and the fake embedder, launched by Playwright in `web/ui`. Keep this target out
  of normal tests unless explicitly invoked for the browser fixture. In `web/ui/src/theme.test.ts`
  use vitest to check preference validation and precedence, including invalid saved data.

  Verify: `npm --prefix web/ui run test` and
  `npm --prefix web/ui run test:e2e -- overview.spec.ts`. In
  `web/ui/e2e/overview.spec.ts` cover:
  - memory-ui / Auto follows the browser scheme
  - memory-ui / Saved choice wins before first paint
  - memory-ui / Overview reflects the running server

  Save the shell and Overview Playwright Chromium screenshots to `web/ui/artifacts/`, light and
  dark at 1440 and 1024 px wide. Check D6 and its anti-pattern list before ticking.

  - Passed: `timeout 150s nix develop -c npm --prefix web/ui run test </dev/null` (6 theme tests passed, 0 failed).
  - Passed: `timeout 150s nix develop -c npm --prefix web/ui run test:e2e -- overview.spec.ts memories.spec.ts --reporter=line </dev/null` (3 Overview tests passed, 0 failed). Playwright launched the NixOS-provided Chromium at `/run/current-system/sw/bin/chromium` via `launchOptions.executablePath` (the `command -v chromium` fallback; override with `MEMI_UI_CHROMIUM`).
  - Reviewed against D6 in both themes and widths; contrast assertions passed and no anti-patterns found:
    `web/ui/artifacts/overview-light-1440.png`, `web/ui/artifacts/overview-dark-1440.png`,
    `web/ui/artifacts/overview-light-1024.png`, `web/ui/artifacts/overview-dark-1024.png`.
  - Review fixes: Store counts are three compact tables (by state with total, by kind, other counts)
    in catalog order without the redundant insights column; store size is shown in binary units with
    the raw byte count in its title. Re-ran `npm --prefix web/ui run test` (21 passed, 0 failed) and
    `npm --prefix web/ui run test:e2e -- overview.spec.ts memories.spec.ts --reporter=line`
    (5 passed, 0 failed) and re-shot and reviewed all four Overview captures.

- [x] 3.2 Build the Memories table, filters and cursor navigation, plus the shared detail panel.
  In `web/ui/src/memories.test.ts` use vitest to check cursor reset and construction of filter
  parameters without losing opaque scopes.

  Verify: `npm --prefix web/ui run test` and
  `npm --prefix web/ui run test:e2e -- memories.spec.ts`. In
  `web/ui/e2e/memories.spec.ts` cover:
  - memory-ui / Memory filters compose across pages
  - memory-ui / Memory detail shows lineage and versions

  Save the Memories table and open detail Playwright Chromium screenshots to `web/ui/artifacts/`,
  light and dark at 1440 and 1024 px wide. Check D6 and its anti-pattern list before ticking.

  - Passed: `timeout 150s nix develop -c npm --prefix web/ui run test </dev/null` (16 passed, 0 failed, including 10 Memories tests).
  - Passed: `timeout 150s nix develop -c npm --prefix web/ui run test:e2e -- overview.spec.ts memories.spec.ts --reporter=line </dev/null` (2 Memories tests passed, 0 failed; same Chromium as 3.1).
  - Reviewed against D6 in both themes and widths; contrast assertions passed and no anti-patterns found:
    `web/ui/artifacts/memories-detail-light-1440.png`, `web/ui/artifacts/memories-detail-dark-1440.png`,
    `web/ui/artifacts/memories-detail-light-1024.png`, `web/ui/artifacts/memories-detail-dark-1024.png`.
  - Review fixes: filter labels never wrap and form two aligned rows at 1024 px; controls share
    one height; the stale filter shows an `e.g. 30d` hint; summaries are underlined only on
    hover/focus and a click anywhere on a row opens its detail; detail labels and timestamps fit at
    1024 px. Same commands and counts as 3.1; re-shot and reviewed all four Memories captures.
  - Passed inside `nix develop -c`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
    `cargo clippy --all-targets --features test-hooks -- -D warnings`, `cargo test --features test-hooks`
    (357 passed, 0 failed, 5 ignored), `cargo test --no-default-features --test ui_build` (3 passed, 0 failed),
    and `openspec validate add-memi-ui --strict`.

# Milestone U3: Recall playground and Activity

Ship recall inspection and the live change-feed view using the same shell and detail panel.

## 4. Recall playground and Activity

- [x] 4.1 Add recall controls and explained ranking, including absent signals, fallbacks and errors.
  Keep the latest submitted result IDs and query in app memory for Map. In
  `web/ui/src/recall.test.ts` use vitest to check that null ranks, zeroes and degraded reasons
  render distinctly, and that stale results are not kept for the overlay.

  Verify: `npm --prefix web/ui run test` and
  `npm --prefix web/ui run test:e2e -- recall.spec.ts`. In `web/ui/e2e/recall.spec.ts` cover:
  - memory-ui / Playground displays the actual explanation
  - memory-ui / Playground shows degraded semantic signals

  Save the Recall Playwright Chromium screenshots (including degradation) to `web/ui/artifacts/`,
  light and dark at 1440 and 1024 px wide. Check D6 and its anti-pattern list before ticking.

  - Passed: `timeout 150s nix develop -c npm --prefix web/ui run test </dev/null` (37 passed, 0 failed; 9 in `recall.test.ts`).
  - Passed: `timeout 900s nix develop -c npm --prefix web/ui run test:e2e -- recall.spec.ts --reporter=line </dev/null` (3 passed, 0 failed: the two named scenarios plus `playground_discards_stale_results_on_a_slow_endpoint`). Degraded cases use fixture commands `embedder down|slow` (`tests/ui_browser_fixture.rs`, `web/ui/e2e/fixture.ts` `control`).
  - Reviewed against D6 in both themes and widths (an open detail stacks under the table below 1280 px, since ten columns do not fit beside it); no anti-patterns found:
    `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-results-light-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-results-dark-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-results-light-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-results-dark-1024.png`,
    `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-degraded-light-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-degraded-dark-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-degraded-light-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/recall-degraded-dark-1024.png`.
  - Passed inside `nix develop -c`: all e2e specs (9 passed, 0 failed), `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (also with `--features test-hooks`), `cargo test --features test-hooks --no-fail-fast` (no failures), `cargo test --no-default-features --test ui_build` (3 passed), `openspec validate add-memi-ui --strict`.
  - Review fixes (U3 review): the result table is as wide as its content (no stretched summary
    column); only Fused keeps a 4px bar, the constant contribution columns are plain numbers; a
    degraded rank is plain text under the striped notice instead of a stripe per cell; scope and
    state checkboxes top-align at 1024 px; at 1280 px and up the detail beside the table is 408 px so
    summaries stay on one line. Detail near duplicates and lineage links show the related summaries
    (one no-touch batch `get`), with the ID as the link target and title, similarity first.
  - Flaky startup root cause: `CARGO_BIN_EXE_memi` is the shared `target/debug/memi`; a concurrent
    cargo command with other features (here `cargo test --no-default-features`) replaced it mid-run,
    so every `--ui` server exited with `UI enablement requires the Cargo feature ui`. Reproduced
    exactly; fixed by building the Playwright fixture in `target/e2e`, the conventions note above,
    and a diagnostic hint in `TestServer::start`. Passed: 10 consecutive
    `cargo test --features test-hooks --test ui_api` (6 passed each) and 3 full
    `cargo test --features test-hooks --no-fail-fast` runs (357 passed, 0 failed, 5 ignored each),
    the first with `--no-default-features --target-dir target/no-default-features` and the e2e
    fixture build running concurrently.
  - Re-ran `npm --prefix web/ui run test` (38 passed, 0 failed) and all e2e specs (9 passed, 0
    failed); re-shot and reviewed all eight Recall captures against D6.

- [x] 4.2 Connect Activity to SSE, keep the 200-event window and wire detail links (D3). In
  `web/ui/src/activity.test.ts` use vitest to check pruning, deduplication, cursor updates and
  retention-gap state.

  Verify: `npm --prefix web/ui run test` and
  `npm --prefix web/ui run test:e2e -- activity.spec.ts`. In `web/ui/e2e/activity.spec.ts` cover:
  - memory-ui / Activity shows the latest live changes

  Save the Activity Playwright Chromium screenshots to `web/ui/artifacts/`, light and dark at
  1440 and 1024 px wide. Check D6 and its anti-pattern list before ticking.

  - Passed: `timeout 150s nix develop -c npm --prefix web/ui run test </dev/null` (37 passed, 0 failed; 7 in `activity.test.ts`).
  - Passed: `timeout 900s nix develop -c npm --prefix web/ui run test:e2e -- activity.spec.ts --reporter=line </dev/null` (1 passed, 0 failed). The test cuts the event stream through a local relay, so EventSource reconnects with `Last-Event-ID`.
  - Reviewed against D6 in both themes and widths (open detail panel stacks under the log below 1280 px); no anti-patterns found:
    `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/activity-light-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/activity-dark-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/activity-light-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248c5-6818-7167-b9ed-efb19b7e459a/web/ui/artifacts/activity-dark-1024.png`.
  - Review fixes (U3 review): the log is as wide as its content; a row about one memory opens it
    from anywhere on the row; a stream the browser stops retrying (non-200 answer) reads
    `Stream ended: connection refused` instead of reconnecting forever (new vitest case, 8 in
    `activity.test.ts`). Same commands and counts as 4.1; re-shot and reviewed all four captures.

# Milestone U4: Map

Ship the interactive embedding view, including the overlay from the same app's playground.

## 5. PCA and UMAP map

- [x] 5.1 Integrate Embedding Atlas `EmbeddingView`, decoding the PCA response, running UMAP
  locally and colouring by scope/kind/state. Add memory detail selection and playground layers,
  including the PCA-only query point, with resolved theme and plain empty/unavailable states.
  In `web/ui/src/map.test.ts` use vitest to check matrix decoding and row alignment, grouping and
  overlay derivation including the absence of a UMAP query point.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- map.spec.ts`.
  Exercise the real renderer and WASM in Chromium. In `web/ui/e2e/map.spec.ts` cover:
  - memory-ui / Map changes projection and color grouping
  - memory-ui / Map overlays the latest playground results
  - memory-ui / Map handles unavailable data

  Save PCA and UMAP Playwright Chromium screenshots with overlays to `web/ui/artifacts/`, each
  light and dark at 1440 and 1024 px wide. Check D6 and its anti-pattern list before ticking.

  - Passed: `timeout 120 nix develop -c npm --prefix web/ui run test </dev/null` (52 passed, 0 failed; 14 in `map.test.ts`).
  - Passed: all 12 e2e specs headed on Xvfb with the NVIDIA Vulkan WebGPU launch of DEV-2 (`nix shell nixpkgs#xvfb-run -c xvfb-run -a -s '-screen 0 1600x1200x24' env MEMI_UI_HEADED=1 MEMI_UI_VULKAN_ICD=/run/opengl-driver/share/vulkan/icd.d/nvidia_icd.json npm --prefix web/ui run test:e2e -- --reporter=line`), 12 passed, 0 failed, including the three Map scenarios on the real Embedding Atlas renderer and UMAP WASM. The non-Map specs also pass in the default headless launch (9 passed, 0 failed); the Map specs fail there with a message naming the WebGPU requirement (DEV-2).
  - Reviewed against D6 in both themes at both widths (PCA and UMAP with the playground overlay and PCA query point, PCA with an open detail panel); no anti-patterns found; deviations DEV-3 (Atlas hard-codes a white/black canvas) recorded. Detail stacks under the map below 1280 px as for Recall and Activity. Captures: `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-detail-dark-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-detail-dark-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-detail-light-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-detail-light-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-overlay-dark-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-overlay-dark-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-overlay-light-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-pca-overlay-light-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-umap-overlay-dark-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-umap-overlay-dark-1440.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-umap-overlay-light-1024.png`, `/home/ivan/.qmt/worktrees/830ba76eb87a5205/01a248e4-9894-7719-a22f-5036f95ccad7/web/ui/artifacts/map-umap-overlay-light-1440.png`.
  - Passed inside `nix develop -c`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (also with `--features test-hooks`), `cargo test --features test-hooks --no-fail-fast` (357 passed, 0 failed), `cargo test --no-default-features --target-dir target/no-default-features --test ui_build` (3 passed), `openspec validate add-memi-ui --strict`.
  - Review (U4): the view now starts fitted to the data extent (`fitViewport`, outliers trimmed above 200 points, query marker kept in view); the plot shows `--surface` (DEV-3); a pointer-opened detail heading takes focus without a keyboard ring, a keyboard-opened one keeps it. Re-run: `npm --prefix web/ui run test` 55 passed, 0 failed (17 in `map.test.ts`); all 12 e2e specs headed with the DEV-2 launch, 12 passed; the 9 non-Map specs headless, 9 passed; `cargo test --features test-hooks --no-fail-fast` 357 passed; fmt, clippy (both feature sets), `ui_build` (3 passed) and `openspec validate --strict` clean. Screenshots re-shot at the same paths.
  - E2E launch (DEV-2, user decision (a)): `map.spec.ts` runs headed on Xvfb with the Vulkan WebGPU launch from `web/ui/playwright.config.ts` (`MEMI_UI_HEADED=1`, `MEMI_UI_VULKAN_ICD`); the non-Map specs run in the default headless launch.
  - Re-run after the DEV-2 decision: `npm --prefix web/ui run test` 55 passed, 0 failed; `map.spec.ts` headed with the Vulkan launch 3 passed; the 9 non-Map specs headless 9 passed; `cargo test --features test-hooks --no-fail-fast` 357 passed, 0 failed; fmt, clippy (both feature sets), `ui_build` (3 passed) and `openspec validate add-memi-ui --strict` clean.
  - `embedding-atlas` 0.27.0 added; `npmDepsHash` recomputed with `prefetch-npm-deps` (Nix build not run); Map code, renderer and UMAP load lazily, so other views keep a 267 kB script (DEV-4, DEV-5).

- [x] 5.2 Replace the Map renderer. Draw the scatter on our own Canvas 2D canvas (WebGL2 only if
  2D cannot draw 50k points in about 30 ms) instead of Embedding Atlas's WebGPU `EmbeddingView`,
  keeping Atlas only for its UMAP WASM. Keep PCA/UMAP, colouring, legend, playground and query
  layers, fit and keep-view, drag/wheel, click-to-detail, hover tooltip and the focus ring. Remove
  the WebGPU detection, the headed/Xvfb/Vulkan e2e launch and the DEV-3 blending workaround.

  Verify: `npm --prefix web/ui run test`, `npm --prefix web/ui run test:e2e` (all specs headless)
  and `openspec validate add-memi-ui --strict`. Check D6 on the Map screenshots.

  - Renderer: Canvas 2D. 50,000 points at 1000 x 700 take a median of 15.4 ms (p90 17.9 ms) per frame at devicePixelRatio 1 and 15.8 ms (p90 17.0 ms) at 2, in Chromium 158 headless; under the 30 ms bound, so no WebGL2.
  - Size: `dist` 8,655,037 -> 2,780,434 bytes; embedded gzip 2,510,762 -> 740,777 bytes. No `embedding.worker`, `clustering.worker` or `search.worker`.

# Docs

## 6. User guide and verified examples

- [x] 6.1 Add `docs/ui.md` and a README section. Include foreground/detached startup, effective
  settings and URL inspection, restart, flag/env/config precedence, loopback default and what a
  non-loopback bind exposes, no-touch behavior, the theme, views, embedding limitations and the
  Node-free build. Document the local vitest and Chromium review commands and artifact location.
  Use the same interfaces as D1-D7; no undocumented requisite service. The Map works in
  any current browser: no WebGPU or browser flag is needed (task 5.2).

  Verify: `cargo test --features test-hooks --test docs documented_ui_examples_work` and
  check README navigation. In `tests/docs.rs` run the documented commands without using the
  reader's live home and verify the actual listening URL:
  - memory-ui / Documented UI examples work

  - Passed: `cargo test --features test-hooks --test docs` (9 passed, 0 failed), including `documented_ui_examples_work` (runs `memi serve --ui` and the detached start/status/config show/restart commands of `docs/ui.md` in temporary homes with `MEMI_UI_PORT=0` instead of 3041, then probes the `ui.url` from `memi server status` for `200 OK` text/html) and `readme_links_resolve`. `cargo test --no-default-features --target-dir target/no-default-features --test docs` (8 passed; the UI test is feature-gated).
  - Passed: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (also with `--features test-hooks`), `cargo test --features test-hooks --no-fail-fast` (359 passed, 0 failed, 5 ignored), `openspec validate add-memi-ui --strict`.
  - `docs/ui.md` is 1071 words. The npm/Playwright commands in it are documented from `package.json` and `playwright.config.ts` and were not re-run here.
  - Review: corrected restart-to-disable, the theme storage, the status exposure and the Playwright flag statements. Re-ran `cargo test --features test-hooks --test docs` (9 passed), `npm --prefix web/ui run test` (55 passed) and the documented headless `test:e2e` for overview/memories/recall/activity (9 passed). `map.spec.ts` (headed, GPU) was not re-run.

# Build

## 7. Embedded UI build

- [x] 7.1 Build the UI in `build.rs` (D1): stage into `$OUT_DIR`, embed from `MEMI_UI_EMBED_DIR`,
  gzip compressible assets, serve them with `Content-Encoding` negotiation and ETag
  revalidation, accept `MEMI_UI_DIST`, and set it in the Nix derivation.

  Verify: `cargo test --features test-hooks --test ui_build --test ui_build_support`, then
  `cargo test --no-default-features --target-dir target/no-default-features --test ui_build`.
  Staging, prebuilt, watched-input, `npm ci` decision and gzip tests are unit tests in
  `build_support/ui.rs`. Check "Changed UI sources are rebuilt" by changing a visible string in
  `web/ui/src`, running `cargo build`, inspecting the embedded assets, reverting and rebuilding.
  In `tests/ui_build.rs` cover:
  - memory-server / Assets are served compressed (test `assets_are_served_compressed`)
  - memory-server / Prebuilt UI directory is embedded (`build_support`: `prebuilt_ui_directory_is_embedded`; also `prebuilt_directory_without_index_fails_and_cleans_up`)
  - memory-server / Changed UI sources are rebuilt (`build_support`: `changed_ui_sources_are_rebuilt`, plus the manual check; also `watched_inputs_are_sources_only`, `npm_ci_runs_only_when_the_lock_file_changed`)

  - Passed inside `nix develop -c`: `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings` (also with `--features test-hooks`); `cargo test --features test-hooks --no-fail-fast` (365 passed, 0 failed, 5 ignored), including `ui_build` (4 passed) and `ui_build_support` (5 passed); `cargo test --no-default-features --target-dir target/no-default-features --test ui_build` (3 passed; no Node, flate2 or UI assets built); `openspec validate add-memi-ui --strict`; headless `npm --prefix web/ui run test:e2e -- overview.spec.ts memories.spec.ts recall.spec.ts activity.spec.ts` (9 passed, with no separate `npm run build`).
  - Passed (manual, Changed UI sources are rebuilt): changing the Overview nav label in `web/ui/src/main.tsx` and running `cargo build` re-ran npm and the embedded `index-*.js.gz` contained the new label; after reverting and rebuilding it did not.
  - Embedded size: 8,655,037 bytes of assets, 2,510,762 bytes after gzip (11 files, all compressed).
  - `nix eval .#packages.x86_64-linux.default.drvPath` evaluates and `.MEMI_UI_DIST` is the frontend package's `dist` directory; the Nix package build was not run.
  - Review: added `changed_ui_sources_are_rebuilt` (the real `web/ui` inputs are watched, no npm output is) and renamed the prebuilt test to `prebuilt_ui_directory_is_embedded`; npm's stdout now goes to stderr so it cannot inject Cargo directives. A second `cargo build` reports `Fresh memi`, touching `web/ui/src/main.tsx` makes it `Dirty`, and every emitted `rerun-if-changed` path exists. Re-ran fmt, clippy (with and without `test-hooks`), `--test ui_build --test ui_build_support --test ui_api` (4, 6, 6 passed), the `--no-default-features` `ui_build` (3 passed), `cargo test --features test-hooks --no-fail-fast` (366 passed, 0 failed, 5 ignored) and `openspec validate add-memi-ui --strict`.

# Rework after first use (U5 to U8)

Amends the views per design D4.1 to D4.7 and the D6 hierarchy rules. Start only after the
change `update-scope-queries-and-output` parts A (scope patterns) and B (forgotten-only scopes
hidden, forgotten excluded from totals) have landed; tasks marked **[A]**/**[B]** rely on them.
Each milestone is reviewed before the next. No server operation, route, field or setting is added.

**Screenshot gate (every task below):** Playwright Chromium captures of each affected view,
light and dark, at 1440 and 1024 px wide, viewport or clipped captures of at most 2000 px per
side, in gitignored `web/ui/artifacts/`, checked against D6 (tokens, hierarchy, anti-pattern
list) and the D4 wireframes before ticking. Each scenario listed has one test named after it in
snake_case in the file given.

# Milestone U5: Shell, style and shared detail view

## 8. Detail view and style

- [x] 8.1 Extend `tests/ui_browser_fixture.rs` with a rework data set (opt-in like
  `MEMI_UI_FIXTURE_MAP`): at least 20 scopes with `fleet:` and `project:` groups and bare
  scopes, an empty scope, two forgotten-only scopes superseded into `fleet:*`, supersede chains,
  insights with `derived_from`, `split_from` and one other custom relation, near-duplicate pairs,
  a failed embedding, pinned and used records, versions, a few far outlier points for the Map fit,
  and metadata with an original note path and a nested value. Apply the D6 hierarchy rules and the D4.1 shell (no repeated view title,
  toolbar row) to the existing views.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- overview.spec.ts
  memories.spec.ts recall.spec.ts activity.spec.ts map.spec.ts views.spec.ts --reporter=line`: the
  existing scenarios still pass. Screenshot gate for all five views
  (`views_follow_the_shell_and_hierarchy_rules` in `views.spec.ts`, DEV-9).

  Done: `seed_rework` (`MEMI_UI_FIXTURE_REWORK`, Playwright option `reworkData`) imports 304
  memories in 23 scopes (19 listed: 2 forgotten-only and 2 empty scopes hidden by [B]), then adds
  two versions, three outliers and one failed embedding. Views: one header row (sticky), no view
  title, a toolbar row per view with a one-line summary, definition rows without boxes, muted
  zeros, 2-line clamps, one uppercase label level (DEV-9 for the extra spec and viewport
  captures). Verified: `npm --prefix web/ui run test` 69 passed; `npm --prefix web/ui run test:e2e`
  17 passed headless (all specs, including `views.spec.ts`); `cargo fmt --check`, `cargo clippy
  --all-targets -- -D warnings` with and without `--features test-hooks` clean. Captures:
  `web/ui/artifacts/view-{overview,memories,recall,map,activity}-{light,dark}-{1440,1024}.png`.

- [x] 8.2 Rebuild `web/ui/src/MemoryDetail.tsx` as the shared detail view of D4.5: header line,
  non-derived summary, text, source and metadata as stored, relation groups (reserved relations
  first, custom ones such as `split_from` by stored name), near-duplicates, linked and
  near-duplicate items read in one no-touch `get` batch with a missing item shown as its ID,
  closed History/Usage/Embedding; side column at 1200 px and wider, overlay drawer below; focus,
  Escape and Back. Use it unchanged from Memories, Recall, Map, Activity and Overview. In
  `web/ui/src/detail.test.ts` use vitest for relation grouping and direction labels, the
  defaulted-summary rule and metadata value rendering (strings, numbers, nested JSON, key order).

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- detail.spec.ts
  memories.spec.ts --reporter=line`. In `web/ui/e2e/detail.spec.ts` cover:
  - memory-ui / Detail puts the record essentials first (`detail_puts_the_record_essentials_first`)
  - memory-ui / Detail navigates lineage and near-duplicates (`detail_navigates_lineage_and_near_duplicates`)
  - memory-ui / Detail stays visible at both widths (`detail_stays_visible_at_both_widths`)
  and keep `web/ui/e2e/memories.spec.ts`:
  - memory-ui / Memory detail shows lineage and versions (`memory_detail_shows_lineage_and_versions`)

  Screenshot gate: the detail open from Memories, Recall and Map, including a record with lineage,
  near-duplicates and metadata (`detail_screenshots_from_memories_recall_and_map`, DEV-9).

  Done: `web/ui/src/MemoryDetail.tsx` with the pure rules in `web/ui/src/detail.ts`; one item read
  (DEV-7), defaulted summary by comparison (DEV-8). Verified: `npm --prefix web/ui run test` 69
  passed (8 in `detail.test.ts`); `npm --prefix web/ui run test:e2e` 17 passed (the three
  scenarios above, `memory_detail_shows_lineage_and_versions`, and the capture test of DEV-9);
  `cargo test --features test-hooks` 357 passed, 5 ignored, 1 failed: `ui_api`
  `embedded_page_and_catalog_reads` raced an embedding finishing between its two `stats` reads
  (unchanged test; `--test ui_api` passed 3 of 3 reruns); `openspec validate add-memi-ui
  --strict` valid.
  Review (U5): the `ui_api` race is fixed (the test waits for the record to be embedded before
  the two `stats` reads; `--test ui_api` 10 of 10). The drawer keeps Tab inside it below 1200px
  and has an 8px page-background gutter before its 1px rule; `detail_stays_visible_at_both_widths`
  now also checks focus on open, Tab staying in the drawer and Back. The selected-row stripe is a
  pseudo-element instead of an inset shadow; Recall's scope checkboxes are a regular grid.
  Re-verified: vitest 69 passed; e2e 17 passed headless; fmt and clippy (with and without
  `test-hooks`) clean; `cargo test --features test-hooks` 396 passed, 5 ignored, 0 failed;
  `ui_build` 3 passed; `ui_build_support` 6 passed; `openspec validate add-memi-ui --strict` valid. Captures: `web/ui/artifacts/detail-{memories-essentials,memories-history,recall,map}-{light,dark}-{1440,1024}.png`.

# Milestone U6: Scope picker, Overview and Memories

## 9. Scopes at scale

- [x] 9.1 Add the shared scope picker of D4.2 **[A] [B]**: prefix grouping, live counts, folded
  zero-live scopes, search, group selection as `<prefix>:*`, all as `*`, single and multi mode,
  popover keyboard handling. Use it in Memories (single mode) with the scope column for patterns,
  2-line summaries and the collapsed Filters section of D4.7. In `web/ui/src/scopes.test.ts` use
  vitest for grouping, folding, search, and selection-to-pattern conversion including unchecking a
  member of a selected group; extend `web/ui/src/memories.test.ts` for pattern scopes and cursor
  reset.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- scopes.spec.ts
  memories.spec.ts --reporter=line`. In `web/ui/e2e/scopes.spec.ts` cover:
  - memory-ui / Picker filters and groups scopes (`picker_filters_and_groups_scopes`)
  and in `web/ui/e2e/memories.spec.ts`:
  - memory-ui / Memory filters compose across pages (`memory_filters_compose_across_pages`, extended with a group pattern)

  Screenshot gate: Memories with the picker closed and open (searching), and with a pattern
  selection.

  Done: `web/ui/src/scopes.ts` (grouping, folding, search, single values and the multi-mode
  selection model with `selectionPatterns`) and `web/ui/src/ScopePicker.tsx` (single and multi
  mode; search focused on open; Escape, outside click and choice close it and return focus to the
  button; arrow keys move through the rows). Memories: picker, Text contains and Order in one row,
  the Filters disclosure with its summary (DEV-10), Scope column for `p:*` and `*`, 2-line clamps.
  Fixture: two listed zero-live scopes (DEV-11). Kind/pinned request fix and apply-on-change
  (DEV-12). Verified inside `nix develop -c`: `npm --prefix web/ui run test` 83 passed (9 in
  `scopes.test.ts`, 15 in `memories.test.ts`); `npm --prefix web/ui run test:e2e -- scopes.spec.ts
  memories.spec.ts views.spec.ts --reporter=line` 4 passed (`picker_filters_and_groups_scopes`,
  extended `memory_filters_compose_across_pages` with `work:*`, `memory_detail_shows_lineage_and_versions`,
  `views_follow_the_shell_and_hierarchy_rules`); `cargo fmt --check` and `cargo clippy --all-targets
  --features test-hooks -- -D warnings` clean. Captures, reviewed against D6:
  `web/ui/artifacts/memories-{picker-closed,picker-search,pattern}-{light,dark}-{1440,1024}.png`,
  plus `memories-picker-open-*` and `memories-filters-open-*`.

- [x] 9.2 Rebuild Overview per D4.3 **[A] [B]**: totals line, Needs attention (with the bounded
  `list` near-duplicate read and its link), Scopes by group with folded zero-live scopes, one-row
  state and kind totals, newest memories, compact embeddings/server block with `More server
  details`. In `web/ui/src/overview.test.ts` use vitest for group sums and the `50+` rule.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- overview.spec.ts
  --reporter=line`. In `web/ui/e2e/overview.spec.ts` cover:
  - memory-ui / Overview reflects the running server (`overview_reflects_the_running_server`)
  - memory-ui / Overview shows what needs attention (`overview_shows_what_needs_attention`)
  - memory-ui / Overview groups scopes by prefix (`overview_groups_scopes_by_prefix`)

  Screenshot gate: Overview with groups collapsed and one expanded.

  Done: `web/ui/src/Overview.tsx` with the pure rules in `web/ui/src/overview.ts`: totals line in
  the toolbar row (coverage from `embeddings.status`, DEV-14), Needs attention with exactly three
  rows (the bounded `list` `{scope: '*', has_near_duplicates: true, limit: 50}`, `50+` on a cursor,
  `Show in Memories` to `#memories?scope=*&near_duplicates=1`, DEV-13), the 8 newest live memories
  opening the shared detail at `#overview/<id>` plus `Live changes`, the scope table by group
  (collapsed, expandable, zero-live scopes folded as in the picker), one States and one Kinds row,
  and the compact embeddings/server rows with `More server details` closed. Verified inside
  `nix develop -c`: `npm --prefix web/ui run test` 86 passed (3 in `overview.test.ts`);
  `npm --prefix web/ui run test:e2e -- overview.spec.ts --reporter=line` 5 passed (the three
  scenarios above plus the two theme scenarios); all e2e specs headless 20 passed; `cargo fmt
  --check`, `cargo clippy --all-targets -- -D warnings` and with `--features test-hooks` clean;
  `cargo test --features test-hooks --no-fail-fast` 396 passed, 0 failed, 5 ignored; `openspec
  validate add-memi-ui --strict` valid. Captures (viewport as tall as the page, 1000 to 1242 px),
  reviewed against D6: `web/ui/artifacts/overview-{collapsed,expanded}-{light,dark}-{1440,1024}.png`.

# Milestone U7: Recall form

## 10. Recall

- [x] 10.1 Rework the Recall form and results per D4.6 **[A]**: one common row with the picker
  (multi mode), Enter to run, the collapsed Filters section with its active-filter summary, and
  scope and kind under each result summary. Extend `web/ui/src/recall.test.ts` for the filter
  summary text and the scope/pattern request parameters.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- recall.spec.ts
  --reporter=line`. In `web/ui/e2e/recall.spec.ts` cover:
  - memory-ui / Recall common case is one row (`recall_common_case_is_one_row`)
  - memory-ui / Group selection sends a pattern (`group_selection_sends_a_pattern`)
  - memory-ui / Playground displays the actual explanation (`playground_displays_the_actual_explanation`)

  Screenshot gate: Recall empty, with results, with Filters open, and with the detail open.

  Done: `web/ui/src/Recall.tsx` `Controls`: Query (accessible name, placeholder), the shared
  `ScopePicker` in multi mode (`Scopes`, `Default scopes` when nothing is selected), Mode and `Run`
  on one row of 30px controls (the query shrinks first, the picker keeps 200px); Enter in the query
  runs recall, Enter in the picker search does not. A closed `<details>` `Filters` below the row
  holds Limit, Kind, Pinned, Minimum importance, Created since/until, Topics, Entities, Also search
  states and Exclude insights in a 4-column grid; its summary names the active non-default filters
  (`filterSummary`, DEV-16). `Form.scopes` is a `Selection`; `recallParams` sends
  `selectionPatterns` and omits `scopes` when empty. Each result shows scope and kind in muted text
  under its 2-line summary; Score has the row's one 4px meter (DEV-15); the explanation breakdown and
  degraded-signal display are unchanged; `latestRecall()` keeps `{query, mode, ids, degraded}`.
  With Filters closed the first result row starts about 112px below the header row at 1440 and
  1024 (from the captures; asserted at most 140px, also with a filter set). Carry-over: the
  table summary links use `:focus-visible` instead of `:focus` (`web/ui/index.css`), so a pointer
  click no longer leaves an underline; keyboard focus still shows the 2px ring and underline on
  Overview (Newest memories), Memories and Recall (asserted in `views_follow_the_shell_and_hierarchy_rules`,
  `playground_displays_the_actual_explanation` and the updated `memory_detail_shows_lineage_and_versions`;
  the Recall assertion fails against the old rule). Verified inside `nix develop -c`:
  `npm --prefix web/ui run test` 90 passed (13 in `recall.test.ts`); `npm --prefix web/ui run test:e2e
  -- recall.spec.ts --reporter=line` 5 passed (the three scenarios above plus the degraded and stale
  scenarios); all e2e specs headless 22 passed, including the Map overlay; `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings` and with `--features test-hooks` clean; `cargo test
  --no-default-features --test ui_build` 3 passed; `cargo test --features test-hooks --test
  ui_build_support` 6 passed; `cargo test --features test-hooks --no-fail-fast` 396 passed, 0 failed,
  5 ignored; `openspec validate add-memi-ui --strict` valid. Captures (1000px viewport), reviewed
  against D6: `web/ui/artifacts/recall-{empty,results,filters-open,detail}-{light,dark}-{1440,1024}.png`,
  plus `recall-degraded-*`. Review fix: the picker Enter guard now stops only the popover's inputs,
  so Enter still works on its expand and fold buttons (asserted in `recall_common_case_is_one_row`);
  the unused `Contribution.bar` is removed (DEV-15).

# Milestone U8: Map

## 11. Map settings, colours and space

- [x] 11.1 Persist projection and colour-by in `localStorage` (`memi.map.projection`,
  `memi.map.color`) and restore them before the first draw; add the Scope group grouping; cap
  colours at 8 (beyond 8 groups the 7 largest get the non-grey colours, the rest one `Other` in
  `--muted`); the legend of D4.4 with expandable `Other` and no silent clipping; the canvas filling
  the remaining height; the percentile fit with one `Fit all` toggle. Extend
  `web/ui/src/map.test.ts` for setting validation, colour assignment and stability (no grey for a
  named group), legend sums, and the percentile fit; assert the `Other` contrast in both themes in
  `map.spec.ts`.

  Verify: `npm --prefix web/ui run test` and `npm --prefix web/ui run test:e2e -- map.spec.ts
  --reporter=line`. In `web/ui/e2e/map.spec.ts` cover:
  - memory-ui / Map settings survive reload (`map_settings_survive_reload`)
  - memory-ui / Invalid map settings fall back (`invalid_map_settings_fall_back`)
  - memory-ui / Map colours stay distinct beyond eight groups (`map_colours_stay_distinct_beyond_eight_groups`)
  - memory-ui / Map fits the plot area (`map_fits_the_plot_area`)
  - memory-ui / Map changes projection and color grouping (`map_changes_projection_and_color_grouping`)

  Screenshot gate: PCA and UMAP, coloured by scope group and by scope, with `Other` expanded,
  and with the detail open.

  Done: `readMapSettings`/`saveMapSetting` (`web/ui/src/map.ts`) read `memi.map.projection` and
  `memi.map.color` in the Map's first render and write them on change; unknown, missing or throwing
  storage gives PCA and Scope group. Colour by offers Scope group (prefix to the first colon, or the
  bare scope), Scope, Kind and State. `groupRows` ranks groups by count then name; up to 8 take the
  palette in rank order, beyond 8 the 7 largest take the non-slate colours and the rest are `OTHER`,
  drawn first in `--muted`. The legend lists the coloured groups, then `Other (N groups)` with its
  count as a disclosure button (Enter/Space toggle, Escape closes and returns focus) that lists its
  groups with counts in place; it is a 220px column with at most 8 rows closed, and a wrapping row
  above the plot with the detail open at 1200px and wider. The plot fills the viewport height below
  the toolbar (minimum 480px) and the main column; `fitViewport` fits the 2nd to 98th percentile per
  axis with equal axis scale, centred, 5 % margin; the `Fit all` toggle (`aria-pressed`, not saved)
  fits the full extent and releasing it restores the first fit. Rework Map tests run on `reworkData`
  with `mapData`, and the fit test adds three far rows (DEV-17); legend and control details in DEV-18.
  Verified inside `nix develop -c`: `npm --prefix web/ui run test` 99 passed (32 in `map.test.ts`:
  settings validation and storage failures, ranking and colours to 8, 7 plus Other beyond 8, no slate
  for a named group beyond 8, colour stability under row order and ties, legend sums, percentile
  extent, bulk fit with equal scale, Fit all); `npm --prefix web/ui run test:e2e -- map.spec.ts
  --reporter=line` 7 passed (the five scenarios above, the overlay and the unavailable states; the
  Other contrast against `--surface` is asserted at least 3:1 in light and dark in
  `map_colours_stay_distinct_beyond_eight_groups`); all e2e specs headless 26 passed; `cargo fmt
  --check`, `cargo clippy --all-targets -- -D warnings` and with `--features test-hooks` clean.
  Captures (1000px viewport), reviewed against D6:
  `web/ui/artifacts/map-pca-group-{light,dark}-{1440,1024}.png` (PCA by scope group),
  `map-pca-scope-*` (PCA by scope, Other closed), `map-other-open-*` (Other expanded),
  `map-umap-*` (UMAP by scope group), `map-detail-*` (detail open; legend row above the plot at
  1440, drawer at 1024), plus the unchanged `map-pca-overlay-*` and `map-umap-overlay-*`. Review
  fixes (DEV-18): the slate grey is the palette's last entry, so up to 7 groups use no grey; in Scope
  group colouring the legend adds `fleet: holds the fleet:* scopes.` and the legend row mutes its
  counts; D4.4 amended to match.

# Docs (rework)

## 12. User guide

- [x] 12.1 Update `docs/ui.md` for the scope picker and patterns, the Overview blocks, the saved Map
  settings and their `localStorage` keys, colour grouping with `Other`, and the detail view.

  Verify: `cargo test --features test-hooks --test docs` and a reviewer read of the guide against
  D4; no new command is documented.

  Done: `docs/ui.md` has new sections `Scope picker` (groups, live counts, folded scopes, search,
  `p:*`/`*`/exact names, single and multi mode, Escape), `Overview` (totals line, Needs attention,
  Newest memories, Scopes, Embeddings and server) and `Detail view` (placement, order, closing,
  links); `Views` describes the toolbar row and the Memories and Recall controls; `Map` names Scope
  group as the default, the saved keys `memi.map.projection` and `memi.map.color` with their
  fallback, the 8-colour cap with `Other`, the legend, the percentile fit and `Fit all`. The `Start
  it` examples and every command are unchanged. Review fix: `Map` states that `fleet:` holds the
  `fleet:*` scopes and a bare `fleet` is its own group; the Overview state and kind rows reworded. Verified inside `nix develop -c`: `cargo test
  --features test-hooks --test docs` 9 passed; `cargo test --features test-hooks --no-fail-fast`
  396 passed, 0 failed, 5 ignored; `cargo test --no-default-features --target-dir
  target/no-default-features --test ui_build` 3 passed; `cargo test --features test-hooks --test
  ui_build_support` 6 passed; `openspec validate add-memi-ui --strict` valid.
