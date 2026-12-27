## 1. Opt-in evaluator

- [x] 1.1 Add optional Cargo and Nix packaging, server gate and status. Exercise Build matrix and runtime switch and A disabled server is usable in `tests/server.rs` and `tests/lua.rs`; verify the disabled dependency tree, default/UI-only, Lua-only and both features with independent target directories.
- [x] 1.2 Implement fresh sandbox, conversion and bounded execution. Test No shared state or arbitrary I/O, Bounded failure releases the writer, Preserve computed data and Unrepresentable data is not a successful write in `tests/lua.rs`, including repeated failures, protected calls and cancellation.
  - Note for 1.2: Verify row-budget boundaries with 2.1 and mutation-budget boundaries, cancellation and conversion failures after staged changes with 2.3. Require red then green for each behavior, complete rollback and immediate subsequent writer access before checking off 1.2.
- [x] 1.3 Add CLI/registry inputs and diagnostics. Verify An expression is not an installation and Source errors are actionable in `tests/cli.rs` and `tests/protocol.rs`, including absence of source in logs. Demonstrate red against the pre-implementation behavior followed by green against the implementation for each previously green-only control behavior before checking off this task.

- [x] 1.4 Implement DEV-2: preserve native Luau error values through `pcall` and `xpcall`, and expose readable nonfatal host errors containing the memi code. Verify strings, table identity and host codes in `tests/lua.rs`, plus fatal memory, time, budget, cancellation and mutation rollback under protected calls.

- [x] 1.5 Preserve original JSON number representations across CLI, control and MCP transports through Luau conversion. Verify finite large floats in parameters and host results succeed, lossy integers fail with conversion diagnostics before commit, and the existing overflow regression at `tests/lua.rs:681` remains green.

- [x] 1.6 Preserve literal `$serde_json::private::Number` keys across CLI, control, MCP and storage without weakening task 1.5. Verify nested objects retain their keys, values and types through script parameters, results and committed record round trips, while genuine numbers retain existing precision and conversion behavior.

## 2. Compose existing operations

- [x] 2.1 Adapt transaction-aware passive reads and declarative view iteration. Test Complete iteration with concurrent changes and A graph is not an unrestricted search in `tests/lua.rs`, `tests/graph.rs` and `tests/usage.rs`.
- [x] 2.2 Reuse retrieval semantics and fake endpoint. Exercise Semantic results compose with exact reads and No inference while writing in `tests/lua.rs` and `tests/retrieval.rs`.
- [x] 2.3 Implement atomically staged record and link changes, deferred effects and preview. Verify Preview before changing data, Commit and version conflict, Protected errors cannot commit half a change and No implicit write or extra authority in `tests/lua.rs`, `tests/events.rs` and `tests/embedding.rs`. Check iteration over records whose sort keys change.

## 3. Client policy and handoff

- [x] 3.1 Gate both MCP tools, configure annotations and verify Ad hoc execution is a separate capability through Authoring does not expand everyday profiles, Data permissions remain the caller's and Disabled execution has no callable MCP surface in `tests/mcp.rs` and `tests/lua.rs`.
- [x] 3.2 Cover One script across clients in `tests/protocol.rs`, `tests/mcp.rs`, `tests/http.rs` and `tests/ui_api.rs`. Document the opt-in, trust boundary, limits, passive reads, per-call API and preview semantics with An expression is not an installation in `tests/docs.rs`. Run repository checks with temporary homes, sockets and fake services, both without and with `lua`.
