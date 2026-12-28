# Deviations

None at drafting. Choices made explicit for implementation:

- The three restart reference corrections are one settings passage and two web UI passages.
- `historical` counts accepted noncurrent memories, not their versions or relations.
- The remote error shows only scheme, host and explicit port, and never falls back to raw input.
- The start hint includes the successful `already_running` outcome, using the running server's status.
- Task 1 refreshes an automatic summary only when the untyped body differs. The embedding tests assert the fake endpoint's exact document input, including a title deliberately identical to its original body to verify authored provenance.
- Task 1 Rust checks use existing prebuilt UI assets via `MEMI_UI_DIST` to avoid installing npm dependencies.
- Task 1 also affects Lua operation previews: changing an untyped body changes both text and its automatic summary. The clean Lua package build exposed a stale text-only assertion. The preview still reports actual changed fields.
- Task 2 treats repeatable `--allow-scope` values as one option: a new list replaces the old list. It keeps the existing token-source switch rule: a new server flag permits an available environment or file token to replace a prior flag token.
- Task 2 enables MCP for bridge auto-start through the child environment, so automatic enablement does not become an explicit restart flag. The restart reads the recorded launch flags, not prior resolved settings.
- Task 2 Rust checks also use existing prebuilt UI assets via `MEMI_UI_DIST`.
- Task 3 counts inserted and replaced noncurrent memories, excluding skips. A relation is historical if either endpoint is a noncurrent memory; historical evidence alone does not exempt a current relation.
- Task 3 preserves the exact keys and IDs of exported entity rows (including `:key` for legacy rows) using their ID and timestamps to distinguish them from new entity declarations. Current memories and relations still resolve keys against their scope. Entity ID conflicts and restricted curation rules are unchanged.
- Task 3 excludes the export separator from the 128-character legacy name limit. Historical relation endpoints and exported entity rows share the same structural type check.
- Task 3 Rust checks use prebuilt UI assets via `MEMI_UI_DIST`.
- Task 4 checks the winning URL before other settings validation. Valid URLs retain `invalid_argument`; malformed URLs retain the previous code (`invalid_config`, except for explicit flag and environment URLs on `start`). An explicit default port is displayed, and unparseable addresses are not displayed.
- Task 4 withholds ambiguous addresses when URL recovery could display a path or malformed credentials as the host.
- Task 4 Rust checks use prebuilt UI assets via `MEMI_UI_DIST`.
- Task 5 prints the hint only in the explicit CLI `server start` branch, based on the returned `status.ui.url`. Its Rust checks use the existing prebuilt UI assets via `MEMI_UI_DIST` to avoid installing npm dependencies.
- Point 6 uses patches for ordinary changes and replacements where the demo supplies `change_reason`. Score changes use only fixture numbers, with an equivalent exponent spelling for the final change. The Rust checks use prebuilt `MEMI_UI_DIST`; package builds are deferred to clean-branch review.

## DEV-1: Demo writes respect the write API
- Ref: Point 6, demo MCP round trip
- Planned: Send every demo memory as a new record and as a change with all its values.
- Implemented: Attempt creation for every memory and verify the two reserved insight creations are refused. Import those insights as patch targets without their scores. Compare every supplied writable field via `memory_get`; backup-only IDs, versions, timestamps, usage and lifecycle state are not write inputs.
- Why: `memory_write` cannot create insights or set backup bookkeeping. Changing the API is outside this CI and regression-test point.
- Decision: arbiter
- Status: accepted
- Decided by: arbiter
- Ruling: “(Accept implementation) Every demo memory is sent to `memory_write` for both creation and change (`tests/mcp.rs:1745`, `tests/mcp.rs:1812`). Expected insight creation refusals, imported insight patch targets and writable-only comparisons satisfy the coverage requirement without changing the reserved insight API (`src/ops/records.rs:696`).”

## DEV-2: Verify palette focus in Playwright
- Ref: Point 7, readiness flake verification
- Planned: Repeat the focused Playwright test eight times and run the usual UI checks.
- Implemented: Ran project-local npm ci, UI checks (no warnings or errors), unit tests (101 passed) and Chromium Playwright (96 passed, one Lua-only skip). The focus scenario passed eight additional Playwright repetitions. Reindex passed eight runs with responses gated until all 50 embeddings were confirmed pending; the five-second deadline only bounds failure.
- Why: Missing dependencies initially led to a DevTools substitute. Project-local installation enabled the planned verification.
- Decision: user
- Status: resolved
- Decided by: user
- Ruling: “project-local npm --prefix web/ui ci explicitly allowed, only global installs prohibited.”
