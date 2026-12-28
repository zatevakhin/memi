## 1. Save source as ordinary knowledge definitions

- [x] 1.1 Add the tagged definition shapes, common syntax validation and binding checks. Cover Check a definition before use, A person and an agent can participate, Installation is not invocation and Malformed update is atomic in `tests/vocab.rs`, `tests/typed.rs` and `tests/lua.rs`.
- [x] 1.2 Resolve CLI-relative source before submitting package and local files. Exercise Equivalent sources have one revision and Refuse unsafe or ambiguous file references in `tests/package_files.rs` and `tests/cli.rs`.
- [x] 1.3 Store and inspect local and package definitions, with revisions and content-free events. Verify A second agent reuses a local question, Local names do not join unrelated scopes, Save is not execution, No accidental category change and No runtime available in `tests/mcp.rs`, `tests/events.rs` and `tests/lua.rs`.
- [x] 1.4 Exercise Export round-trips through import, Export to standard output or a file, Export holds vocabularies, entities and relations and Source survives without an interpreter in `tests/sync.rs` with isolated enabled and disabled builds and the same schema 4 fixture.

## 2. Run by name

- [x] 2.1 Dispatch query by definition category. Test One saved definition works for multiple participants, A view cannot be rewritten by its caller, Package bindings constrain a view and A computed answer is not a page in `tests/records.rs` and the control socket fixtures in `tests/lua.rs`; verify CLI parity in `tests/protocol.rs`.
- [x] 2.2 Resolve nested calls inside the runtime's transaction. Test Compose both kinds of view, Direct and indirect recursion, No budget reset or authority escalation, Missing dependency or narrowed binding and Read back tentative work in `tests/lua.rs`, including repeated sequential calls, nested permission changes, cancellation, rollback and a fake embedding endpoint.
- [x] 2.3 Introduce named transactions and previews. Verify Flags and JSON agree, Never guess intent, Preview then commit through ordinary write and Invoking a name does not authorize code submission in `tests/cli.rs`, `tests/lua.rs` and `tests/protocol.rs`.
- [x] 2.4 Wire MCP publishing, inspection, existing everyday tools and output schemas. Exercise Inspect and reuse another caller's program, Same everyday interface after installation, Publishing and evaluating are independent and Non-record results survive transport in `tests/mcp.rs` and `tests/http.rs`.

## 3. Consumer handoff

- [x] 3.1 Render computed data through the existing passive Views and Packages pages. Test Compare a view with an agent, The question changes in flight, A view changes between pages, Computed output is passive data and Inspect unavailable or mutating definitions in `tests/ui_api.rs`, `tests/ui_browser_fixture.rs` and `web/ui/e2e/views.spec.ts`.
- [x] 3.2 Document the one-off to saved examples, caller policy, trust of package source, revision conflicts, no automations and no runtime file dependency in README, reference docs and the skill. Verify Save is not execution and No runtime available in `tests/docs.rs`. Run the repository Rust and UI checks plus feature-on tests in separate target directories; record deviations before handoff.
