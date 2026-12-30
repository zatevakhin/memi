# Deviations archive

## DEV-1: Verify mixed reads at the selection seam in step 1
- Ref: task 1; memory-records / Broad reads include levels up to the request and Explain an omission once
- Planned: Exercise the latest, literal/policy and overlapping/empty-page scenarios with mixed levels.
- Implemented: Disposable rows and fixture levels exercise the production selector, policy and SQL predicate, counting distinct omissions before record filters. The inventory checks actual MCP listings and registered UI operations.
- Why: Persisted levels and end-to-end warning checks belong to steps 2 and 3, avoiding a temporary protocol field or a second selector.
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

## DEV-3: Lexical candidate scores and the shared FTS corpus
- Ref: task 3; memory-records / Broad reads include levels up to the request
- Planned: Filter before ranking and candidate limits.
- Implemented: Selective reads score an eligible-only disposable FTS corpus from the same snapshot. The persisted regression failed with shared scoring and passed after the change.
- Rule: Adding or changing excluded documents must not affect eligible scores, candidate cuts, keyword or hybrid ordering, or briefing selection, budget use and truncation.
- Why: Excluded documents affected shared BM25 statistics.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

## DEV-4: Conservatively clear the Activity cache
- Ref: task 5; memory-events, A live reader follows the current scope levels; memory-ui, An open tab stays current.
- Planned: Clear newly excluded Activity and continue past skipped sequences.
- Implemented: A content-free update for a now-excluded scope clears all retained and pending rows without cursor rewind, even for description-only changes.
- Why: Enriched rows lack complete participant ownership, and updates do not distinguish description changes from level changes.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter

## DEV-5: Interrupted follow reports only delivered progress
- Ref: task 5; memory-events, Interrupted follow reports only delivered progress.
- Planned: Advance past omitted sequences and report one grouped warning on server completion.
- Implemented: Ctrl-C reports `complete: false`, `omitted: null`, and the last delivered cursor or the start, without warnings. With no `--since`, the CLI gets the starting cursor through the existing `events` operation. Server completion retains the stronger cursor and grouped warning.
- Rule: CLI tests and the event reference cover replay of skipped events beyond the delivered cursor when privacy is lowered before resuming.
- Why: Only a server completion reports skipped progress and omission counts; no protocol change is needed.
- Decision: arbiter
- Status: resolved
- Decided by: user

## DEV-6: Scoped Activity integration and reconnection
- Ref: task 6; memory-ui / From Home to a single record; An open tab stays current
- Planned: Apply and verify tab privacy for all UI content and live subscriptions, including Activity.
- Implemented: Activity and Home use the scoped Step 5 stream. Same-level reconnects retain the cursor; a tab-level change clears displayed and buffered Activity and opens an unresumed snapshot. Verified both reconnect paths with a disposable store.
- Why: Scoped delivery and reconnection depended on completing step 5.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

## DEV-7: Keep broad picker and restored-pin intent on the UI wire
- Ref: task 6; memory-ui / The picker does not turn a group into consent; A reload is not a new tab
- Planned: Narrow broad selections without consenting to higher scopes; restored state must not provide consent.
- Implemented: The optional web-only fields `exclude_scopes`, `get.scopes` and `query.pin` can only narrow a read or identify restored state, never widen visibility or bypass policy.
- Why: Browser-expanded membership can become stale, and inferred identifiers must not imply consent.
- Decision: arbiter
- Status: accepted
- Decided by: user

## DEV-8: Mixed-level browser verification
- Ref: task 6; memory-ui / Every page respects the same read level
- Planned: Compare counts, labels and drill-downs at every level and width.
- Implemented: Map, entity and Packages checks passed at normal, private, confidential and back to normal at 1280px and 390px. Native Chromium duplication also passed.
- Why: Earlier coverage stopped short of all drill-downs.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

## DEV-13: Step 6 web surface parity
- Ref: task 6; memory-ui / Web selection hints cannot widen a read.
- Planned: Keep Graph detail for deliberate choices without broadening ID reads.
- Implemented: View narrowing, Context notices and exact confidential Graph overflow and replacement labels passed (`web/ui/e2e/graph.spec.ts:145`). `tests/ui_api.rs:304` verifies constrained get excludes the same scope.
- Why: Tab-level get alone lost eligible detail.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter

## DEV-14: Graph enrichment travels with the web graph result
- Ref: task 6; memory-ui / Web detail uses the original selection
- Planned: Preserve deliberate Graph choices without widening `get.scopes`.
- Implemented: Web Graph projects `memories` from admitted nodes and overview includes record member `scope` within the same filtered snapshot, without a second lookup. CLI and MCP output is unchanged.
- Rule: Raw node and memory counts must match the one, two and three eligible records at successive privacy levels, never counting denied records.
- Why: A second constrained ID read cannot hydrate deliberate choices above the tab level.
- Decision: user
- Status: accepted
- Decided by: user

## DEV-9: Stop at the JSONL export boundary
- Ref: tasks 7–10; memory-sync / Select exports deliberately, Import always takes the whole file
- Planned: Originally select on both export and restore. The amendment selects on export only.
- Implemented: Task 7 covered JSONL export and existing batch recovery, leaving subset closure and OKF publication to task 8 and whole-file restore to task 9.
- Rule: Reject missing literal scopes before touching output or checking OKF destination ownership, and retain ownership checks for existing scopes.
- Why: Selector errors must preserve destination bytes and go to stderr even with `--out`.
- Decision: user
- Status: accepted
- Decided by: user

## DEV-10: Whole-file restore only
- Ref: tasks 7 and 9
- Planned: Select on export and import.
- Implemented: Only export selects rows.
- Why: Restore the entire supplied backup.
- Decision: user
- Status: accepted
- Decided by: user

## DEV-11: In-file ownership across batches
- Ref: task 9, A local ID is not a fallback
- Planned: Prove each dependency belongs to the partial file.
- Implemented: Journal accepted and identical skipped owners across batches and recheck them in the destination transaction.
- Why: An ID alone does not establish ownership.
- Decision: user
- Status: resolved
- Decided by: user

## DEV-12: Validate scope declarations before writing
- Ref: task 9, Missing is not normal on an existing scope
- Planned: Reject invalid declarations before writing.
- Implemented: Stage file and stdin through EOF and check inline declarations before batching.
- Why: A later declaration error must not leave earlier writes.
- Decision: user
- Status: resolved
- Decided by: user

## DEV-15: Keep the higher privacy level
- Ref: task 9, Backup and merge
- Planned: Permit covered downgrades under replace.
- Implemented: Both `skip` and `replace` retain the higher level across batches, bindings and relations, continuing without conflict and reporting `retained_privacy` when the incoming level is lower. Protected child replacements still fail closed.
- Rule: Import help and the backup guide direct deliberate downgrades to `memi maintenance describe-scope SCOPE --privacy normal`.
- Why: A batch cannot establish whole-file coverage.
- Decision: arbiter
- Status: resolved
- Decided by: architect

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
- Implemented: Both partial import modes install a new entity and its aliases atomically after checking key and alias collisions under the type's case rules, ID ownership and earlier incoming rows.
- Rule: Return `conflict` without identifying affected records if any check fails or any stored mention would resolve differently, including unresolved mentions and those in hidden or forgotten records.
- Rule: Reuse an existing entity with all its local aliases if it owns every supplied alias; otherwise return `conflict` and suggest `memi entity alias`.
- Why: Alias changes can alter mention resolution throughout the store, but unrelated data alone is not a conflict.
- Decision: arbiter
- Status: resolved
- Decided by: architect

## DEV-18: Partial replacement preserves dependencies in place
- Ref: task 9; memory-sync / Compare the destination before and after
- Planned: Apply ordinary replacement to supplied records without discarding unsupplied local history or evidence.
- Implemented: Replace current rows in place, preserving compatible history and explicit links across batches. Remove the replaced record's vectors and near-duplicate entries and queue it for embedding again. Supplied vectors follow ordinary import rules.
- Rule: Reject overlapping local history and changes to local evidence, without relying on a baseline supplied only by the restore.
- Verification: A fake embedder confirms the old text and vector disappear, the new text is retrievable by keyword and vector, and the peer record and its vectors remain unchanged (`tests/embedding.rs:871`).
- Why: Derived data can be rebuilt without losing local history or evidence.
- Decision: user
- Status: accepted
- Decided by: user

## DEV-19: Exact scope choices in failed embedding searches
- Ref: Step 6, `specs/memory-ui/spec.md:27`, `src/ui/matching.rs:248`, `web/ui/src/lib/search/searches.svelte.ts:86`.
- Planned: Exact choices include higher-level scopes locally.
- Implemented: Web-only `/failed` applies the page's `scopes` and `exclude_scopes` before counting and paging, preserving server policy and tab privacy. Search uses the same selection for details. Raw JSON tests cover exact confidential selection at normal, All, exclusions and policy denial.
- Why: Tab-only discovery dropped selected failures.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter

## DEV-20: No eligible scope returns the same error as a missing view
- Ref: task 4; `query --view`
- Planned: Return an empty page when no selected scope is bound to the view.
- Implemented: Return `not_found` before loading the definition when no scope is eligible. Missing and ineligible views give the same guidance on `--scope` and `--privacy`.
- Why: Even an empty page could disclose the view's existence and version.
- Decision: user
- Status: resolved
- Decided by: user
