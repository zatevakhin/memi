# Deviations

## DEV-1: A third saved Map setting
- Ref: `openspec/changes/archive/2026-12-06-add-memi-ui/design.md` D4.4 and "Not in the rework" (no `localStorage` setting beyond the theme and the two Map choices); specs/memory-ui "Map remembers its settings"
- Planned: the Map saves only the projection and the colour grouping.
- Implemented: the Map also saves the `Labels` switch under `memi.map.labels` (`on`/`off`, missing or invalid reads as on); the main requirement is MODIFIED and its two scenarios are edited.
- Why: owner decision 3 ("persisted like the other Map settings").
- Contradicts a requirement or design decision: no (it changes an archived change's non-goal, by the owner's decision; the current main requirement is modified, not contradicted)
- Status: accepted
- Ruling: accepted. Owner decision 3 explicitly asks for the switch to be saved like the other Map settings. The limit to two settings was a non-goal of the archived rework, not a requirement of the main specs; this change MODIFIES "Map remembers its settings", and design D7, task 3.3 and task 4.1 (docs) already describe the third key. No further change.

## DEV-2: Labels are outlined text
- Ref: `openspec/changes/archive/2026-12-06-add-memi-ui/design.md` D6 ("Reject on sight": drop shadows, glass or blur); specs/memory-ui "Map labels are flat text in the theme"; design D6 and owner decision 10
- Planned: D6 allows flat surfaces and plain text, and rejects shadows, glass and blur.
- Implemented: label text has a flat 3 px `--surface` outline (no blur, offset or transparency) so it reads over points of any category colour.
- Why: bare text can vanish over dense coloured points, and a solid plate hides points and reads as a badge.
- Contradicts a requirement or design decision: no (a flat outline is not a shadow or blur; the owner, who owns the D6 list, accepted it)
- Status: accepted
- Ruling: owner decision (a). The owner chose the flat 3 px `--surface` stroke with no blur and accepts it under the D6 reject list (design, owner decision 10). The requirement "Map labels are flat text in the theme", design D6 and task 3.2 already state it; no further change.

## DEV-3: Requirements are ADDED, not a modified rows requirement
- Ref: specs/memory-ui "The map API returns label terms for each row"; main requirement "The map API returns one projection row per eligible memory"
- Planned: the proposal could extend the existing map API requirement with the terms.
- Implemented: the new fields are a separate ADDED requirement and the existing requirement is untouched; its text ("Rows SHALL carry only ID, scope, kind, state and a short summary") stays true because the terms are separate matrices.
- Why: the existing requirement is near the 500-character practice limit, and its scenarios stay valid unchanged.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The main requirement still holds word for word: rows keep only their five fields (task 1.1 now says the topics and entities stay out of the serialized `Row`), and the terms are separate aligned matrices in the same style. The ADDED requirement is the literal way to specify new response fields, as the archived changes did; tasks.md and design D3 already match.

## DEV-4: The terms step is timed by a unit test, not by tests/perf.rs
- Ref: tasks.md 1.2 (`map_labels_on_10k_memories` "prints the terms step time and the response size")
- Planned: the ignored integration test in `tests/perf.rs` prints the terms step time.
- Implemented: `tests/perf.rs::map_labels_on_10k_memories` asserts the 5 s read bound and prints the whole read time, the response size and the term count; the terms step alone is timed by the ignored unit test `terms_step_on_10k_rows` in `src/ui/map_terms.rs` (10 000 rows and `MEMI_PERF_COUNT`).
- Why: an integration test cannot see inside the server's blocking task, and a timing hook in the server would be code built only for a test.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The spec asserts only the 5 s read of 10 000 memories, which `map_labels_on_10k_memories` checks; the terms step budget of D10 is a design target, and timing it inside the blocking task would need a hook built only for a test. Design D10 and task 1.2 now name the unit test; the perf test also prints the bytes the terms add (709 864 at 10 000 in the reviewer's run).

## DEV-5: The label fixture gets its layout from fixed vectors, and uses `project:demo`
- Ref: design D11 (fixture: texts of shared region words give the layout; entities `host:node1`, `repo:webapp`, `org:acme`); tasks.md 3.4 ("tune the word lists, not the algorithm")
- Planned: the fake embedder's hashed bag of words places the 180 label memories; one entity of `host:node1`, `repo:webapp` or `org:acme` per region.
- Implemented: `seed_labels` in `tests/ui_browser_fixture.rs` sets each memory's vector (like `seed` does for near duplicates): a point of the plane of the first two axes (region centre, a sub-blob offset, a spread) over a constant on a third axis. The texts still hold the region and sub-topic words that name the clusters. The third region's entity is `project:demo`, because `repo` is not a core entity type.
- Why: with hashed words the existing 83 map and base memories take the first two PCA components, and the 180 label memories fell into one corner, so no word list could give 3 regions of 2 blobs; fixed vectors keep that layout independent of word hashing. The algorithm and its constants were not changed. The check (task 3.4) read `POST /api/map` of the fixture: 3 level-0 clusters of 60 points with 2 children of about 30 each, plus two level-0 clusters of the older data.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. No requirement fixes how the fixture's layout is made. The clusters are still named by the words of the texts, topics and entities, the algorithm and its constants are unchanged, and `project:demo` is one of the placeholder names of the conventions. Design D11 and task 3.4 now describe the fixed vectors.

## DEV-6: Existing Map e2e tests edited for the new control and for label text
- Ref: tasks.md 3.2 ("the existing Map tests ... pass")
- Planned: the existing Map tests pass unchanged.
- Implemented: `map_changes_projection_and_color_grouping`, `map_colours_stay_distinct_beyond_eight_groups` and `map_kind_colours_are_fixed` start with the saved Labels switch `off` (`labelsOff`), because they read pixels of the plot screenshot and label text now covers points; the Tab order check of the first gains the Labels checkbox between Color by and Fit all; `map_fits_the_plot_area` extends the offsets of its synthetic far outliers. `stub` and the empty response of `map_handles_unavailable_data` carry the three new fields.
- Why: Labels is on by default (owner decision 3), draws over the canvas, and sits in the tab order.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The spec requires Labels on by default and the checkbox in the toolbar, so the old pixel samples and the Tab sequence had to change. The edited tests still check what they checked, and the stubs only gain the three required fields. Task 3.2's Verify now says so. The Rust map tests are unchanged, as design D11 asks.

## DEV-7: Naming and tests: small choices inside the design
- Ref: design D5 (no repeats; nesting), tasks.md 2.3
- Planned: no word of a level names two clusters; children skip the parent's words.
- Implemented: a candidate word is also dropped when two stems of different languages show it twice for one cluster (`nameClusters` keeps the best); children skip the words of their parent only (not of every ancestor); `decodeMap` also rejects offsets that do not start at 0 or that are not rows + 1 long. The e2e tests wait for the labels to stop moving after a resize (`stable`).
- Why: a name like `tide crane tide` appeared in the fixture; the extra checks are the literal reading of "never a guess".
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Each choice stays inside the spec and the design. Showing a surface word once per name follows D5's no-repeat rule. Skipping only the parent's words is the literal text of the requirement and of D5. The extra offset checks are D3's "never a guess", and the `stable` wait is test timing. Design D3 and D5 now state them.
