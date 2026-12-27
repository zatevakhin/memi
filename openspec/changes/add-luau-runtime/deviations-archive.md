# Deviations archive

## DEV-6: A literal JSON object can become a number before script execution
- Ref: tasks 1.5 and 1.6; A script returns one JSON value
- Planned: Preserve JSON object shapes and reject lossy conversions before commit.
- Implemented: Distinguish literal keys from number tokens in CLI, control, MCP, record reads, snapshots and JSONL transfer. Regression cases cover nested objects alongside genuine numbers and protected rollback.
- Why: With arbitrary precision, decoding directly into `Value` could interpret a literal `$serde_json::private::Number` object as a number before execution.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter
- RULING DEV-6: (Preserve literal keys) Preserve literal JSON keys throughout transport decoding and storage while retaining numeric precision. Direct `Value` decoding at `src/cli.rs:832` and `src/protocol.rs:133` loses object identity before Luau conversion; reserving the synthetic key would change the JSON contract.

## DEV-7: Pre-decoding changes some malformed-input diagnostics
- Ref: task 1.6; `src/cli.rs:1867`, `src/mcp.rs:391`
- Planned: Preserve the existing transport and write contracts while retaining literal keys and numeric precision.
- Implemented: Restore typed validation of the original write field stream, protecting literal keys without collapsing duplicates. Defer MCP body processing until rmcp validates media headers. Duplicate scopes fail without committing; invalid media headers still take precedence over body size.
- Why: Pre-decoding could accept an ambiguous write and return 413 instead of 406 or 415. Restoring the previous behavior requires no contract change.
- Decision: reviewer
- Status: resolved
- Decided by: reviewer

## DEV-2: Protected-call error objects differ from native Luau
- Ref: design, Runtime and transaction boundary; tasks 1.2 and 1.4
- Planned: Use ordinary Luau `error` and `assert`; fatal failures must escape protected calls.
- Implemented: Monitored calls now keep the original Luau values on the VM stack and preserve typed host errors readable with `tostring`. Fatal VM and host errors still abort outside protected calls. Task 1.4 verifies the correction.
- Why: Unmonitored protected calls can hide allocator failure.
- Decision: user
- Status: resolved
- Decided by: user
- Operator ruling under the design: **preserve native Luau error values.** `pcall` and `xpcall` return exactly what the script raised (string, table or other value), as in ordinary Luau. The design asks for ordinary `error`/`assert`. Keep the fatal cases outside the reach of the script: memory, time, budget and cancellation limits, and failed mutations, still end the whole invocation even when caught. A failed host call that is not fatal should give the script an error that it can read, with memi's error code in it.

## DEV-1: Split writer-bound verification across dependent tasks
- Ref: tasks 1.2 and 2.3; Bounded failure releases the writer
- Planned: Exercise repeated failures, protected calls and cancellation against a writer in 1.2.
- Implemented: Verified row and mutation limits, protected failures, cancellation and conversion failures after staging, rollback and subsequent writer access with 2.3.
- Why: Staged records and links were unavailable at the scaffold milestone.
- Decision: arbiter
- Status: resolved
- RULING DEV-1: (Defer until 2.3) Keep task 1.2 open. The writer scaffold returns empty changes at `src/lua.rs:155`, so existing tests cannot establish rollback after staged mutations.
- AMEND tasks.md DEV-1: Note for 1.2: Verify row-budget boundaries with 2.1 and mutation-budget boundaries, cancellation and conversion failures after staged changes with 2.3. Require red then green for each behavior, complete rollback and immediate subsequent writer access before checking off 1.2.
- Decided by: arbiter

## DEV-3: Control fixture added after the CLI red run
- Ref: task 1.3; Source errors are actionable
- Planned: Extend the closest fixtures red before green.
- Implemented: All five control error cases ran red against pre-Luau dispatch, then green with the implementation.
- Why: The control fixture initially ran only after dispatch existed.
- Decision: arbiter
- Status: resolved
- RULING DEV-3: (Require retrospective red verification) The CLI fixture at `tests/cli.rs:820` does not cover every direct-control behavior at `tests/protocol.rs:461`, notably path rejection and explicit null parameters. The user's per-behavior red-before-green requirement precludes accepting green-only coverage.
- AMEND tasks.md DEV-3: - [ ] 1.3 Add CLI/registry inputs and diagnostics. Verify An expression is not an installation and Source errors are actionable in `tests/cli.rs` and `tests/protocol.rs`, including absence of source in logs. Demonstrate red against the pre-implementation behavior followed by green against the implementation for each previously green-only control behavior before checking off this task.
- Decided by: arbiter

## DEV-4: Passive-read task stopped after scoped ID and graph bindings
- Ref: task 2.1; Use one passive snapshot and existing data shapes
- Planned: Adapt all passive reads and verify query and declarative-view iteration during concurrent changes.
- Implemented: Completed catalog, exact query and view bindings, row limits and concurrent snapshot tests, including graph and usage fixtures.
- Why: The earlier round stopped at the context warning.
- Decision: arbiter
- Status: resolved
- RULING DEV-4: (Accept partial handoff) Keep task 2.1 open. `src/lua.rs:349` registers only get, history, graph and stats; the remaining bindings, row limits, concurrent iteration and cross-fixture verification remain required in subsequent work.
- Decided by: arbiter

## DEV-5: Integer overflow loses its original JSON representation
- Ref: tasks 1.2 and 1.5; `src/lua.rs:1098`; `tests/lua.rs:681`
- Planned: Preserve finite numbers and reject lossy integer input before commit.
- Implemented: Arbitrary-precision JSON replaces the provisional magnitude guard. The bridge checks exact integer representability and latches host conversion failures. Focused tests passed on `215c0ef75ec46ea06d19265c9f8d9ac74e900b30`, including protected rollback. See DEV-6 for a separate object-key collision.
- Why: Decoding overflowing integer tokens as doubles lost their original digits.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter
- RULING DEV-5: (preserve original JSON number representations across transports) The guard at `src/lua.rs:1099` rejects legitimate finite floats such as `1e30`, contrary to the approved conversion contract. Preserve numeric representations internally without changing wire shapes, accepting finite floats while rejecting integers that cannot round-trip exactly before commit.
