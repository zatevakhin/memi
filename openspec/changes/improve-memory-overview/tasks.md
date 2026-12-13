## 1. Passive preview

- [x] 1.1 Extend the allowlist and shared no-touch dispatch. Cover Context preview is the actual briefing, Embedded page and catalog reads, UI refuses mutations, UI honors the existing scope policy and UI serves the graph read in `tests/ui_api.rs`.
- [x] 1.2 Implement `#context` and shared controls, preserving selections. Test Understand a partial response and Empty and failed responses do not look alike in `web/ui/e2e/recall.spec.ts` with `tests/ui_browser_fixture.rs`.

## 2. Knowledge and evidence

- [x] 2.1 Update Overview and filtered Memories routes. Cover Overview reflects the running server, Overview shows what needs attention, Overview groups scopes by prefix and A correction is distinguishable from a new fact in `web/ui/e2e/overview.spec.ts` and `web/ui/e2e/memories.spec.ts`.
- [x] 2.2 Render evidence, source state and related leads. Exercise Follow the evidence and return and A related lead is not another hit in `web/ui/e2e/detail.spec.ts` and `web/ui/e2e/recall.spec.ts`.
- [x] 2.3 Add the entity reading view. Cover Read beyond the graph sample and Keyboard inspection at two widths in `web/ui/e2e/graph.spec.ts` and `web/ui/e2e/views.spec.ts`; verify unchanged usage and the disallowed-scope part of Read beyond the graph sample, under a server scope policy, in `tests/ui_api.rs` (DEV-3).

## 3. Handoff

- [x] 3.1 Document preview limits and evidence navigation in `docs/ui.md` and README. Recheck Context preview is the actual briefing and Keyboard inspection at two widths in `tests/ui_api.rs` and `web/ui/e2e/views.spec.ts` in both themes. Run the repository Rust and UI checks including `tests/ui_build.rs` without default features.
