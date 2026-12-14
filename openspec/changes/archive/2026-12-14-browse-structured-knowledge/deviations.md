# Deviations

## DEV-1: The route switch shipped in change 2
- Ref: tasks 1.1, 1.2 (Replace the old HTTP list and scopes callers and allowlist; move Memories and scope picker to query and catalog)
- Planned: this change replaces `/api/list` and `/api/scopes` callers and the allowlist.
- Implemented: nothing to replace. `simplify-knowledge-access` DEV-7 (commit 2c11243) already switched the allowlist, the Memories and scope-picker callers, the e2e specs, the browser fixture and `docs/ui.md`. Tasks 1.1 and 1.2 here only add the named scenario coverage (stronger `tests/ui_api.rs` checks, new e2e cases) and are ticked once those pass.
- Why: the proposal's Impact says to ship the minimum route switch with change 2.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The proposal ships the route switch with change 2 and `simplify-knowledge-access` DEV-7 did so; tasks 1.1 and 1.2 now say so and verify the named scenarios here. The allowlist in `src/ui.rs` is unchanged by this change (reads only).

## DEV-2: "stats equal the catalog result" is checked against the CLI `stats`
- Ref: memory-ui spec, scenario "Embedded page and catalog reads"
- Planned: the stats equal the catalog result for the same request.
- Implemented: `POST /api/stats` is compared with `memi stats`, as before. `catalog` has no stats section and returns packages, types, views and scopes, so there is no catalog value to compare counts with. The catalog read itself is covered by `POST /api/catalog` assertions in the same test file.
- Why: the sentence appears to mean "the passive read for the same request".
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The scenario sentence dates from `add-memi-ui`, before a `catalog` operation existed, where it meant the passive CLI read for the same request; `embedded_page_and_catalog_reads` compares `POST /api/stats` with `memi stats`, which is that check. No spec, design or task text needs changing.

## DEV-3: The browser fixture has no restricted scope
- Ref: design.md "Rollout and checks" (isolated browser fixture with two scopes, one restricted); tasks 2.1
- Planned: the fixture holds two scopes, one of them restricted by policy.
- Implemented: the fixture has two scopes for the structured data (`promises:demo`, `promises:other`) and no restricted one. A scope policy is set when the server starts (`--allow-scope`) and the fixture server serves every other spec, so it runs without one. Policy behaviour is tested over HTTP in `tests/ui_api.rs` (`ui_honors_the_existing_scope_policy`: hidden scopes, hidden local views, `permission_denied` for explicit reads of a view, query, catalog scope and context).
- Why: a restricted fixture would change every existing spec's data.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved by the reviewer. The browser fixture gained an opt-in `restricted` option (`MEMI_UI_FIXTURE_RESTRICTED`): it seeds the `structured` data plus a hidden `secret:vault` (bound package, incomplete promise, note, local view), then restarts the server with `--allow-scope work:* --allow-scope promises:*`, leaving every other spec's data unchanged. `views.spec.ts` `a_restricted_scope_stays_hidden` checks that Views shows no hidden binding, view or scope, the picker offers none, Overview counts only the visible incomplete record and an explicit read of the hidden scope is refused. Verified to fail when the server allows every scope.

## DEV-4: Discovery is one catalog read searched in the browser
- Ref: memory-ui spec "A package is discoverable without a custom page"; design.md "Search packages, kinds, types and saved questions"
- Planned: search the passive catalog.
- Implemented: the page sends `catalog` with `{"search": ""}` once. An empty search matches everything and, unlike a plain `catalog`, also lists kinds. The text box then filters that result in the browser by name and description (`searchCatalog` in `web/ui/src/views.ts`). It queries nothing and keeps no engine for records; no server change. `tests/ui_api.rs` (`ui_discovery_lists_packages_kinds_types_and_local_views`) pins the shape.
- Why: avoids a request per keystroke and a new route; the catalog is small.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Only catalog definitions (names and descriptions) are filtered in the page; records are never filtered client-side (Memories, Views and Overview send every filter to `query`), so this is not a client-side query engine. design.md now states it. The reviewer made a package that matches by name or description show everything it defines.

## DEV-5: Browser checks cover 1440 and 1024 px, both themes, keyboard
- Ref: design.md "Test desktop and narrow layouts, light and dark themes, keyboard-only navigation, forced no-touch and builds without the UI"
- Planned: also a narrow layout and forced no-touch.
- Implemented: the new specs run keyboard-only inspection of a wide view table at 1440 and 1024 px in light and dark and take screenshots of the new pages at both widths and themes (the repository's existing capture set). Narrower than 1024 px and forced no-touch are not exercised: the existing shell has no narrower layout rule and no no-touch code path that this change touches. The build without the UI is covered by `ui_build` (run in the checks).
- Why: only the repository's two supported widths exist.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved by the reviewer. 1024 px is the narrow layout: below the shell's 1200 px breakpoint the detail becomes an overlay, and 1440/1024 is the repository's capture pair, so the keyboard specs cover desktop and narrow in both themes. "Forced no-touch" is the UI forcing no-touch reads (archived `add-memi-ui` design), not touch input: `compare_a_view_with_an_agent` in `views.spec.ts` now checks that running a view over two pages leaves usage unchanged after the flush interval, alongside `inspect_a_machine_and_its_history` and the HTTP `compare_a_view_with_an_agent`. Builds without the UI: `ui_build`.

## DEV-6: "The question changes in flight" is a browser test only
- Ref: task 2.2 (`tests/ui_api.rs` and `web/ui/e2e/views.spec.ts`)
- Planned: Compare a view with an agent, The question changes in flight and A view changes between pages in both files.
- Implemented: Compare a view with an agent and A view changes between pages are in both files. The in-flight scenario is about the client discarding an obsolete response, which the server cannot observe, so it is in `views.spec.ts` only (`the_question_changes_in_flight`, which holds the first response back until the second has been shown).
- Why: nothing to assert over HTTP.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Discarding an obsolete response is client behaviour with nothing observable over HTTP; task 2.2 now names `views.spec.ts` only for that scenario.

## DEV-7: Kind labels are the catalog's names; descriptions are on Views
- Ref: design.md "Labels for known domain terms come from the catalog"
- Planned: labels for known domain terms from the catalog.
- Implemented: Overview, Memories filters and detail show a kind by its name (the catalog's name, so a new kind needs no rebuild), and `#views` lists each kind with its description. A kind keeps its fixed Map colour where one exists and is shown as text otherwise. No separate display label is invented.
- Why: the catalog has names and descriptions, no label field.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The catalog has names and descriptions and no label field; showing the name (with the description on Views) is the catalog's label and needs no rebuild for a new kind. design.md now says so.
