# Tasks

The owner decided design.md "Decisions" 1 to 3 and 9 to 11 (terms from summary, topics and entity
keys in task 1.1; the flat 3 px `--surface` stroke in task 3.2; the 60 % dominant-scope fallback in
task 2.3). Decisions 4 to 8 were confirmed in review. The specs and these tasks follow all of them.

**Conventions:**
- Each milestone is usable on its own and is reviewed before the next starts.
- Scenario labels are `memory-ui / <scenario title>`, from `specs/memory-ui/spec.md`. Each new
  scenario has one primary test, named after the scenario in snake_case, in the file the task gives.
  Scenarios kept inside the MODIFIED requirement keep their existing test names
  (`map_settings_survive_reload`, `invalid_map_settings_fall_back` in `web/ui/e2e/map.spec.ts`), which
  are edited as the task says.
- Rust tests run against their own `memi serve` started by `TestServer` (`tests/support/server.rs`)
  in a temporary `MEMI_HOME` with ephemeral ports and the fake embedder
  (`tests/support/fake_embedder.rs`). Playwright tests use the browser fixture
  (`tests/ui_browser_fixture.rs`, `web/ui/e2e/fixture.ts`): a temporary `MEMI_HOME`, the fake
  embedder, an ephemeral port and an isolated browser context per test. No test touches a real memi
  home, server, socket, port or store, or the owner's store. Fixtures use placeholder names only
  (`repo:webapp`, `host:node1`, `org:acme`, `work:acme*`, `fleet:node1`, `project:demo`).
- Run commands inside the Nix devShell (`nix develop -c <command>`), each bounded with
  `timeout -k 10 <secs>`. Do not run `nix build` or `nix flake check`. Do not run `memi` outside the
  tests, and never use `/run/user/1000/memi/`, `~/.local/share/memi/`, `~/.config/memi/` or ports 3041
  and 3333.
- Playwright review (design D9): every UI task's Verify includes Chromium screenshots of the Map in
  both resolved themes at 1440 and 1024 px, in gitignored `web/ui/artifacts/`, checked against D6 of
  `openspec/changes/archive/2026-12-06-add-memi-ui/design.md` before the task is ticked.
- When ticking a task, record under it the commands run and their pass and fail counts. Numeric
  parameters of design D2 and D6 may be tuned only in tasks 2.2 and 3.4, and every change is a
  deviation entry.

# Milestone L1: Label terms in the map read

Usable on its own: `POST /api/map` returns the terms; the Map ignores them.

## 1. Server

- [x] 1.1 `src/ui/map_terms.rs` (new, `mod map_terms;` in `src/ui.rs`): the label terms of design
  D3 from each row's `default_summary`, topics and entity keys, through `extract_keywords` and
  `stem_keywords`; drop tokens under 3 or over 32 characters and all-digit tokens; weights 1, 2 and 2;
  at most 16 distinct terms per row; surface form by most frequent written form; words in at least two
  returned rows; ids by sorted stem. `src/ui/map.rs`: the snapshot also selects `m.topics_json` and
  `m.entities_json` and copies them with the summary, outside the serialized `Row` (rows keep their
  five fields; the `fit_rows` helper of the unit tests in `src/ui/map.rs` passes empty topics and
  entities); the blocking `fit` task builds the terms; the
  response gains `terms`, `row_terms_u32le` and `row_term_starts_u32le` (base64, little-endian UInt32,
  empty for an empty set). Tests in `tests/ui_map.rs`:
  - `memory-ui / Label terms are deterministic and policy filtered`
    (`label_terms_are_deterministic_and_policy_filtered`)
  - `memory-ui / Label terms follow each row's language` (`label_terms_follow_each_rows_language`)
  - `memory-ui / Label terms skip rare words and numbers` (`label_terms_skip_rare_words_and_numbers`)
  - `memory-ui / Empty map has no label terms` (`label_terms_of_an_empty_map_are_empty`)

  Unit tests in `src/ui/map_terms.rs` cover the surface-form choice, the 16-term cap, weights and the
  entity key rule. Verify: the existing `tests/ui_map.rs` tests
  (`projection_is_deterministic_and_policy_filtered`, `projection_follows_changed_embeddings`,
  `empty_or_degenerate_projection_is_finite`, `query_projection_shares_the_displayed_basis`,
  `query_projection_respects_the_semantic_budget`) and `tests/ui_api.rs`, `tests/ui_listener.rs` pass
  unchanged; `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` (with and without
  `--features test-hooks`) are clean.
  - Done: `cargo test --features test-hooks --target-dir target/labels --test ui_map`: 11 passed (4 new
    `label_terms_*`, 5 existing map tests, 2 fake-embedder tests); `--lib map`: 7 passed (5 new unit
    tests in `map_terms.rs`, 2 existing fit tests); `ui_api` and `ui_listener` pass in the full run;
    `cargo fmt --check` clean; `cargo clippy --all-targets -- -D warnings` clean with and without
    `--features test-hooks` (targets `clippy-a`, `clippy-b`). Weights: a source counts once per term
    (topic 2, entity 2, summary 1; a word in all three has weight 5).
- [x] 1.2 Server budget (design D10): an ignored test `map_labels_on_10k_memories` in
  `tests/perf.rs` imports 10 000 memories with summaries, topics and entities (the `perf_smoke`
  import path), reads `POST /api/map`, asserts the read is under 5 s, and prints the read time, the
  response size and the bytes the terms add (also at `MEMI_PERF_COUNT` when set); the terms step time
  is printed by the ignored unit test `terms_step_on_10k_rows` in `src/ui/map_terms.rs` (DEV-4). Covers the server half of
  `memory-ui / Large maps label within budget`. If the terms step exceeds 1 s at 10 000 in a release
  build, cache stopword sets per language in `get_stopwords` (`src/text.rs`, adapted from the upstream
  `text_processing.rs`; header note updated) and measure again; record the measured numbers here.
  Run: `nix develop -c timeout -k 10 900 cargo test --release --features test-hooks --test perf --
  --ignored map_labels_on_10k_memories`.
  - Done, release build, 10 000 rows: terms step 919 ms (budget 1 s, so no stopword cache), 50 000
    rows: 4.56 s (budget 5 s). `cargo test --release --features test-hooks --test perf --
    --ignored map_labels_on_10k_memories`: 1 passed; read of 10 000 memories 1.06 s, 4.39 MB
    response (includes the 256-dim components), 12 terms. The terms step is timed by the ignored unit
    test `terms_step_on_10k_rows` (DEV-4). The 10 000-row step sits close to its 1 s target; a cached
    stopword set per language (`get_stopwords`) is the known fix and was not built.
  - Review rerun on the final tree (release, `--target-dir target/labels-rel`): 1 passed; read of 10 001
    rows 1.07 s, 4 390 086 bytes; the three terms fields add 709 864 bytes (offsets about 53 KB base64,
    word list about 0.1 KB, ids about 656 KB base64 = about 12.3 ids of 4 bytes per row), against the
    D10 target of about 0.6 MB for the ids plus the offsets. The rest of the response is the rows and
    the 32 PCA components that were already there.
- [x] 1.3 Review L1: `cargo test --features test-hooks` and `openspec validate add-memi-map-labels
  --strict`.
  - Done: `cargo test --features test-hooks` (target `labels`): every test binary passed, 0 failed;
    `openspec validate add-memi-map-labels --strict`: valid.

# Milestone L2: Clusters and names (browser logic, no drawing)

Usable on its own: pure functions with tests; the Map is unchanged.

## 2. Decode, cluster, name

- [x] 2.1 `web/ui/src/map.ts`: `MapResponse` and `Projection` carry the terms; `decodeMap` decodes
  `terms`, `row_terms_u32le` and `row_term_starts_u32le` and rejects offsets that decrease or do not
  end at the id count, and ids at or above `terms.length`, as an error. Tests in
  `web/ui/src/map.test.ts` (no spec scenario of their own; they back `memory-ui / Label terms are
  deterministic and policy filtered` on the client side): `reads_label_terms_aligned_with_the_rows`,
  `rejects_label_terms_that_do_not_match_the_rows`, `decodes_an_empty_term_set`. Verify: the existing
  `map.test.ts` decoding tests pass.
  - Done: `npm --prefix web/ui run test`: `map.test.ts` 40 passed (3 new: `reads_label_terms_aligned_with_the_rows`,
    `rejects_label_terms_that_do_not_match_the_rows`, `decodes_an_empty_term_set`; the 37 existing decoding and
    settings tests unchanged except that the `response` helper and the e2e `stub`/`far` responses now carry
    the three fields). `decodeMap` also rejects offsets that do not start at 0 or whose count is not rows + 1.
- [x] 2.2 `web/ui/src/mapLabels.ts` (new): `buildClusters(x, y)` returns the tree of design D2
  (frame, grids, dense cells, components, minimum sizes, splits, ids, footprints, anchors). Tests in
  `web/ui/src/mapLabels.test.ts`, on synthetic blobs from a seeded generator:
  - `memory-ui / Clusters nest by level` (`clusters_nest_by_level`)
  - `memory-ui / Clustering ignores row order` (`clustering_ignores_row_order`)
  - `memory-ui / Small groups are not clusters` (`small_groups_are_not_clusters`)

  Tune the constants of D2 here against the blobs (and, once task 3.4 exists, the fixture's layout);
  write every change to deviations.md. Verify: `nix develop -c npm --prefix web/ui run test`.
  - Done: `npx vitest run src/mapLabels.test.ts`: 3 clustering tests passed. The D2 constants were not
    tuned (no deviation): synthetic regions with sub-blobs 2.4 apart and sigma 0.3 nest as designed; blobs
    2.0 apart with sigma 0.35 join through their tails at every grid and stay one cluster, so the tests use
    the wider spacing. Tuning against the fixture's layout is left to task 3.4.
- [x] 2.3 `web/ui/src/mapLabels.ts`: `nameClusters(tree, terms, rows)` (design D4 and D5): c-TF-IDF
  per level, coverage filter, one to three words, words unique per level, children skipping the
  parent's words, scope fallback at 60 %, otherwise unnamed. It is the only function that reads the
  terms. Tests in `web/ui/src/mapLabels.test.ts`:
  - `memory-ui / A cluster is named by its distinctive words` (`cluster_is_named_by_distinctive_words`)
  - `memory-ui / A name has one to three words` (`names_have_one_to_three_words`)
  - `memory-ui / Sibling names share no word` (`sibling_names_share_no_word`)
  - `memory-ui / Child names skip the parent's words` (`child_names_skip_the_parents_words`)
  - `memory-ui / A cluster without a distinctive word is named by its scope`
    (`fallback_names_the_dominant_scope`)
  - `memory-ui / A cluster with no word and no dominant scope is unnamed`
    (`cluster_without_word_or_dominant_scope_is_unnamed`)
  - Done: 6 naming tests passed in `mapLabels.test.ts`. Note: the `guidance` scenario needs at least three
    other clusters on the level, as with only two the shared word still reaches half of the best score.
- [x] 2.4 Browser budget: vitest `large_maps_label_within_budget` in `web/ui/src/mapLabels.test.ts`
  clusters and names 10 000 and 50 000 synthetic points with terms and asserts at most 240 ms and
  1.5 s (design D10); it prints those times and the time of one `placeLabels` call (task 3.1 adds
  that timing). Record the measured times here against the design D10 targets. Primary test of
  `memory-ui / Large maps label within budget`; task 1.2 is its server half. Verify: vitest suite
  passes.
  - Done: `large_maps_label_within_budget` passed (jsdom-free node vitest). Measured: 10 000 points, 25 clusters,
    cluster 9 ms + name 13 ms = 22 ms (target 40 ms, asserted 240 ms); 50 000 points, 31 clusters, cluster 49 ms +
    name 66 ms = 115 ms (target 250 ms, asserted 1.5 s). One `placeLabels` call (fit view): 0.35 ms at 10 000, 0.08 ms at 50 000 points (target 2 ms).
- [x] 2.5 Review L2: `nix develop -c npm --prefix web/ui run test`, `openspec validate
  add-memi-map-labels --strict`.

  - Done: `npm --prefix web/ui run test`: 11 files, 132 passed; `tsc --noEmit` clean;
    `openspec validate add-memi-map-labels --strict`: valid.
# Milestone L3: Labels on the Map

Usable on its own: the Map draws labels with the checkbox.

## 3. Placement, drawing and the toolbar

- [x] 3.1 `web/ui/src/mapLabels.ts`: `placeLabels(tree, names, view, home, width, height, measure)`
  (design D6): allowed level by zoom, qualification by footprint, hand-over to at least two qualifying
  children, collision by size, the 12-label cap, boxes inside the plot. Tests in
  `web/ui/src/mapLabels.test.ts`, with a stub measurer:
  - `memory-ui / Labels never overlap and stay capped` (`labels_never_overlap_and_stay_capped`)
  - `memory-ui / A small cluster on screen shows no label` (`small_cluster_on_screen_shows_no_label`)
  - and unit tests for the zoom levels (`level_1_needs_twice_the_fit_zoom`,
    `level_2_needs_four_times_the_fit_zoom`, `parent_is_replaced_only_by_two_or_more_children`).
  - Done: `npx vitest run src/mapLabels.test.ts`: 15 passed (5 placement tests, all named as above).
    `placeLabels` returns boxes as centre `x`, `y` plus `width`, `height` in plot pixels; zoom below the
    fit keeps level 0. Test views are centred on the footprints so label boxes stay inside the plot.
- [x] 3.2 `web/ui/src/MapCanvas.tsx`, new `MapLabels.tsx`, `Map.tsx`, `web/ui/index.css`: the tree and
  names are memos of the displayed layout (skipped with Labels off); `draw()` calls `placeLabels` and
  sets the labels state only when the placed list changes; the overlay is the list
  `ul.map-labels[aria-label="Cluster labels"]` of `li.map-label[data-level][data-cluster]` with
  `pointer-events: none`, `--text` colour, the 3 px `--surface` outline and the sizes of design D6. No
  label while UMAP runs (no canvas). Playwright tests in `web/ui/e2e/map.spec.ts`, data set
  `labelData` (task 3.4):
  - `memory-ui / Clusters follow the projection` (`map_labels_follow_the_projection`)
  - `memory-ui / Zoomed out shows broad labels` (`map_labels_zoomed_out_show_broad_labels`)
  - `memory-ui / Zoomed in shows finer labels` (`map_labels_zoomed_in_show_finer_labels`)
  - `memory-ui / Labels use the theme tokens` (`map_labels_use_theme_tokens`)

  Verify: the existing Map tests of `map.spec.ts` (`map_changes_projection_and_color_grouping`,
  `map_overlays_the_latest_playground_results`, `map_handles_unavailable_data`,
  `map_colours_stay_distinct_beyond_eight_groups`, `map_kind_colours_are_fixed`,
  `map_fits_the_plot_area`) pass, edited only for the new control and fields (DEV-6: pixel-sampling
  tests start with Labels saved off, the Tab order gains Labels, stubbed responses carry the terms); clicking a point under a label still opens its detail (part of
  `map_labels_use_theme_tokens`).
  - Done: `npm --prefix web/ui run test:e2e -- -g labels`: 6 passed, three runs in a row (the 4 tests of this task, the
    checkbox test and the screenshot test); the full e2e suite (44 + 1 re-run) passed, with the edits of DEV-6.
    Overlays are `ul.map-labels`/`li.map-label` in `MapLabels.tsx`; `MapCanvas.draw()` calls `placeLabels` and
    sets state only when the list changes. Zoomed-in tests move a region to the plot middle first (a label near
    the plot edge has sub-labels outside the plot, which `placeLabels` rightly drops).
- [x] 3.3 Labels checkbox and setting. `web/ui/src/map.ts`: `LABELS_KEY = 'memi.map.labels'`,
  `parseLabels`, `readMapSettings` returns `labels`, `saveMapSetting` accepts the key.
  `Map.tsx`: the `Labels` checkbox after Color by (shown with Fit all), the legend hint line of
  design D7. Tests:
  - `web/ui/e2e/map.spec.ts`: `memory-ui / Labels checkbox hides and shows labels`
    (`labels_checkbox_hides_and_shows_labels`)
  - `web/ui/src/map.test.ts`: `memory-ui / Nothing to label is said` (`nothing_to_label_is_said`,
    on the hint function); the existing settings tests gain `reads_saved_labels_switch` and
    `unknown_labels_value_reads_as_on`
  - the existing `map_settings_survive_reload` (now with UMAP, kind and labels off, as the modified
    scenario says) and `invalid_map_settings_fall_back` (now with an unknown labels value) in
    `web/ui/e2e/map.spec.ts` are edited accordingly (`memory-ui / Map settings survive reload`,
    `memory-ui / Invalid map settings fall back`).
  - Done: `map.test.ts` 43 passed (`reads_saved_labels_switch`, `unknown_labels_value_reads_as_on`,
    `nothing_to_label_is_said` added); e2e `labels_checkbox_hides_and_shows_labels`, `map_settings_survive_reload`
    and `invalid_map_settings_fall_back` pass. The hint is `labelsHint` in `map.ts`.
  - Whole-change review: the checkbox was shown with no points too; it now renders only with Fit all
    (`plotted`), as this task and design D7 say. Full e2e rerun below.
- [x] 3.4 Fixture. `tests/ui_browser_fixture.rs`: `seed_labels` behind `MEMI_UI_FIXTURE_LABELS`, on
  top of the map data: 3 broad topics of 2 sub-topics of about 30 memories (design D11), each with
  two topics and one entity of a core type. `web/ui/e2e/fixture.ts`: option `labelData`. First read
  the fixture's `POST /api/map` and check in a throwaway script (not committed) that the PCA layout
  shows three regions of two blobs; tune the fixture (its fixed vectors, design D11 and DEV-5), not
  the algorithm, until it does, and record the check here. Verify: the other views' counts are unchanged (the data set is opt-in); the existing
  fixture tests pass.
  - Done: `MEMI_UI_FIXTURE_LABELS` / `labelData`. Check (throwaway vitest on a saved `POST /api/map` of the fixture,
    not committed): 3 level-0 clusters of 60 points (harbor, orchard, foundry), each with 2 children of about 30,
    plus 2 level-0 clusters of the older map data; D2 constants unchanged, so no tuning entry. See DEV-5 for the
    fixed vectors. The other views are unchanged (opt-in); the full e2e suite passed.
- [x] 3.5 Overlap and caps on screen. Extend `map_labels_zoomed_out_show_broad_labels` (1440 and 1024
  px) with the DOM check that between 2 and 12 level-0 labels are drawn over their blobs and no two
  label boxes intersect or leave the plot, and `map_labels_zoomed_in_show_finer_labels` with the check
  that zooming back out restores the broad label. (Primary test of the spec scenario
  `Labels never overlap and stay capped` stays the vitest test of 3.1.)
  - Done: `map_labels_zoomed_out_show_broad_labels` (1440 and 1024: only level 0, 2 to 12 labels, inside the plot,
    no overlap, each over drawn points; at 1024 the edge regions lose their label because its box would leave the
    plot) and `map_labels_zoomed_in_show_finer_labels` (finer labels replace `harbor`, zooming out restores it).
- [x] 3.6 Screenshot gate: test `map_labels_screenshots` in `web/ui/e2e/map.spec.ts` captures the Map
  with labels at the fit zoom, zoomed in, with the detail open and in UMAP, in light and dark at 1440
  and 1024 px, in `web/ui/artifacts/` (`map-labels-*`); it asserts the contrast and flatness of
  `memory-ui / Labels use the theme tokens` on each capture's labels. A reviewer checks the captures
  against D6 and rejects any anti-pattern (no box, shadow, blur, icon, animation or colour on a
  label).
  - Done: `map_labels_screenshots` passed 4 runs in a row; 16 captures `web/ui/artifacts/map-labels-{fit,zoomed,detail,umap}-{light,dark}-{1440,1024}.png`,
    each state asserting the flat style and placement. Reviewed fit light 1440 and zoomed dark 1024 against D6:
    flat text, 3 px surface outline, no box, shadow, blur, icon or colour on a label. The fixture's blobs draw as thin
    diagonal streaks (the layout of fixed vectors in PCA); a reviewer may want a rounder fixture.
- [x] 3.7 Review L3: `nix develop -c npm --prefix web/ui run test`, `npm --prefix web/ui run test:e2e`,
  `openspec validate add-memi-map-labels --strict`.

  - Done: `npm --prefix web/ui run test`: 11 files, 140 passed; `npm --prefix web/ui run test:e2e`: 44 passed on the full
    run, whose one failure (the 1024 px broad-label test reading labels before the resize was laid out) was fixed
    with a `stable` wait and the 6 label tests then passed 3 times in a row; `openspec validate ... --strict`: valid.
# Milestone L4: Docs and final checks

## 4. Docs and checks

- [x] 4.1 `docs/ui.md`, Map section (design D12): the Labels checkbox and `memi.map.labels`, what a
  label is, zoom levels, the 12-label cap, the footprint rule, the scope fallback, and the limits.
  Update the saved-settings sentence (`memi.map.projection`, `memi.map.color` and `memi.map.labels`).
  Covers the documentation requirement `The UI has a local usage guide` (no scenario changes). Verify:
  `cargo test --features test-hooks --test docs` passes.
  - Done: `docs/ui.md` Map section; `cargo test --features test-hooks --test docs`: 13 passed.
- [x] 4.2 Final checks, inside `nix develop -c`, each bounded: `cargo fmt --check`;
  `cargo clippy --all-targets -- -D warnings` with and without `--features test-hooks` (separate
  `--target-dir`); `cargo test --features test-hooks`; `cargo test --no-default-features --target-dir
  target/no-default-features --test ui_build`; `cargo test --release --features test-hooks --test
  perf -- --ignored map_labels_on_10k_memories`; `npm --prefix web/ui run test`; `npm --prefix
  web/ui run test:e2e`; `openspec validate add-memi-map-labels --strict`. Every scenario of this
  change is covered by its named test (24 scenarios: 22 new, 2 edited; each is named in a task above).
  - Done: `cargo fmt --check` clean; clippy `-D warnings` clean with and without `--features test-hooks`;
    `cargo test --features test-hooks`: 28 binaries, 520 passed, 0 failed; `cargo test --no-default-features --test
    ui_build`: 3 passed; vitest 140 passed; e2e as under 3.7; `openspec validate --strict`: valid; the release perf
    test `map_labels_on_10k_memories` passed under task 1.2 (no server change since). The 24 scenarios are each
    named in a task above.
  - Review rerun on the final tree: `cargo fmt --check` clean; clippy `-D warnings` clean with and without
    `--features test-hooks` (`clippy-a`, `clippy-b`); `cargo test --features test-hooks` (target `labels`):
    28 binaries, 520 passed, 0 failed; `ui_build` (no default features): 3 passed; release
    `map_labels_on_10k_memories`: 1 passed (1.07 s); vitest: 11 files, 140 passed; full
    `npm --prefix web/ui run test:e2e`: 45 passed, 0 failed (7.6 min); `openspec validate --strict`: valid.
    The 16 `map-labels-*` captures retaken by that run pass the D6 gate.
  - Whole-change review (base `9f7704d`): `cargo fmt --check` clean; clippy `-D warnings` clean with and
    without `--features test-hooks` (`clippy-a`, `clippy-b`); `cargo test --features test-hooks`: 520
    passed, 0 failed; `ui_build` (no default features): 3 passed; release `map_labels_on_10k_memories`:
    1 passed (1.06 s, 4 390 086 bytes, 709 864 bytes of terms); vitest: 11 files, 140 passed; full e2e:
    45 passed, 0 failed (8.5 min); `openspec validate --strict`: valid.
