## 1. Establish the baseline and scope rules

- [x] 1.1 Document the generic exercise and report in `docs/retrieval.md`; check examples in `tests/docs.rs` (Compare two builds). Record a before report on disposable data outside the repository.
- [x] 1.2 Implement default-aware selection and update CLI, MCP and skill guidance; cover Discover without knowing a scope, Default recall includes global, Default recall skips disallowed defaults, No allowed default scope, Explicit scopes and Pattern scopes skip the defaults in `tests/retrieval.rs` and `tests/mcp.rs`. Retain Default scope is used when none is given, Environment selects the default scope, Invalid scope is rejected and Scopes are opaque in `tests/records.rs`.
- [x] 1.3 Fix cursor comparison and cover Imported submicrosecond boundary in `tests/records.rs` and `tests/mcp.rs`.

## 2. Rank and assemble briefings

- [x] 2.1 Implement relevance-first ranking and test Answer beats a shared word, Importance breaks a relevance tie, Irrelevant important memory is not recalled and Unrelated query scores clearly lower in `tests/retrieval.rs`; verify score parts and deterministic ties.
- [x] 2.2 Change activation and explanations; exercise Used memory outranks an unused one, Unused memory fades, Inspection and maintenance are not reinforcement, An old memory used again recovers and recall opt-in in `tests/retrieval.rs` and `tests/usage.rs`.
- [x] 2.3 Implement shared passive briefing selection. Cover Pinned memories come first, Budget is respected, An oversized line does not end selection, Project requirements survive a full playbook and No task evidence in `tests/retrieval.rs` and `tests/usage.rs`. Verify that a fitting semantic match remains eligible beyond the recall candidate cut (DEV-2).

## 3. Expose and evaluate

- [x] 3.1 Implement profile defaults and guidance. Exercise Reader is passive, Contributor can correct but not administer, Reader guidance matches the available tools, No embedding endpoint, Configured profile, Profile cannot widen the policy, Profile hides a tool, Bridge profile and Bridge profile from the environment in `tests/mcp.rs`.
- [x] 3.2 Share outcome diagnostics; test Pin request was not applied, A retry used different text and Empty text still explains omissions in `tests/cli.rs` and `tests/mcp.rs` with output schemas on and off.
- [x] 3.3 Report fallback and remaining cooldown; test An empty fallback is not a definitive miss and A query timeout is not an open circuit in `tests/cli.rs`, `tests/retrieval.rs` and `tests/mcp.rs`. Document changed JSON selectors in the skill; check Duplicate checks read the same path across modes in `tests/docs.rs`, `tests/cli.rs` and `tests/mcp.rs`.
- [x] 3.4 Repeat Compare two builds (`tests/docs.rs`, `tests/retrieval.rs`), report regressions and verify schema 2 was not migrated. Run the repository Rust checks before handoff. For strict OpenSpec validation, shorten the four overlong requirement descriptions and split out the compact-profile and task-briefing rules without changing behavior or dropping scenarios (DEV-1).
