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
