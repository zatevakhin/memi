# Deviations

None at drafting. Choices made explicit for implementation:

- The three restart reference corrections are one settings passage and two web UI passages.
- `historical` counts accepted noncurrent memories, not their versions or relations.
- The remote error shows only scheme, host and explicit port, and never falls back to raw input.
- The start hint includes the successful `already_running` outcome, using the running server's status.
- Task 1 refreshes an automatic summary only when the untyped body differs. The embedding tests assert the fake endpoint's exact document input, including a title deliberately identical to its original body to verify authored provenance.
- Task 1 Rust checks use existing prebuilt UI assets via `MEMI_UI_DIST` to avoid installing npm dependencies.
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
