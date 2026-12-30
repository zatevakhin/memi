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

## DEV-10: Whole-file restore only
- Ref: tasks 7 and 9
- Planned: Select on export and import.
- Implemented: Only export selects rows.
- Why: Restore the entire supplied backup.
- Decision: user
- Status: accepted
- Decided by: user

“DEV10 settled no selective import anywhere.”

## DEV-11: In-file ownership across batches
- Ref: task 9, A local ID is not a fallback
- Planned: Prove each dependency belongs to the partial file.
- Implemented: Journal accepted and identical skipped owners and recheck them in the destination transaction.
- Why: An ID alone does not establish ownership.
- Decision: user
- Status: resolved
- Decided by: user

“NEEDS-CODER: DEV-11 Preserve and revalidate matching in-file ownership across batches, including identical skipped replays.”

## DEV-12: Validate scope declarations before writing
- Ref: task 9, Missing is not normal on an existing scope
- Planned: Reject invalid declarations before writing.
- Implemented: Stage file and stdin through EOF and check inline declarations before batching.
- Why: A later declaration error must not leave earlier writes.
- Decision: user
- Status: resolved
- Decided by: user

“NEEDS-CODER: DEV-12 Validate all scope declarations before the first write and replace the late-conflict partial-commit expectation.”

## DEV-15: Keep the higher privacy level
- Ref: task 9, Backup and merge
- Planned: Permit covered downgrades under replace.
- Implemented: Both modes keep the higher level and report it in `retained_privacy` when the incoming level is lower. The downgrade guard is removed; protected child replacements still fail closed.
- Why: A batch cannot establish whole-file coverage.
- Decision: arbiter
- Status: resolved
- Decided by: architect

“higher level always for both modes”

> Both `skip` and `replace` keep the higher level, whatever the batches, bindings or relations. A lower incoming level is not a conflict: the import continues and reports the level it kept. So take out the downgrade logic (`apply_downgrades` and what serves only it) and the refusal. Lowering is done deliberately with `memi maintenance describe-scope SCOPE --privacy normal`; the import help and the backup guide show that command.

## DEV-16: Reject physically oversized lines during declaration staging
- Ref: task 9; memory-sync / Missing is not normal on an existing scope, Preserve the previous file and report partial progress
- Planned: Scope declaration failures precede all writes; ordinary later batch failures retain committed counts.
- Implemented: A raw line that reaches the bounded reader's limit is refused before writes because its type and declaration cannot be established within that bound. An in-limit non-declaration that fails parsing or validation during replay still reports earlier committed batches.
- Why: Staging validates declarations before any mutation without allocating an unbounded line, even from stdin.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer

## DEV-17: Aliases on new entities
- Ref: task 9, Compare the destination before and after
- Planned: Protect shared definitions and existing mentions.
- Implemented: Partial imports preflight names, identity ownership and stored mention resolution before installing a new entity with its aliases. Existing entities retain their alias sets and refuse additions.
- Why: Unrelated data does not imply a collision or a changed mention.
- Decision: arbiter
- Status: resolved
- Decided by: architect

“new aliases allowed unless colliding or changing mentions, existing entities never gain aliases”

> - A new entity with its aliases is accepted into a store in use, together or not at all, in both modes.
> - Refuse with `conflict` before any of its names is installed when a key or alias collides, an ID belongs to another entity, or a stored mention would resolve differently afterwards. That includes mentions that are unresolved today, and hidden and forgotten records, without naming them in the error. Follow the type's case rules and check earlier incoming rows too.
> - Looking only at the alias table is not enough: an alias change re-resolves entities across the whole store (src/store/entities.rs:278).
> - An existing entity never gains an alias by import: `conflict`, with `memi entity alias` as the suggestion. If all supplied aliases already belong to it, reuse it and keep its extra local ones.

## DEV-18: Partial replacement preserves dependencies in place
- Ref: task 9; memory-sync / Compare the destination before and after
- Planned: Apply ordinary replacement to supplied records without discarding unsupplied local history or evidence.
- Implemented: Replace current rows in place and preserve compatible local history and explicit links, including when supplied versions and links arrive in later batches. Fail closed for overlapping local history, existing vectors/near-duplicates and a changed evidence baseline that cannot be preserved from the local snapshot; a baseline supplied only by the restore is not used to authorize the replacement.
- Why: Retaining stored children avoids requiring a whole-file proof to replace a current record. The remaining refusals avoid invalidating unsupplied evidence or consuming a not-yet-validated child.
- Decision: user
- Status: accepted (history and evidence refusals only; rebuilding derived data remains task 9 work)
- Decided by: user

> The approved text protects unsupplied local history and evidence. Vectors and near-duplicate entries are derived from the text and can be rebuilt. So treat them as ordinary replace does: remove the replaced record's own vectors and near-duplicate entries and queue it for embedding again. Vectors supplied in the file follow their existing rules.
> - Leave other records' vectors alone.
> - Keep the other refusals in DEV-18: overlapping local history, and local evidence that would change. They follow the text.
> - Test it with the fake embedding endpoint: an embedded record with a near duplicate, changed by a partial file under `replace`; afterwards the old text and the old vector are not found, the new one is, and the other record is unchanged. It has to fail on a5bb4f6.

## DEV-20: No eligible scope returns the same error as a missing view
- Ref: task 4; `query --view`
- Planned: Return an empty page when no selected scope is bound to the view.
- Implemented: Return `not_found` before loading the definition when no scope is eligible. Missing and ineligible views give the same guidance on `--scope` and `--privacy`.
- Why: Even an empty page could disclose the view's existence and version.
- Decision: user
- Status: resolved
- Decided by: user

> Make the error helpful without giving anything away: the same text for a view that doesn't exist and for one that isn't eligible
