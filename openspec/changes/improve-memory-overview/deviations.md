# Deviations

## DEV-1: Browser fixture data is seeded by commands, not by the base seed
- Ref: tasks 1.2, 2.1, 2.2, 2.3; `tests/ui_browser_fixture.rs`
- Planned: extend the isolated browser fixture so the scenarios have their data.
- Implemented: five opt-in fixture commands (`briefing`, `review`, `replacements`, `evidence`, `entity`), run by a spec through `control()`, create the records of a scenario in its own scopes (`brief:demo`, `evidence:demo`, `entity:demo`, `entity:ops`, `project:memi`). The base and rework seeds are unchanged.
- Why: the existing specs assert counts over the base and rework data; extra seeded records would change them and make the new scenarios depend on unrelated data.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-2: The entity reading view lists mentions; explicit relations are ties on those rows
- Ref: design decision 5, spec "An entity has a readable knowledge view"
- Planned: a paged view of visible memories mentioning the canonical entity, distinguishing current records, events and explicit relationships.
- Implemented: one paged `list` by canonical entity filter (live, newest first, 20 a page), each row labelled `Event` or `Current <kind>` with a Ties column from `get` (`mentions` and each explicit relation to the thing). A memory related to the thing by a relation but not mentioning it is not in the `entities` filter, so it appears only in the graph sample, not in the page.
- Why: the `list` operation filters by mention only, and the UI may not add an operation or a schema.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-3: Disallowed-scope entity pages are verified in `tests/ui_api.rs`, not in the browser
- Ref: scenario "Read beyond the graph sample"
- Planned: pages never reveal records or descriptions of a disallowed scope.
- Implemented: `ui_entity_reads_follow_policy_and_leave_usage_unchanged` runs the page's `list`, `get`, `scopes` and `graph` requests under `--allow-scope work:*` and checks records, descriptions and unchanged usage. The browser spec reads beyond the cap and shows events and descriptions, with no scope policy.
- Why: the browser fixture has no scope policy, and a policy is a server option, not UI behaviour; the browser renders what the server returns.
- Contradicts a requirement or design decision: no
- Status: open

## DEV-4: Recall shows warnings below the results, and a lead's warnings link is derived from its message
- Ref: spec "Recall SHALL distinguish supporting leads and warnings from ranked results"; `web/ui/src/Recall.tsx`, `context.ts`
- Planned: not specified where Recall places warnings, or how a warning names a record.
- Implemented: warnings are listed under the results table (above it they pushed the first row past the existing 140 px limit of `recall_common_case_is_one_row`). The result's computed support is a separate badge line. A warning has no record field, so Context and Recall link the memory IDs found in its `from`, `to` and message.
- Why: keep the existing layout contract and avoid a protocol change.
- Contradicts a requirement or design decision: no
- Status: open
