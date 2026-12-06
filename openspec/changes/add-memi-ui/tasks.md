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

- [ ] 5.1 Integrate Embedding Atlas `EmbeddingView`, decoding the PCA response, running UMAP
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

# Docs

## 6. User guide and verified examples

- [ ] 6.1 Add `docs/ui.md` and a README section. Include foreground/detached startup, effective
  settings and URL inspection, restart, flag/env/config precedence, loopback default and what a
  non-loopback bind exposes, no-touch behavior, the theme, views, embedding limitations and the
  Node-free build. Document the local vitest and Chromium review commands and artifact location.
  Use the same interfaces as D1-D7; no undocumented requisite service.

  Verify: `cargo test --features test-hooks --test docs documented_ui_examples_work` and
  check README navigation. In `tests/docs.rs` run the documented commands without using the
  reader's live home and verify the actual listening URL:
  - memory-ui / Documented UI examples work
