# Deviations archive

## DEV-1: Verify mixed reads at the selection seam in step 1
- Ref: task 1; memory-records / Broad reads include levels up to the request and Explain an omission once
- Planned: Exercise the latest, literal/policy and overlapping/empty-page scenarios with mixed levels.
- Implemented: Use the production scope selector, policy and SQL scope predicate with disposable scope and record rows. Supply levels from the fixture and assert distinct omissions before applying record predicates. The inventory reads the actual MCP listings and the UI router's registered-operation inventory.
- Why: Persisted levels arrive in step 2; applying them to request paths and rendering warnings arrive in step 3. This verifies selection and omission counts without a temporary protocol field or a second selection implementation. End-to-end privacy replies and warning text are not yet verified.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer

## DEV-2: Step 3 backend coverage
- Ref: task 3; memory-records / Broad reads, Explain an omission once, Direct IDs; memory-sync / Write authority
- Planned: Verify all persisted-level scenarios and read/write parity before ticking step 3.
- Implemented: Verified selection, warnings, ranking, totals, briefings, evidence, entities, maintenance and write diagnostics. Review reproduced and fixed hidden evidence in link conflicts and hidden counts in entity mutation replies. All 16 persisted tests and 39 graph tests passed.
- Why: The initial implementation stopped before completing parity checks.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

RULING DEV-2: (Continue in the same worktree) Keep step 3 unchecked until all persisted-level scenarios and read/write parity checks in `openspec/changes/add-private-scopes/tasks.md:5` pass. Reduced coverage would relax the approved acceptance criteria.

## DEV-3: Lexical candidate scores and the shared FTS corpus
- Ref: task 3; memory-records / Broad reads include levels up to the request
- Planned: Filter before ranking and candidate limits.
- Implemented: Score selective reads on an eligible-only disposable FTS corpus from the same snapshot. The persisted regression failed with shared scoring and passed after the change.
- Why: Excluded documents affected shared BM25 statistics.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

RULING DEV-3: (Privacy-local lexical scoring) Use eligible-corpus scoring or an equivalent implementation that prevents excluded documents from influencing lexical scores, ordering or candidate limits. Shared-corpus BM25 at `src/retrieval.rs:902` violates the approved filter-before-ranking requirement in `openspec/changes/add-private-scopes/specs/memory-records/spec.md:59`.

AMEND tasks.md DEV-3: Verify ranking invariance with disposable persisted-level fixtures: adding or changing excluded documents must not alter eligible lexical scores, candidate cuts, keyword or hybrid result ordering, or briefing selection, budget use and truncation.

## DEV-4: Conservatively clear the Activity cache
- Ref: task 5; memory-events, A live reader follows the current scope levels; memory-ui, An open tab stays current.
- Planned: Clear newly excluded Activity and continue past skipped sequences.
- Implemented: A content-free update for a now-excluded scope clears all retained and pending rows without cursor rewind, even for description-only changes.
- Why: Enriched rows lack complete participant ownership, and updates do not distinguish description changes from level changes.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter

RULING DEV-4: (Accept conservative clearing) Clearing retained and pending Activity rows without rewinding the cursor prevents stale disclosure and preserves skipped-sequence guarantees. Selective retention is not required by the specs, and the reset signal does not identify affected participants (`src/ui/activity.rs:219`, `web/ui/src/lib/live.svelte.ts:93`).

## DEV-5: Interrupted follow reports only delivered progress
- Ref: task 5; memory-events, Interrupted follow reports only delivered progress.
- Planned: Advance past omitted sequences and report one grouped warning on server completion.
- Implemented: Ctrl-C reports `complete: false`, `omitted: null`, and the last delivered cursor or the start, without warnings. With no `--since`, the CLI gets the starting cursor through the existing `events` operation. Server completion retains the stronger cursor and grouped warning. CLI tests verify replay after lowering privacy and contrast the two completions; the event reference documents the caveat.
- Why: Only a server completion reports skipped progress and omission counts; no protocol change is needed.
- Decision: arbiter
- Status: resolved
- Decided by: user

DEV-5 approved: interrupted Ctrl-C feed explicitly incomplete, retains last delivered cursor or start when none. Omission counts unknown, not zero; grouped warnings only on server completion. Document and test that skipped events beyond this cursor can appear after a privacy downgrade and resume. Normal completion keeps stronger cursor behavior.

## DEV-6: Step 6 remains partial without the scoped Activity feed
- Ref: task 6; memory-ui / From Home to a single record; An open tab stays current
- Planned: Apply and verify tab privacy for all UI content and live subscriptions, including Activity.
- Implemented: Activity and Home use the scoped Step 5 stream. Same-level reconnects retain the cursor; a tab-level change clears displayed and buffered Activity and opens an unresumed snapshot. Verified both reconnect paths with a disposable store.
- Why: Step 5 was deferred at the time and is now settled.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

RULING DEV-6: (Defer) Defer scoped Activity integration until Step 5 is settled. The current feed rejects unknown parameters at `src/ui/activity.rs:83`; Step 6 remains open until scoped delivery and reconnection are verified.

## DEV-7: Keep broad picker and restored-pin intent on the UI wire
- Ref: task 6; memory-ui / The picker does not turn a group into consent; A reload is not a new tab
- Planned: Narrow broad selections without consenting to higher scopes; restored state must not provide consent.
- Implemented: Use web-only attenuation and restored-state parameters.
- Why: Browser-expanded membership can become stale, and inferred identifiers must not imply consent.
- Decision: arbiter
- Status: accepted
- Decided by: user

DEV-7 approved: web-only optional exclude_scopes, get.scopes, query.pin may only narrow or identify restored state. Never widen visibility or bypass policy.

## DEV-8: Mixed-level browser verification
- Ref: task 6; memory-ui / Every page respects the same read level
- Planned: Compare counts, labels and drill-downs at every level and width.
- Implemented: Map, entity and Packages checks passed at normal, private, confidential and back to normal at 1280px and 390px. Native Chromium duplication also passed.
- Why: Earlier coverage stopped short of all drill-downs.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

RULING DEV-8: (Accept partial browser coverage) The mixed-level matrix at `web/ui/e2e/shell.spec.ts:210` establishes meaningful partial coverage. Keep Step 6 unchecked until Map, entity and Packages counts, labels and drill-downs are verified at every level on desktop and phone.

## DEV-13: Step 6 web surface parity
- Ref: task 6; memory-ui / Web selection hints cannot widen a read.
- Planned: Keep Graph detail for deliberate choices without broadening ID reads.
- Implemented: View narrowing, Context notices and exact confidential Graph overflow and replacement labels passed (`web/ui/e2e/graph.spec.ts:145`). `tests/ui_api.rs:304` verifies constrained get excludes the same scope. DEV-14 remains separate.
- Why: Tab-level get alone lost eligible detail.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

RULING DEV-13: (Defer remaining Graph enrichment to the next coder) Overflow and replacement reads at `web/ui/src/lib/graph/member.ts:119`, `web/ui/src/lib/graph/member.ts:181` and `web/ui/src/lib/graph/member.ts:200` still use non-consenting `byId`. Keep Step 6 unchecked until deliberate exact selections retain eligible detail without widening `get.scopes`.

## DEV-14: Graph enrichment travels with the web graph result
- Ref: task 6; memory-ui / Web detail uses the original selection (`ed89360`).
- Planned: Preserve deliberate Graph choices without widening `get.scopes`.
- Implemented: Web Graph projects `memories` from admitted nodes and overview includes record member `scope`, each within its filtered snapshot. CLI and MCP output is unchanged.
- Why: A second constrained ID read cannot hydrate deliberate choices above the tab level.
- Decision: user
- Status: accepted
- Decided by: user

RULING DEV-14: (Approve existing implementation) “The architect has approved DEV-14 without objection.” “Exact 1/2/3 raw nodes and memories; denied never counted; no second lookup; tests/ui_reads.rs tests/cli.rs tests/mcp.rs. Resolve ledger and tick amended task 6 preserving exact ed89360 wording. Do not edit design/spec.”

## DEV-9: Stop at the JSONL export boundary
- Ref: tasks 7–10; memory-sync: Select exports deliberately, Import always takes the whole file (5ad16c1)
- Planned: Originally select on both export and restore. The amendment selects on export only.
- Implemented: JSONL export and existing batch recovery verification. Subset closure and OKF publication checks remain task 8; whole-file restore remains task 9. Missing OKF source scopes fail before destination checks; an existing scope still faces ownership checks.
- Why: Preserve destination bytes on selector errors. JSONL export errors use stderr even with `--out`.
- Decision: user
- Status: accepted
- Decided by: user

“DEV-9: a missing literal scope is refused before output is touched; OKF ownership protection stays; the error precedence is recorded.”
