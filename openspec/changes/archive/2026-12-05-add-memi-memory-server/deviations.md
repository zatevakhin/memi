# Deviations

## DEV-1: CI matrix verified locally on Linux only
- Ref: tasks.md 1.3
- Planned: Verify that the GitHub Actions workflow passes on the scaffold.
- Implemented: Added the workflow and passed its commands locally on Linux; left the task unticked pending a GitHub Actions run.
- Why: This worktree cannot run the remote jobs or verify macOS, as noted in the implementation task.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: accepted. The workflow matches 1.3 and its commands pass locally on Linux; tasks.md already keeps 1.3 unticked with that note until a GitHub Actions run (including macOS) is observed. No requirement or design decision is changed.
- Resolution: DEV-24 replaces the hosted matrix requirement with local verification and Ubuntu-only CI.
- Ruling (CI reduction review): resolved. By the user's decision applied in DEV-24, 1.3 now requires only that its three commands pass locally, with no hosted or macOS run; they pass (318 passed, 0 failed, 5 ignored) and 1.3 is ticked, so the pending-Actions gap this entry recorded no longer exists. The earlier ruling above is superseded.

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
- Status: resolved
- Resolution: M4 added the export assertion to `outputs_carry_no_row_identifiers`; it passes and 3.3 is ticked.
- Ruling: resolved. The deferred check now exists, so the plan is followed: `outputs_carry_no_row_identifiers` (`tests/records.rs`) also reads `memi export` (`exported_memory`) and asserts that the exported memory carries only its public ID; it passes in the full `cargo test --features test-hooks` run, and 3.3 is ticked correctly. Export builds memory, version and link records from public IDs only (`write_export`, `src/ops/transfer.rs`). Previous ruling, kept for the record: accepted. Only verification order changed. 3.4 is now verified and ticked; tasks.md keeps 3.3 unticked with a note that its export assertion waits for 16.1.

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
- Why: The explicit scenario and D5's upstream lineage both require recent results for an empty keyword set.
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
- Status: resolved
- Resolution: `import --wait` now observes committed batches server-side through `src/ops/wait.rs`; 10.1 is ticked after verification.
- Ruling: resolved. `import --wait` exists: the CLI sends `wait_ms` with each batch, and the server waits on that batch's committed live IDs through `wait::after_import`, the same `observe` path as the other writes, reporting `embedding_failed` with recovery data like them. `different_model_re_embeds` (`tests/sync.rs`) checks it with reused vectors (`embedded` 1 and no endpoint request) and with re-embedding at another dimension (`embedded` 1 after the wait). The plan is followed and 10.1 is ticked correctly. Previous ruling, kept for the record: accepted. Like DEV-3, this defers part of a task to the task that creates its dependency. `import` does not exist before 16.1, and adding an import stub would violate the scope rule. The four existing write commands wait in the server (`src/ops/wait.rs`, `after_write`) and all six named 10.1 scenarios pass. tasks.md now says that 10.1 stays unticked until `import --wait` lands. The 16.1 entry now includes `import --wait`, reusing the existing server-side wait for committed batches, and says to tick 10.1 then.

## DEV-16: Leave commits to the orchestrator
- Ref: Task practical rules; team worktree instructions
- Planned: Commit completed task groups with conventional-commit messages.
- Implemented: Leave the changes uncommitted in the private worktree for review and merge.
- Why: The team worktree instructions explicitly prohibit committing; the orchestrator merges reviewed work.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted, but this is not a plan deviation. No requirement, design decision or task in this change asks for commits. The commit rule came from the coder's task prompt, and the orchestrator's worktree instructions override it. Nothing in tasks.md or design.md needs to change. The entry is kept only so that the DEV numbering stays stable. Future process notes of this kind belong in the coder's report, not in this ledger.

## DEV-17: Embedding waits treat disabled as terminal
- Ref: memory-cli / Writes can wait for their embeddings and The wait command observes background embedding; design.md D10; task 10.1
- Planned: Wait for `embedded` or `failed`, otherwise wait until the timeout.
- Implemented: A wait completes once no requested memory is pending. With no embedding endpoint, the wait succeeds immediately and reports `disabled`.
- Why: The user decided not to wait for work the server cannot schedule.
- Contradicts a requirement or design decision: yes (the prior requirement; amended by user decision)
- Status: accepted
- Ruling: accepted, applying the user's decision. The amended requirements in `specs/memory-cli/spec.md` (Writes can wait for their embeddings; The wait command observes background embedding) list `disabled` as a final state, and the new scenario Wait with embeddings disabled covers both `remember --wait` and `wait --ids`. design.md D10 records it. `observe` in `src/ops/wait.rs` completes once no requested memory is `pending`; `memory_wait` uses the same path. Tests `wait_with_embeddings_disabled` (`tests/cli.rs`) and `no_embedding_endpoint` (`tests/mcp.rs`) pass. 10.1 lists the scenario and stays unticked only for `import --wait` (DEV-15).

## DEV-18: Restart requires an unavailable bearer credential
- Ref: design.md D4; task 12.3
- Planned: Reuse the running server's options on `server restart` without new options.
- Implemented: Reuse the non-secret options. If the previous TCP listener required a bearer token and the restart would need a flag-only token or has no effective token, refuse before stopping the existing server. A caller may resupply `--mcp-token`; environment and file tokens can also be reused from their original sources.
- Why: Status must not expose the token, and silently restarting without it would expose the TCP listener. The alternative is a private credential handoff between server processes, which is not part of the current lifecycle protocol.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: resolved by the user's decision (a) Keep refusal. The behaviour stays: if the running server's bearer token came only from a flag, `memi server restart` without `--mcp-token` exits 1 with `invalid_argument` before stopping anything and leaves the old server running; tokens from `MEMI_MCP_TOKEN` or `mcp_token` are read again from their sources. The plan now says so: memory-server / Stop and restart are graceful and verified reuses the previous options except a flag-only bearer token, which must be supplied again, and the new requirement memory-server / Restart needs a flag-only token again states the refusal, with the scenario Restart refuses to drop flag token; design.md D4 (`memi server restart`) says the same. memory-mcp states nothing about restart and is unchanged. The test `restart_refuses_to_drop_flag_token` (`tests/lifecycle.rs`) covers the scenario and now also checks that the restarted TCP listener refuses a wrong token and accepts the resupplied one; `detached_server_token_stays_off_the_command_line` checks the same refusal for a server started by `memi server start`, with an unrelated `MEMI_MCP_TOKEN` in the caller's environment. The command-line exposure noted in the earlier ruling is fixed by DEV-20. 12.3 is ticked.

## DEV-19: MCP inline transfer and source sync wait for M4 operations
- Ref: task 13.2; memory-mcp / Transfers over MCP are inline; tasks 15.1 and 16.1
- Planned: Publish and test `memory_export`, `memory_import` and `memory_sources` in M3, including the 5 MiB inline JSONL limit and the absolute-path check.
- Implemented: Catalog parity covers the operations available through M3. The missing tools and the Inline export and Relative path refused scenarios are deferred; 13.2 remains unticked.
- Why: The catalog's export, import and sources operations do not exist until M4, which this work was explicitly asked not to start. Add the MCP adapters and their tests alongside the M4 operations rather than shipping stubs or duplicate implementations.
- Contradicts a requirement or design decision: no. The coder answered yes, but only the order of work changes. memory-mcp / Transfers over MCP are inline stands unchanged and is now assigned to tasks 15.1 and 16.1.
- Status: resolved
- Resolution: Admin tools `memory_sources`, `memory_export` and `memory_import` now exist and pass the new scenarios and catalog parity; 13.2 is ticked.
- Ruling: resolved. The three admin tools exist (`src/mcp.rs`): `tools()` keeps the streamed `export` in the catalog-derived tool list, `memory_export` returns `structuredContent.jsonl` and fails with `invalid_argument` beyond 5 MiB (`inline_export`), `memory_import` takes `jsonl`, refuses more than 5 MiB, and commits through the same 1,000-record batches as the CLI, and `memory_sources` `sync` refuses a relative path with "source directory path must be absolute" (`sources::sync`). `relative_path_refused`, `inline_export` (which also checks the 5 MiB import refusal and that nothing is written to disk) and `parity_check` pass, so 13.2 is ticked correctly. Previous ruling, kept for the record: accepted, following the precedent of DEV-3 and DEV-15: the part of a task that depends on an operation moves to the task that creates that operation. `export`, `import` and `sources` are not in the catalog before M4, and MCP stubs would break the scope rule. Tools are built from `ops::CATALOG` (`tools()` in `src/mcp.rs`), and the parity check compares the `admin` tool list with the catalog, so the new operations need only their inline adapters. tasks.md now lists `memory_sources` with Relative path refused under 15.1, and `memory_export` and `memory_import` with Inline export under 16.1. 16.1 also notes that the catalog's `streaming` filter must not drop a streamed `export` from MCP, and says to tick 13.2 when both tasks are done. The other eight 13.2 scenarios pass.

## DEV-20: Detached server receives a flag token through its environment
- Ref: memory-server / A detached server gets a flag token through its environment (new); design.md D4 (`memi server start`); task 12.3
- Planned: `memi server start` runs `memi serve` with the options it was given, so `--mcp-token` went on the detached server's command line (`--mcp-token=…`), where other local users can read it.
- Implemented: User decision "Pass via env". `lifecycle::start_with_token` (used by `server start` and `server restart`) no longer puts the token on the child's argv; it sets `MEMI_MCP_TOKEN` to the token and `MEMI_MCP_TOKEN_FROM_FLAG=1` in the child's environment, and removes the marker when no flag token is given. `Config::load` treats an environment token with that marker as a flag token, so the server still reports the source `flag` and the DEV-18 restart refusal still applies. Foreground `memi serve --mcp-token` is unchanged.
- Why: The user decided to keep the token off process listings for detached servers.
- Contradicts a requirement or design decision: no; the user decided it, and the start requirement and D4 now describe it.
- Status: accepted
- Ruling: accepted, applying the user's decision. The new requirement memory-server / A detached server gets a flag token through its environment requires the environment handoff and the `flag` source, with the scenario Detached server token stays off the command line; design.md D4 describes `MEMI_MCP_TOKEN_FROM_FLAG`, and docs/mcp.md mentions the handoff. Test `detached_server_token_stays_off_the_command_line` (`tests/lifecycle.rs`) reads the server's command line (`/proc/<pid>/cmdline` on Linux, `ps -o args=` elsewhere) after `server start` and after `server restart --mcp-token`, and checks that it holds no token, that the flag token beats a caller's `MEMI_MCP_TOKEN` and is enforced on TCP, and that restart without `--mcp-token` still refuses. The token remains in the child's environment, which only the same user (and root) can read.

## DEV-21: Preserve potentially present documents on incomplete scans
- Ref: memory-sync / Removed and disabled documents are deactivated; Invalid documents are reported without stopping the sync; task 15.1
- Planned: Deactivate missing keys and skip unreadable or broken documents during the same sync.
- Implemented: When a scan cannot determine a document's key or read a subtree, it still reconciles identifiable valid documents and explicit disables, but defers `removed` deactivations for that sync. The walk does not follow descendant symlinks outside or inside the source tree.
- Why: D8 stores document keys, not paths, and frontmatter may override the path-derived ID. An incomplete scan cannot distinguish absent keys from broken documents' keys. The alternative is to add durable path-to-key tracking and reconcile ambiguous renames separately. Not following symlinks keeps recursive traversal confined to the source directory and avoids cycles.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: resolved by the user's decision (a) Amend spec, with no code change; the symlink half was resolved by the reviewer earlier. memory-sync / Removed and disabled documents are deactivated now defers to the new requirement memory-sync / Removals wait for a complete scan (split out to keep requirements short), which says that a sync that skipped a document whose key is unknown, because the document (or a directory holding it) could not be read or parsed, deactivates nothing as `removed` in that run, still deactivates `enabled: false` documents, and still reports the broken file in its diagnostics and exit status. The new scenario Broken file defers removals, listed under 15.1, is covered by `broken_file_defers_removals` (`tests/sync.rs`): with a deleted document, a disabled one and an unparseable one, the sync exits 3, lists the error diagnostic for the broken file, deactivates only the disabled document, keeps the deleted document's memory live, and the next clean sync deactivates it as `removed`. design.md D15 states nothing about this case and is unchanged. Earlier ruling, kept for the record: open, needs a user decision; the symlink half is resolved. (1) Symlinks: the requirement covers "each `*.md` file under `<dir>`, recursively", and nothing in the specs or design asks to confine the walk. Dotfile managers (home-manager, stow) install `~/.agents/memories` documents as links, so skipping them silently would leave those documents unsynced and deactivate their memories as `removed`. The server reads only what its own user can, and an MCP caller can already name any absolute path, so following links widens nothing. The reviewer changed the walk (`Scan::read`, `src/ops/sources.rs`) to follow linked files and directories, to walk each real directory once (canonical paths), which prevents cycles, and to ignore a dangling link that is not a `*.md` document. Test `linked_documents_are_synced` (`tests/sync.rs`, Unix) covers a linked document, a linked directory, a link back to the root and a dangling link. (2) Deferral: the requirement says sync SHALL deactivate each managed memory "whose document is missing". With one unreadable or unparseable file in the directory, the code deactivates no missing document at all, so a genuinely deleted file stays live until the broken file is fixed. The sync still lists the error diagnostic and exits 3. The coder's reason holds: D8 stores keys, not paths, and a frontmatter `id` can override the path-derived key, so the broken file's key is unknown. Any choice either contradicts the deactivation requirement or deactivates a document that is present but broken, which the invalid-document requirement only says to skip. Options: (a) keep the code and amend memory-sync / Removed and disabled documents are deactivated to say that a sync that skipped a document whose key it could not determine deactivates nothing as `removed`, and reports that in the result (the reviewer's recommendation; conservative and reversible on the next clean sync); (b) deactivate every missing key anyway; the broken file's memory may then be deactivated as `removed` until the file is fixed (reactivation keeps its ID); (c) protect only the broken file's path-derived key; a broken file whose frontmatter `id` differs from its path would still be deactivated; (d) store each document's relative path (a D8 schema change) so that only the broken file's own memory is kept.

## DEV-22: Import queues live memories for embedding
- Ref: memory-sync / Imported vectors are reused only for the same configuration; design D10 and D15; task 16.1
- Planned: Queue every imported memory whose vectors cannot be reused as pending.
- Implemented: Queue live memories without reusable vectors when an embedding endpoint is configured. Non-live memories without reusable vectors do not participate in `import --wait`; the existing restore and sync paths can queue them if they return to use.
- Why: The worker takes only live, unexpired memories. Marking other memories pending would advertise work the worker will not perform and make `import --wait` time out. The alternative is broadening the worker to embed non-live memories, or amending the import requirement to say live memories.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: resolved by the user's decision (a) Amend spec, with no code change. memory-sync / Imported vectors are reused only for the same configuration now says that every other imported live memory is queued for embedding as `pending`, as D10's re-embedding reset does, and that a memory imported in another state is queued when it becomes live again (restore or reactivation). The import code queues exactly the imported live memories (`Batch`, `src/ops/transfer/import.rs`), and `different_model_re_embeds` (`tests/sync.rs`) covers the scenario. design.md D10 and D15 already agree and are unchanged. Earlier ruling, kept for the record: open, needs a user decision. The code follows the rest of the design: D10's reset queues only live memories (`queue_missing`), the worker claims only live, unexpired ones, restore queues a memory when it becomes live again (`changes::transition`), and sync reactivation re-queues (`sources.rs`). But memory-sync / Imported vectors are reused only for the same configuration says "Every other imported memory SHALL be queued for embedding as `pending`", which includes superseded, invalidated, inactive and forgotten memories, so the reviewer cannot accept it. Its scenario (`Different model re-embeds`) only imports live memories and passes. Options: (a) amend the requirement to "every other imported live memory", matching D10's reset and the restore path (the reviewer's recommendation; no code change); (b) queue every imported memory and extend the worker and `wait` to embed non-live memories, which also changes D10's reset to match.

## DEV-23: Import dependencies can cross a commit boundary
- Ref: memory-sync / Import restores an export; design D11; task 16.1
- Planned: Skip existing IDs to make replay after interruption safe while restoring the portable records.
- Implemented: A later batch can contain a version or vector for a memory restored by an earlier batch. If interruption falls between them, a skip-mode replay will skip those dependencies together with the existing memory ID. `--on-conflict replace` restores them. Same-configuration vectors in a later batch may also arrive after an embedding request has started.
- Why: Batches are bounded to 1,000 records and to the wire frame limit, and the portable stream does not require bounded per-memory groups. An alternative is an explicit dependency/resume contract, or bounded atomic groups plus a separate policy for histories larger than one batch.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: resolved. Each batch is one transaction, but a memory and its version and vector records can fall into different batches, and a skip-mode rerun skipped those dependencies with the memory, so D11's "Skip-on-conflict makes a rerun after an interruption safe" did not hold. The reviewer fixed it in `Batch` (`src/ops/transfer/import.rs`) without changing the batching: a skipped memory whose stored `version`, `updated_at` and text hash equal the imported record (that is, one committed by an earlier run of the same export) still counts as skipped, but is no longer excluded, so its later version records are inserted (`ON CONFLICT DO NOTHING`) and its vectors are stored as for a new memory. A memory changed locally since then is still skipped together with its dependencies. A vectors record whose memory is already `embedded` with the same input fingerprint is now a no-op, so a rerun keeps the stored vectors and near-duplicate pairs instead of rewriting them. The worker race is covered: the worker commits only rows still `pending` with its fingerprint, so imported vectors win over an in-flight request. Test `skip_replay_restores_versions_and_vectors` (`tests/sync.rs`) imports only the memory record, as the first batch of an interrupted run would, then reruns the full export with vectors while the worker's request is in flight. It asserts that the version and vectors are restored, that the two exports are equal, and that a third run changes nothing. The test fails without the fix (no version restored).

## DEV-24: Limit CI to basic checks on Ubuntu
- Ref: tasks.md 1.3 and 17.5; design.md D18; proposal.md Impact
- Planned: Run Cargo format, Clippy and tests on Ubuntu and macOS and `nix build` on Ubuntu in GitHub Actions; verify the matrix on a pull request.
- Implemented: Run only Cargo format, Clippy and tests on Ubuntu in GitHub Actions. Verify those commands and the Nix, parity, OpenSpec and scenario checks locally. Linux and macOS remain supported targets.
- Why: The user decided to keep CI to basic formatting, Clippy and tests, without macOS CI or a hosted matrix as a completion requirement.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. It implements the user's decision ("just basic format, clippy, tests", no macOS CI). No spec requirement covers CI, and `openspec/config.yaml` still names Linux and macOS as targets; proposal Impact, D18, 1.3 and 17.5 agree with `.github/workflows/ci.yml` and keep macOS supported. The workflow runs on a plain `ubuntu-latest` runner: Rust 1.100.1 there matches the devShell toolchain, and the only non-ignored tests needing a tool the devShell adds are the two `jq` doc tests, which pass because the runner image ships `jq`. The reviewer recorded that dependency in D18 and in the 1.3 note.

## DEV-25: Concise MCP tool metadata and opt-in output schemas (user-decided spec change)
- Ref: memory-mcp / Tool results are structured with a text rendering; design D13/D16; tasks.md 13.1 and 13.2
- Planned: Always advertise an `outputSchema` on every MCP tool.
- Implemented: Describe each tool and its input properties. Advertise `outputSchema` only with `[mcp] output_schema = true`; successful calls still return `structuredContent` and a text block.
- Why: The user chose to keep output schemas available but off by default because clients can append them to tool descriptions.
- Contradicts a requirement or design decision: yes, before the user-decided spec change
- Status: accepted
- Ruling: accepted, applying the user's decision ("disable it in memi by default, instead of dropping it"). memory-mcp's "Tool results are structured with a text rendering" now makes `outputSchema` opt-in and adds the scenario `Output schema is opt-in`; the new requirement "Tools describe their purpose and inputs" has the scenario `Tools describe themselves`; tasks 13.1/13.2 name the tests `tools_describe_themselves` and `output_schema_is_opt_in`; D13 and the D16 sample configuration describe `[mcp] output_schema`, and `memi config show` reports `mcp_output_schema` with its source. The only new setting is that key; no flag or environment variable was added. The reviewer shortened the tool descriptions (2,228 to 1,654 characters), corrected `memory_remember` (a duplicate returns the existing record) and `memory_restore` (undoes forget or invalidate), dropped the `$schema` URI and type titles from input schemas, and merged `memory_link`'s identical add/remove branches into an `action` enum; D13 records the schema trimming.
