# Deviations

## DEV-1: CI matrix verified locally on Linux only
- Ref: tasks.md 1.3
- Planned: Verify that the GitHub Actions workflow passes on the scaffold.
- Implemented: Added the workflow and passed its commands locally on Linux; left the task unticked pending a GitHub Actions run.
- Why: This worktree cannot run the remote jobs or verify macOS, as noted in the implementation task.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The workflow matches 1.3 and its commands pass locally on Linux; tasks.md already keeps 1.3 unticked with that note until a GitHub Actions run (including macOS) is observed. No requirement or design decision is changed.

## DEV-2: Protocol mismatch fixture tests each direction
- Ref: tasks.md 2.3, memory-server / Old server after an upgrade
- Planned: Run a protocol-2 `memi stats` client against a protocol-1 `memi serve`.
- Implemented: One test sends a protocol-2 raw hello to a real protocol-1 server, then runs the real protocol-1 CLI against a test-owned socket advertising protocol 2. It asserts the wire error and close, as well as CLI exit code 2, both versions and the restart hint.
- Why: This checkout builds one protocol version; testing both directions avoids adding a protocol override to the binary.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The two halves together verify the scenario's observable outcome (server answers `protocol_mismatch` and closes; the CLI exits 2 naming both versions and `memi server restart`) without a test-only protocol knob in the binary, which the scope discipline rule favours. tasks.md 2.3 already cites DEV-2.

## DEV-3: Record scenario verification split across dependencies
- Ref: tasks.md 3.3 and 3.4
- Planned: Verify all named scenarios as part of the corresponding record task.
- Implemented: Verified 17 of 19 remember scenarios and 7 of 8 get/list scenarios; left both tasks unticked. Record creation writes a transactional event, but the CLI event test waits for the event feed. The output-ID scenario needs recall and, for full coverage, M4 export. The unconsolidated/oldest listing scenario waits for 3.8. With M1 implemented, 3.4 is verified and ticked; all M1 portions of 3.3 pass, but its export assertion is still deferred to 16.1.
- Why: The checks exercise commands implemented by later tasks or milestones; substitute checks would not verify the specified CLI behavior.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Only verification order changed. 3.4 is now verified and ticked; tasks.md keeps 3.3 unticked with a note that its export assertion waits for 16.1.

## DEV-4: Remember currently uses the default text byte limit only
- Ref: memory-records / Remember validates its input; tasks.md 3.3
- Planned: Enforce a configured maximum text size, defaulting to 256 KiB.
- Implemented: The inherited implementation enforced 256 KiB without a setting. This run adds and tests `[server] max_text_bytes`, which defaults to 256 KiB.
- Why: D16 does not name a setting; the fixed default was implemented first. The setting was added for the explicit requirement without adding other caps.
- Contradicts a requirement or design decision: yes
- Status: accepted
- Ruling: accepted. The setting is what the requirement asks for ("the configured maximum (default 256 KiB)"), so it is a requested setting under the scope rule, not an extra knob. It is file-only, read by `memi serve`, which enforces the limit, and rejects 0. D16 omitted it rather than deciding against it. D16 now lists `[server] max_text_bytes = 262144`. The `[events]` retention keys, which memory-events requires to be configurable and which the code reads, were also missing from D16 and are now listed.

## DEV-5: Consolidation event verification waits for feed reads
- Ref: tasks.md 3.8; memory-events / Consolidation event and Rejected write emits nothing
- Planned: Verify all seven scenarios when implementing consolidation.
- Implemented: Verified the five record scenarios first, then the two CLI feed scenarios in group 6. Task 3.8 is now ticked.
- Why: `memi events` is implemented in 6.1; inspecting SQLite directly would not verify the specified public behavior.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Only verification order changed; all seven 3.8 scenarios now have tests in the named files and pass, and 3.8 is ticked.

## DEV-6: Recall-specific policy scenario waits for retrieval
- Ref: tasks.md 3.10; memory-records / Disallowed scope is refused
- Planned: Exercise scope denial using `memi recall` when implementing the server policy.
- Implemented: Verified policy through listings, `get`, `remember`, and `stats`, plus the read-only scenario. Verified recall denial in group 4 and ticked 3.10.
- Why: Recall is implemented in 4.2; a stub denial in an otherwise unimplemented operation would not exercise the retrieval path.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Only verification order changed; `disallowed_scope_is_refused` now exercises `memi recall --scope global` and passes, and 3.10 is ticked.

## DEV-7: Parallel CLI writers use thread-based test drivers
- Ref: tasks.md 3.12; memory-server / Parallel writers
- Planned: Drive 400 CLI invocations from eight processes.
- Implemented: Eight synchronized Rust test threads each launch 50 separate CLI processes with distinct texts and deadlines, then verify the store count.
- Why: This exercises the same cross-process CLI/socket contention while using the bounded, portable test harness instead of spawning an additional shell per driver.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The scenario's subject is 400 concurrent `memi remember` processes; they are still separate OS processes, issued 8 at a time from synchronized drivers, and the store count is asserted. tasks.md 3.12 now notes the thread drivers.

## DEV-8: Stop-word-only recall uses recent fallback
- Ref: design D9; memory-retrieval / Empty queries return recent memories / Stop-word-only query
- Planned: The D9 pseudocode limits recent fallback to a blank query; the named scenario requires it for a non-blank stop-word-only query too.
- Implemented: Use the recent fallback when no searchable keywords survive query processing, including `the a an`.
- Why: The explicit scenario and D5's QueryMT lineage both require recent results for an empty keyword set.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: resolved by the user's decision (b) "Blank only". D9 and the requirement text stand: only a blank (empty or whitespace) query falls back to recent memories. The reviewer restricted the code to that (`src/retrieval.rs`, `recall_in_scopes`); a non-blank query whose keywords are all stop words now finds no keyword candidates and returns no results, and in hybrid mode it is no longer treated as blank (it reports the semantic signal as degraded, as other non-blank queries do). The scenario was renamed `Blank query` and now runs `memi recall --mode keyword "   "`; the test was renamed `blank_query`, also asserts that `"the a an"` returns nothing, and tasks.md 4.1 names the new scenario. The `memory-cli / Batch of reads and writes` test (`tests/cli.rs`) keeps the scenario's literal `recall "a"`, but its extra assertion that this recall finds the memory relied on the old fallback; it now asserts an empty result. Previous ruling, kept for the record: open, needs a user decision. The plan contradicts itself. D9's pseudocode and the requirement text ("no keywords left ... and is empty or whitespace") limit the recent fallback to blank queries. The scenario `Stop-word-only query` (`"the a an"`, keyword mode) requires it for a non-blank stop-word query. The code follows the scenario, which contradicts the D9 decision, so it cannot be accepted, and the reviewer may not change the specs or the design. Option (a): keep the code and amend the requirement text and D9 to "no keywords left" (also deciding whether hybrid still sends a non-blank stop-word query to the embedder in M2). Option (b): keep D9, change the scenario to a blank query, and limit the fallback in code to blank queries (a non-blank stop-word query would then return nothing in keyword mode).

## DEV-9: Watcher starts from the caller's cursor
- Ref: design D14; tasks.md 6.5
- Planned: Initialize the watcher cursor using `events --limit 1`.
- Implemented: Start from a caller-supplied cursor, or zero on a fresh store, and follow new `memory.created` events in `myapp`.
- Why: Pages are oldest-first. Using `--limit 1` would skip the oldest event rather than position the cursor at the tail.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted, with a fix. The D14 example cannot work as written, because memory-events says `events` without `since` starts at the oldest kept event. However, the coder's `cursor=${cursor:-0}` replayed every historical `memory.created` on a non-fresh store, which contradicts D14's intent ("after every 10 new memories"). The reviewer changed `docs/events.md` so that the first follow omits `--since`; `events --follow` then starts at the current tail, and a caller can still supply `cursor` to resume. `tests/docs.rs` now seeds 3 older memories and asserts that they are not counted (`cursor >= 13`). D14's example was updated to the same script.

## DEV-10: Restricted feed omits events with unverifiable cross-scope IDs
- Ref: memory-records / An access policy restricts scopes; memory-events / Events carry identifiers, not content
- Planned: Filter by the event scope; keep identifiers for all affected records.
- Implemented: Under a restricted policy, also require all affected IDs on link and supersede events to resolve to allowed scopes. If an ID was purged, omit that event under the restricted policy only.
- Why: The D8 outbox stores one scope per event. Resolving each referenced ID avoids disclosing a disallowed scope through an event originally emitted for an allowed scope.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The rule implements memory-records' "disclose nothing about that scope" for cross-scope events without changing event contents; only unrestricted feeds keep events with purged references. `next_since` still advances past omitted events in both `events` and `events.follow`. D14 now documents the rule.

## DEV-11: Default recall drops disallowed default scopes (user-decided spec change)
- Ref: memory-retrieval / Recall searches several scopes; memory-records / An access policy restricts scopes; design D9; tasks.md 4.2
- Planned: Recall without `scope` searches the default scope and `global`, and the access policy applies to each of them, so a policy that does not allow `global` made every default `memi recall "x"` fail with `permission_denied`.
- Implemented: The user chose "Drop disallowed defaults". When the caller names no scope, recall searches only the members of the implicit default set (default scope + `global`) that the policy allows. `context`, whose implicit default is the default scope alone, uses the same resolution. If the policy allows no member, the operation fails with `permission_denied` (exit 3), as an explicit disallowed scope does: the literal outcome of "the access policy SHALL apply" when nothing is left to search, and no empty answer that would hide the misconfiguration. Explicitly requested disallowed scopes still fail with `permission_denied`. The CLI used to turn a `MEMI_SCOPE` default into explicit `scopes`; it now sends it as the request's optional `default_scope` field (recall and context), so it stays implicit.
- Why: User decision on the issue flagged in the previous review.
- Contradicts a requirement or design decision: yes, before the change; the spec and design were changed by the user's decision.
- Status: accepted
- Ruling: accepted, user-decided spec change. memory-retrieval's "Recall searches several scopes" now states the rule and has the scenarios `Default recall skips disallowed defaults` and `No allowed default scope`; memory-records' access-policy requirement cross-references it; D9's recall pseudocode and its "Why" list describe it, including `context` and the CLI's `default_scope`. Tests `default_recall_skips_disallowed_defaults` (server default and `MEMI_SCOPE`, plus an explicit `global` still refused) and `no_allowed_default_scope` (recall and context) in `tests/retrieval.rs`; tasks.md 4.2 lists both scenarios.

## DEV-12: Verify embedding scenarios in dependency order
- Ref: tasks.md 7.2, 7.3 and 8.3; embedding-pipeline / Request shape, Out-of-order response, Key is redacted, model preset scenarios, 768 truncated to 256 and Model swapped behind the endpoint
- Planned: Verify the named public scenarios as part of each task using `TestServer`.
- Implemented: Verified transport and key redaction directly against the in-process fake endpoint plus CLI `config show`. Verified presets end-to-end through the worker and recall and inspected the stored 256-component vector after shutdown; 7.3 is ticked. The model-swap test verifies the worker's permanent failure with both dimensions. Worker request shape and out-of-order index mapping now pass end-to-end. 7.2 and 8.3 remain unticked pending the doctor assertions.
- Why: Group 7 precedes those public entry points, and the 8.3 model-swap scenario requires 10.2's doctor command. Component checks do not replace the public checks.
- Contradicts a requirement or design decision: no
- Status: resolved
- Resolution: `key_is_redacted` and `model_swapped_behind_the_endpoint` now verify the doctor output against a `TestServer` with the fake embedder. Both pass; 7.2 and 8.3 are ticked.
- Ruling: resolved. The deferred public checks now exist, so the plan is followed. `key_is_redacted` (`tests/embedding.rs`) has the fake endpoint echo `Bearer s3cret` in an HTTP 400 error. It asserts that neither `memi doctor` stdout nor stderr contains `s3cret`, that the endpoint check's message shows `[redacted]`, and that the endpoint received `Authorization: Bearer s3cret`. The `config show` half is unchanged. `model_swapped_behind_the_endpoint` asserts that `memi doctor` exits 3 and its `dimension` check is `fail`, with `dimension_mismatch` and `{"expected":768,"received":1024}`. Both pass, so 7.2 and 8.3 are ticked correctly. Previous ruling, kept for the record: accepted. Only the verification order changes. The 7.3 preset scenarios (`capture_templates`) and `768 truncated to 256` run through a `TestServer` with the fake embedder and pass, so 7.3 is ticked correctly. 7.2 (`Key is redacted`, which also needs `memi doctor`) and 8.3 (`Model swapped behind the endpoint`, whose doctor assertion needs 10.2) stay unticked in tasks.md with notes saying so, as for DEV-3. No requirement or design decision changes.

## DEV-13: Detect near-duplicates inside the embedding transaction
- Ref: design D7, D9 and D10; task 9.3
- Planned: Run duplicate KNN between embedding batches, with short writer transactions.
- Implemented: After inserting a batch's vectors, detect and record near-duplicates in the same writer transaction and append their events. This leaves no crash window between marking a memory embedded and recording its duplicate pairs, but KNN can extend the transaction on large scopes.
- Why: Splitting the work needs a way to resume duplicate detection after a crash. The single transaction avoids an additional persistent queue or a lost side effect. A future alternative could perform KNN against a reader snapshot and validate candidates when committing the batch.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: resolved. The code contradicted D10 ("Between batches it runs near-duplicate detection") and D7, under which a user request waits behind at most one short writer batch (about 50 ms). Each batch ran one exact KNN for every memory and chunk (up to 16 x 16) over the whole scope partition while holding the only writer, which at the 50k-memory scale of the perf target holds writes for seconds. The reviewer implemented the alternative the coder proposed, keeping its crash safety. `worker::duplicates` (`src/embed/worker.rs`) runs `similar::duplicate_candidates` on a reader snapshot after the endpoint call and before the commit: it uses the existing `nearest_for_chunks` KNN path (k = 5) for committed neighbours and an in-memory cosine for memories of the same batch, whose vectors are not committed yet. `complete` then records the pairs inside the batch's writer transaction (`similar::record_duplicates`), after re-checking that both memories are live, unexpired, in the same scope and `embedded`. A neighbour changed or purged after the snapshot is therefore skipped, and the pairs still commit atomically with the vectors, so a crash loses none. D10 now describes this. Tests: `paraphrase_flagged` (committed neighbour) and the new `near_duplicates_within_one_batch` (`tests/retrieval.rs`, both paraphrases in one endpoint request) pass.

## DEV-14: Retry limit and breaker thresholds use D10 defaults
- Ref: embedding-pipeline / Transient failures are retried and permanent failures recorded; The server tracks endpoint health; design D10 and D16
- Planned: The requirements refer to `max_attempts` and a configured breaker failure count, whereas D10 specifies fixed defaults and D16 gives no config keys for these controls.
- Implemented: Use 8 attempts, 3 consecutive failures, and a 30-second cool-down. No user-facing settings were added for these values.
- Why: Prefer the literal D10/D16 configuration and the owner's scope rule over inventing settings. The alternative is to specify file keys and defaults explicitly.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: resolved, following the DEV-4 precedent. The requirements name configured values: "retry up to `max_attempts` (default 8)" and "the configured number of consecutive failures (default 3) ... a cool-down (default 30 seconds)". D10 states only the defaults, and D16 omitted the keys rather than deciding against them. Fixed constants therefore contradicted the requirements, and these settings are requested by the spec, not extra knobs. The reviewer added the file keys `[embedding] max_attempts = 8`, `circuit_failures = 3` and `circuit_cooldown_secs = 30` (`src/config.rs`, `src/embed.rs` `Settings::resolve`, which rejects 0). The worker uses `max_attempts` and the breaker uses the other two. The defaults are unchanged, and D16 now lists the keys. Unit test `embed::tests::retry_and_circuit_limits_are_configurable`; `open_circuit_skips_the_network` still passes with the defaults.

## DEV-15: Defer import waits until import exists
- Ref: tasks.md 10.1 and 16.1; memory-cli / Writes can wait for their embeddings
- Planned: Support `--wait` on remember, update, supersede, consolidate and import.
- Implemented: All four existing write commands support `--wait`, and all six named 10.1 scenarios pass. `import --wait` is not implemented; 10.1 remains unticked.
- Why: `import` itself is assigned to 16.1, outside the authorized M2 scope. Attach waits to committed import batches when that operation is implemented rather than adding an import stub now.
- Contradicts a requirement or design decision: no. The coder answered yes, but only the order of work changes: the requirement stands unchanged and is now assigned to 16.1.
- Status: accepted
- Ruling: accepted. Like DEV-3, this defers part of a task to the task that creates its dependency. `import` does not exist before 16.1, and adding an import stub would violate the scope rule. The four existing write commands wait in the server (`src/ops/wait.rs`, `after_write`) and all six named 10.1 scenarios pass. tasks.md now says that 10.1 stays unticked until `import --wait` lands. The 16.1 entry now includes `import --wait`, reusing the existing server-side wait for committed batches, and says to tick 10.1 then.

## DEV-16: Leave commits to the orchestrator
- Ref: Task practical rules; team worktree instructions
- Planned: Commit completed task groups with conventional-commit messages.
- Implemented: Leave the changes uncommitted in the private worktree for review and merge.
- Why: The team worktree instructions explicitly prohibit committing; the orchestrator merges reviewed work.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted, but this is not a plan deviation. No requirement, design decision or task in this change asks for commits. The commit rule came from the coder's task prompt, and the orchestrator's worktree instructions override it. Nothing in tasks.md or design.md needs to change. The entry is kept only so that the DEV numbering stays stable. Future process notes of this kind belong in the coder's report, not in this ledger.
