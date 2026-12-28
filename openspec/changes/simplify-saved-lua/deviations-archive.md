# Deviations archive

## DEV-33: Ad hoc execution recognizes a definition after its chunk returns
- Ref: design.md decision 3; tasks.md 1.2
- Planned: Both plain chunks and definition files are accepted by `lua eval`; outer `memi` calls in a definition are refused as on add.
- Implemented: Add and named calls refuse outer `memi` calls before any host work. Ad hoc evaluation cannot know the kind until the chunk returns, so it remembers the first host call and refuses a returned definition with `use memi inside run`. Existing host calls can therefore run before that refusal (including retrieval); mutations remain staged and roll back. Ad hoc outer code also initially sees plain-script `args` until its kind is known.
- Why: Matching a final return value and preventing its preceding host calls are incompatible for arbitrary Lua without an explicit mode, changing plain scripts, or otherwise changing the contract.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- RULING DEV-33: (accept deferred detection) Decision 3 explicitly determines the definition kind on return. Document that ad hoc outer calls may read data before rejection and that mutations roll back; add must retain its blocked bindings with no host access (`src/lua.rs:736`).

## DEV-34: Show uses catalog fallback and reports failures on stderr
- Ref: design.md decision 5; memory-cli, A saved file comes back as a file
- Planned: Show is a catalog read and has no output bytes on failure.
- Implemented: The CLI requests view detail first, retries as operation detail only on `not_found`, and returns a category-neutral error when both miss. It writes structured errors to stderr, including argument errors for `saved show`, and checks the final flush so a failed redirect is not reported as success. Definition detection routes a leading `{` to JSON even if that JSON is malformed.
- Why: This keeps existing catalog selector and authorization behavior without a new wire field or output contamination.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- RULING DEV-34: (accept current behavior) Catalog fallback only on `not_found`, content-based detection and stderr-only failures satisfy decisions 4 and 5 without introducing another wire field or contaminating redirected output (`src/cli.rs:2123`).

## DEV-36: Browser fixtures need Lua to install program source
- Ref: tasks.md 1.3, 1.5 and 4.3; web/ui/e2e/views.spec.ts
- Planned: Exercise the computed-view pages with both builds.
- Implemented: The browser fixture installs through `saved add` and `package apply` rather than the removed commands. The computed program scenario skips for a build without Lua and exercises the switched-off state after installation in the Lua build. Sync tests verify export, import, and byte-exact inspection without executing Lua. Production UI pages did not change this round.
- Why: The no-Lua build no longer accepts new Lua source. Browser coverage with that binary needs a fixture imported from a Lua-capable server or a checked-in portable fixture.
- Decision: arbiter
- Status: resolved (plan updated; implementation remains required under 4.3)
- Decided by: arbiter

RULING DEV-36: (restore using imported fixtures) The unconditional skip at `web/ui/e2e/views.spec.ts:179` leaves the non-Lua build untested. Import portable fixtures to exercise passive inspection and unavailable execution without changing existing test names or assertions.

## DEV-37: Red verification used the closest shared fixtures
- Ref: tasks.md 1.1–1.5; task instructions, red before green
- Planned: Run the closest failing fixture for each new behavior before implementing it.
- Implemented: Ran red before green for guarded saved add, file evaluation, the CLI add/show round-trip, and package path resolution. The migrated MCP, control parity, sync/import, and browser fixtures were added or adapted during the shared transition, not independently run red before implementation.
- Why: Those transports use the shared storage/dispatch change. Also, one combined targeted invocation included an empty package-files filter; package path resolution was subsequently verified by exact test name.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- RULING DEV-37: (accept shared red-test sequence) The reported shared failing fixtures cover the underlying behavior; independent retrospective red runs for migrated transports are unnecessary. Retain the recorded evidence limitations and require the complete verification in task 4.3.

## DEV-38: Stop after saved-definition transition
- Ref: tasks.md 2.1–4.3; coder context-warning stop rule
- Planned: Continue through limits, names, visibility, docs and Docker as budget permits; 4.2 is separate.
- Implemented: Stopped after the in-progress saved-definition transition. No limits, release benchmark, Lua-specific wire renames, schema visibility, docs migration, Docker image delta or switch checks. In particular, the pre-existing documented-program test still attempts `memi view save` until 3.3 migrates it. No protected-call implementation changes.
- Why: The context warning ended the round. The change is not merge-ready until the remaining milestones are applied and verified.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- RULING DEV-38: (accept staged handoff) Retain task 1.2 and all unfinished later milestones for subsequent rounds, including the separate protected-call review. The handoff is not merge approval; the obsolete documented command at `docs/reference/cli.md:98` remains part of task 3.3.

## DEV-41: Wire rename verified without replaying a release export
- Ref: design.md decision 6; tasks.md 3.1
- Planned: Import and run a saved-view export made by 0.3.0 itself.
- Implemented: Migrated wire names and ran the current-binary saved-view export/import fixture. That fixture does not establish historical production by 0.3.0; the release commit is available locally as `b82b7d7`. Leave 3.1 open.
- Why: The round reached its context stop before running the historical fixture. Import/export fields and record `definition_revision` were not changed.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer

## DEV-42: Stop before documentation, Docker and portable browser fixtures
- Ref: tasks.md 3.3, 4.1 and 4.3; DEV-36 ruling
- Planned: Finish the docs, measure and exercise both Docker switches, import fixtures in the no-Lua browser run, and verify both builds as a user.
- Implemented: The context warning ended implementation after visibility. The stale docs fixture and the no-Lua browser skip remain. Docker was not changed or measured. 4.2 was deliberately kept separate.
- Why: The coder stop rule permits end-of-round checks only after the current task. This handoff is not merge approval.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer

## DEV-43: End checks caught transition fixtures that still need updating
- Ref: tasks.md 2.1 and 4.3; end-of-round checks at tree `c168a7783e485952ee7966cd9d7c12ff2ce918ac`
- Planned: Both build matrices pass with new names and limits.
- Implemented: Left 2.1 unticked after the debug benchmark fixture failed reading the count response with the normal test socket's 3 s read timeout. The release count and configurable boundary passed. Other failures: docs still use obsolete commands; Lua and event fixtures expect `revision`; MCP fixtures expect `revision` and old conflict text; the protected-error test uses now-valid `limit=1`; the mutation-authority fixture expects the removed required mode; the graph fixture needs an answer override (25,134 bytes).
- Why: End checks ran after the context stop. Lua browser screenshots were inspected; no-Lua skips prevented equivalent screenshots. Full verification remains pending.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer

## DEV-35: Package source diagnostics use the request index
- Ref: memory-vocabularies, Malformed update is atomic; tasks.md 1.5
- Planned: Name the offending Lua file or definition.
- Implemented: The CLI names the actual path on file-read errors. The server reports `lua[index]` and the source line for syntax failures, and the declared name for collisions. The CLI currently forwards server diagnostics without substituting the original filename. Apply rejects `operations` including an empty map (the CLI checks before serialization drops it), even though the shared definition schema still lists it.
- Why: Clients submit source text only; the same stored definition type remains in use for package portability. Keep storage and 0.3.0 exports separate from any follow-up public schema adjustment.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter

RULING DEV-35: (Accept indexed diagnostics) `lua[index]` uniquely identifies the offending file because the CLI preserves source order (`src/package_file.rs:284`, `src/lua.rs:749`). The spec requires identification, not filename substitution; retain the existing wire format and error text.

Superseded for the CLI by the operator update: show the path as written in `lua_files`, with the line. For MCP, the index stays. See DEV-45.
- Decided by: user

## DEV-44: Lua publishing documentation runs on capable builds
- Ref: tasks.md 3.3, tests/docs.rs
- Planned: Verify every documented command; the previous publishing fixture attempted installation in both builds.
- Implemented: Run the documented Lua publishing and byte-exact show examples with Lua compiled and enabled. Run the documented ad hoc pipeline on both builds, expecting `lua_unavailable` without Lua. The no-Lua browser imports portable definitions. The sync round trip uses a Lua-capable binary with execution switched off for import; the review also imported a real export into a binary without Lua.
- Why: The documented `saved add` for a Lua file now requires Lua, and the same CLI example cannot establish a program in a no-Lua store.
- Decision: arbiter
- Status: accepted

RULING DEV-44: (Accept separate coverage) Publishing requires enabled Lua by design, so the feature gate at `tests/docs.rs:740` is appropriate. The ad hoc fixture covers both builds, and separate portable-import coverage satisfies the no-Lua requirement without duplicating fixtures or changing assertions.

- Decided by: arbiter

## DEV-45: Report the original package Lua path in the CLI
- Ref: memory-vocabularies, Malformed update is atomic; tasks.md 1.5; supersedes DEV-35 for CLI source errors
- Planned: Identify the offending file or definition and its line where applicable. DEV-35 previously accepted indexed diagnostics in the CLI.
- Implemented: Keep the original `lua_files` strings in order in the CLI and replace a leading `lua[index]:` in the reply with the matching path. The message's line and error details are preserved. MCP and control still report indices; duplicate-definition errors still identify the definition. The existing CLI package fixture tests the second file and its original `./broken.lua` spelling.
- Why: The path is actionable for the CLI user and does not have to travel over the wire.
- Decision: user
- Status: accepted
- Decided by: user ("No wire changes; operator supersedes DEV35.")

## DEV-46: Explain saved name and version conflicts
- Ref: knowledge-query, One command saves views and operations; tasks.md 1.3
- Planned: Require the current version and report it on conflict.
- Implemented: On add without an expected version, name the existing definition and render the concrete `--expected-version` replacement command option. For a wrong version, retain the previous wording and append the current number. Keep `conflict` and `details.version`; the existing MCP check verifies those without matching the prose.
- Why: A create-only attempt against an existing name is not evidence that the definition changed.
- Decision: user
- Status: accepted
- Decided by: user ("`saved add` names the existing definition and gives the exact `--expected-version N` to replace it.")

## DEV-47: List the allowed keys for an unknown Lua definition key
- Ref: luau-runtime, Mistakes in the table are named; design.md, Rules of the file
- Planned: Reject unexpected keys by name and say what is expected.
- Implemented: List `type`, `name`, `description`, `parameters` and `run` alongside the unknown key. No wording test added.
- Why: A file author can correct a typo without looking up the schema.
- Decision: user
- Status: accepted
- Decided by: user ("Unknown Lua keys list the five allowed keys.")

## DEV-48: Show a Lua example in saved-add help
- Ref: memory-cli, One command for saved files; design.md, Rules of the file
- Planned: Accept a self-describing Lua file or JSON view; use ordinary Lua syntax in help examples.
- Implemented: Show one minimal Lua view file in `saved add --help` and describe `--expected-version` in one line. No wording test added.
- Why: The help now explains the input and the replacement option without requiring a documentation lookup.
- Decision: user
- Status: accepted
- Decided by: user ("`saved add --help` explains `--expected-version` and shows a minimal Lua file.")

## DEV-49: Distinguish no Lua support from a disabled runtime
- Ref: luau-runtime, Execution is optional twice; tasks.md 3.2
- Planned: Distinguish the two states in status and reject execution with `lua_unavailable` in either.
- Implemented: All `lua_unavailable` errors use a shared message helper that distinguishes the server build lacking Lua from the configuration switching it off, and gives `[lua] enabled = true` for the latter. The code, exit status, availability checks and tool visibility are unchanged. No wording test added.
- Why: Only a Lua-capable server can be fixed by changing the setting.
- Decision: user
- Status: accepted
- Decided by: user ("`lua_unavailable` distinguishes a build without Lua from a server with Lua switched off. Only the latter suggests `[lua] enabled = true`.")

## DEV-39: Answer size beyond the measurement counter
- Ref: design.md decision 8; tasks.md 2.2
- Planned: State the real JSON size of an oversized answer.
- Implemented: Measure JSON exactly through the 128-bit counter range, without materializing oversized shared tables. For a table graph whose expanded size reaches the counter maximum, report that value as a lower bound and refuse the answer.
- Why: Reused Lua tables can represent output much larger than physical memory; the counter must not wrap or grow without bound.
- Decision: user
- Status: accepted
- Decided by: user ("A counter up to `u128::MAX` is exact for every answer that can exist in practice. No further work.")

## DEV-40: Shared request timeout still has its ordinary message
- Ref: design.md Limits and their errors; tasks.md 2.3
- Planned: State the time limit's value as well as which limit was reached.
- Implemented: Lua resource errors identify their limits and give advice. Elapsed time uses the shared `timeout` error ("request deadline elapsed"). The design table and task 2.3 now distinguish the two.
- Why: The outer transport can time out before the runtime reports its result. The deadline is unchanged.
- Decision: user
- Status: accepted
- Decided by: user ("Keep the shared timeout message. Fix the sentence instead: in the limits table of `design.md`, time is no longer in the row that names its value; say that it gives the ordinary timeout error of every request. Adjust task 2.3 to that and tick it.")
- Follow-up verification: Added assertions for source size, host data, host calls, host mutations, execution interrupts, VM memory and view nesting. The shared deadline error was not changed.

## Task 2.1 release measurement (no deviation)

- `cargo test --release --features lua --target-dir target/lua-release --test lua -- lua_count_a_whole_store lua_query_latest_ten_of_many lua_row_budget_boundary --nocapture`: 4 passed.
- 10,000 rows with 2,048-byte text each: 0.823 s wall time for the count request; server peak RSS 32,024 KiB (`VmHWM`, process lifetime through that response, including seeding). The default 30 s deadline was unchanged.
