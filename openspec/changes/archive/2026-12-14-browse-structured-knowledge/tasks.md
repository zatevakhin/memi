## 1. Read-only cutover with change 2

- [x] 1.1 Replace the old HTTP list and scopes callers and allowlist (shipped with change 2, DEV-1; this task adds the scenario coverage). Verify Embedded page and catalog reads, UI refuses mutations, UI honors the existing scope policy, UI serves the graph read and Context preview is the actual briefing in `tests/ui_api.rs`.
- [x] 1.2 Move existing Memories and scope picker paths to query and catalog (shipped with change 2, DEV-1). Exercise Memory filters compose across pages and A store with only core in `web/ui/e2e/memories.spec.ts`, `web/ui/e2e/scopes.spec.ts` and `web/ui/e2e/views.spec.ts`.

## 2. Generic discovery and views

- [x] 2.1 Add Views, package discovery and dynamic kinds. Test Add a domain after deployment and A store with only core in `tests/ui_browser_fixture.rs` and `web/ui/e2e/views.spec.ts`.
- [x] 2.2 Build typed input controls, error states, query inspection and server-driven pagination. Exercise Compare a view with an agent and A view changes between pages in `tests/ui_api.rs` and `web/ui/e2e/views.spec.ts`, and The question changes in flight in `web/ui/e2e/views.spec.ts` (client-side only, DEV-6).
- [x] 2.3 Extend shared detail, versions, graph evidence and focus handling. Test Inspect a machine and its history and Navigate a wide table by keyboard in `web/ui/e2e/detail.spec.ts`, `web/ui/e2e/graph.spec.ts` and `web/ui/e2e/views.spec.ts`.
- [x] 2.4 Add the independent validation review path. Cover Incomplete does not mean false in `web/ui/e2e/overview.spec.ts` and `web/ui/e2e/memories.spec.ts`.

## 3. Handoff

- [x] 3.1 Update README and `docs/ui.md`, document the read-only boundary and reproduce Compare a view with an agent using `tests/docs.rs` and `tests/ui_api.rs`. Verify Navigate a wide table by keyboard in both themes in `web/ui/e2e/views.spec.ts`. Run the repository Rust and UI checks including no-default-feature builds; record deviations.
