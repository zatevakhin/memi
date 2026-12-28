# Deviations archive

## DEV-8: Transfer and nested invocation verification stopped short
- Ref: tasks 1.4 and 2.2
- Planned: Transfer schema 4 across builds, invoke restored operations and verify nested cancellation and embedding restrictions.
- Implemented: Disabled-build export and enabled-build import preserve local and package definitions. Explicit invocation writes both. Nested cancellation rolls back and releases the writer; the fake endpoint receives no mutation retrieval.
- Why: The preceding round deferred these checks. Both tasks are now verified.
- Decision: arbiter
- Status: resolved
- Decided by: arbiter
- Ruling: (Defer to tasks 1.4 and 2.2) Both tasks remain unchecked and retain the outstanding verification requirements. Require cross-build transfer and explicit restored-operation invocation before closing 1.4, and nested cancellation and fake embedding endpoint verification before closing 2.2.

## DEV-9: Nested mutation names resolve to denial callbacks
- Ref: design choice 4; No budget reset or authority escalation
- Planned: Children receive read-only bindings, and protected writes cannot let the parent commit.
- Implemented: Nested environments expose denial-only `memi.write` and `memi.link` callbacks. Calling them marks the enclosing invocation failed even under `pcall`. They do not expose any mutation implementation to the child.
- Why: An absent function fails inside `pcall` without notifying the request, which could let a writing parent commit its preceding edits.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- Ruling: (Accept denial-only callbacks) The child has `mutation: false` and shares the fatal error state (`src/lua.rs:839`); the callbacks reject mutations before dispatch and enforce rollback even under `pcall` (`src/lua.rs:631`). This satisfies the read-only authority requirement without requiring absent bindings.

## DEV-10: Existing fixtures cover some scenarios outside the named files
- Ref: tasks 1.1, 1.3 and 2.1
- Planned: Exercise the named scenarios in `tests/vocab.rs`, `tests/records.rs`, `tests/protocol.rs`, `tests/events.rs` and `tests/lua.rs`.
- Implemented: Reused the typed starter-package regression in `tests/typed.rs` for entity alternatives. Added local reuse, wildcard refusal, and computed wire coverage through the control socket in `tests/lua.rs` instead of duplicating that request pipeline in `tests/records.rs` and `tests/protocol.rs`.
- Why: The closest existing fixtures cover the same behavior; the new socket cases exercise the actual wire response.
- Decision: reviewer
- Status: accepted
- Decided by: reviewer

## DEV-11: Protected invalid view calls fail before the call budget
- Ref: task 2.2; inherited `lua_rollback_protected_view_call_limit` fixture
- Planned: Failed nested invocations abort the enclosing request, even under `pcall`.
- Implemented: The inherited test that repeats malformed calls now tests rollback on one protected missing dependency; a separate nested fixture tests exhaustion using valid calls inside `pcall`.
- Why: A failed view invocation can no longer be repeated inside a successful protected loop, so malformed arguments are not a valid way to exercise the shared budget.
- Decision: user
- Status: resolved
- Decided by: user
- Operator ruling: "option 1, accept the split fixtures." `knowledge-query` requires that "A failed nested invocation SHALL abort the enclosing request, including pending writes" and the budget scenario requires the same outcome under `pcall`. "Keep the separate fixture that reaches `lua_limit` with valid calls."

## DEV-12: Keep the README unchanged
- Ref: task 3.2
- Planned: Document saved programs in README, reference docs and the skill.
- Implemented: Added saved view and operation examples and caller policy outside the protected README section, linking to the runnable reference examples.
- Why: The earlier review treated the entire README as protected.
- Decision: user
- Status: resolved
- Decided by: user
- Ruling: "only README 'Built this way on purpose' section is protected; task 3.2 requires README documentation elsewhere."
