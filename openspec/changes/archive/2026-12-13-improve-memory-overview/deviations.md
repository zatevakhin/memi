# Deviations

## DEV-1: Browser fixture data is seeded by commands, not by the base seed
- Ref: tasks 1.2, 2.1, 2.2, 2.3; `tests/ui_browser_fixture.rs`
- Planned: extend the isolated browser fixture so the scenarios have their data.
- Implemented: five opt-in fixture commands (`briefing`, `review`, `replacements`, `evidence`, `entity`), run by a spec through `control()`, create the records of a scenario in its own scopes (`brief:demo`, `evidence:demo`, `entity:demo`, `entity:ops`, `project:memi`). The base and rework seeds are unchanged.
- Why: the existing specs assert counts over the base and rework data; extra seeded records would change them and make the new scenarios depend on unrelated data.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Every Playwright test spawns its own fixture process, so a command's records are visible only to the test that ran it, and the scenarios still use the isolated fixture and fake embeddings the design asks for. The design's Verification section now says scenario data comes from opt-in fixture commands.

## DEV-2: The entity reading view lists mentions; explicit relations are ties on those rows
- Ref: design decision 5, spec "An entity has a readable knowledge view"
- Planned: a paged view of visible memories mentioning the canonical entity, distinguishing current records, events and explicit relationships.
- Implemented: one paged `list` by canonical entity filter (live, newest first, 20 a page), each row labelled `Event` or `Current <kind>` with a Ties column from `get` (`mentions` and each explicit relation to the thing). A memory related to the thing by a relation but not mentioning it is not in the `entities` filter, so it appears only in the graph sample, not in the page.
- Why: the `list` operation filters by mention only, and the UI may not add an operation or a schema.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The requirement asks for a paged view of memories *mentioning* the canonical entity, and design decision 5 for a list "by canonical entity filter"; neither asks the page to contain records that are related without mentioning the thing. Explicit relationships are still distinguished from direct mentions on each row (Ties: `mentions` vs `about`, ...), events are labelled, and the page is set apart from the graph sample. Design decision 5 now states that relation-only records are reached through the graph.

## DEV-3: Disallowed-scope entity pages are verified in `tests/ui_api.rs`, not in the browser
- Ref: scenario "Read beyond the graph sample"
- Planned: pages never reveal records or descriptions of a disallowed scope.
- Implemented: `ui_entity_reads_follow_policy_and_leave_usage_unchanged` runs the page's `list`, `get`, `scopes` and `graph` requests under `--allow-scope work:*` and checks records, descriptions and unchanged usage. The browser spec reads beyond the cap and shows events and descriptions, with no scope policy.
- Why: the browser fixture has no scope policy, and a policy is a server option, not UI behaviour; the browser renders what the server returns.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The reading view issues exactly these `list` (`scopes: ["*"]`, entity filter), `get`, `scopes` and `graph` requests and adds no data of its own, so the server-side test under `--allow-scope work:*` checks the property the scenario names (no disallowed records or descriptions, unchanged usage); the browser spec covers paging beyond the cap and event labels. Task 2.3 now names `tests/ui_api.rs` for the disallowed-scope part.

## DEV-4: Recall shows warnings below the results, and a lead's warnings link is derived from its message
- Ref: spec "Recall SHALL distinguish supporting leads and warnings from ranked results"; `web/ui/src/Recall.tsx`, `context.ts`
- Planned: not specified where Recall places warnings, or how a warning names a record.
- Implemented: warnings are listed under the results table (above it they pushed the first row past the existing 140 px limit of `recall_common_case_is_one_row`). The result's computed support is a separate badge line. A warning has no record field, so Context and Recall link the memory IDs found in its `from`, `to` and message.
- Why: keep the existing layout contract and avoid a protocol change.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The requirement only asks that leads and warnings be distinguished from ranked results; a separate `Warnings` block below the table does that and keeps the one-row layout contract. The link derivation uses the structured `from`/`to` first (qualification warnings) and the ID in the message only for `insight_support`/`insight_excluded`, whose server-built message (`insight <id>: <status>`) carries no structured field; IDs are only accepted when they have the memory UUID form, and an unmatched message simply gets no link, so nothing is guessed. Adding a structured field would change CLI and MCP output, which is outside this UI change. Design decision 2 now records both choices.
