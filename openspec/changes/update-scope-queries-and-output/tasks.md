# Tasks

Do not start implementation until the proposal, specs and design, including the "Decisions for
review" in design.md, have been reviewed. If the owner picks an option other than the
recommendation, update the specs and these tasks first.

**Conventions:**
- One milestone. Scenario labels are `<capability> / <scenario title>`, from the delta specs. Each
  new scenario gets one primary test, named after the scenario in snake_case, in the file the task
  gives. Scenarios kept unchanged inside MODIFIED requirements keep their existing tests, which must
  still pass.
- Tests run against their own `memi serve`, started by `TestServer` (`tests/support/server.rs`) in a
  temporary `MEMI_HOME` with ephemeral ports, and use the fake embedding server in `tests/support/`
  where embeddings are needed. They never touch a real memi home, server, socket or port.
- Run commands inside the Nix devShell (`nix develop -c <command>`), each bounded with
  `timeout -k 10 <secs>`.
- When ticking a task, record under it the commands run and their pass and fail counts.

# Milestone M1: Scope patterns, forgotten counts and text output

## 1. Scope patterns in reads

- [x] 1.1 Replace `scopes()` in `src/retrieval.rs` with one resolver shared by `recall`, `context`,
  `similar`, `list` and `stats` (design D1, D2): pattern detection and validation, literal checks
  against the policy, pattern matching against the `scopes` table filtered by `policy.allows`,
  union and dedup, an empty selection without fallback to the default. Keep the DEV-11 path for
  requests without scopes. Update the input descriptions of `scope`/`scopes` on the five requests
  to mention patterns. Tests in `tests/retrieval.rs`:
  - `memory-records / Prefix pattern in recall`
  - `memory-records / Pattern combined with a literal scope`
  - `memory-records / Pattern in context and similar`
  - `memory-retrieval / Pattern scopes skip the defaults`

  Tests in `tests/records.rs`:
  - `memory-records / Pattern in list and stats`
  - `memory-records / Pattern that matches nothing`
  - `memory-records / Pattern under a narrowing policy`
  - `memory-records / Pattern discloses no disallowed scope`
  - `memory-records / Disallowed literal scope beside a pattern`

  Verify: the new tests pass, and the existing `memory-retrieval / Recall searches several scopes`
  and `memory-records / An access policy restricts scopes` tests still pass
  (`cargo test --features test-hooks --test retrieval --test records`).
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test retrieval --test records`: retrieval 45, records 60 passed, 0 failed.
- [x] 1.2 Keep defaults and other scope arguments literal (design D3; Decisions for review,
  item 4): add the optional `default_scope` field to `ListRequest`, have the CLI send `--scope` as
  `scope` and otherwise its resolved default as `default_scope`, and make sure no other operation
  passes a scope through the pattern resolver. Tests in `tests/records.rs`:
  - `memory-records / Writes take scopes literally`
  - `memory-records / Default scope is literal`

  Verify: both tests pass, and `tests/cli.rs` and `tests/protocol.rs` still pass.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test records --test cli --test protocol`: records 60, cli 36, protocol 8 passed, 0 failed.
- [x] 1.3 Patterns over MCP: confirm the tools take patterns through the operation catalog with no
  tool-specific code, and that `memory_list` advertises `default_scope` with a description. Make
  the MCP prompts pass their `scope` argument, given or defaulted, without pattern resolution
  (design D3; Decisions for review, item 8). Tests in `tests/mcp.rs`:
  - `memory-records / Patterns work over MCP`
  - `memory-records / Profile narrows a pattern`
  - `memory-records / Prompt scope is literal`

  Verify: the three tests pass, and the existing `memory-mcp / Parity check` and
  `memory-mcp / Tools describe themselves` tests still pass.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test mcp`: 52 passed, 0 failed (incl. parity_check, tools_describe_themselves). MCP tools needed no tool-specific code. Prompts pass their scope as the request's `default_scope` (list, context) or through `ScopeSelection::literal` (recall_answer, and the `memi://scopes/{scope}/stats` resource).

## 2. Forgotten memories in counts and listings

- [x] 2.1 In `stats` (`src/ops/read.rs`), count forgotten memories only in `states.forgotten`, and
  leave forgotten-only scopes out of the per-scope map unless named literally, while their
  forgotten count stays in the totals (design D4, D5). Tests in `tests/records.rs`:
  - `memory-records / Forgotten memories count only as forgotten`
  - `memory-records / Forgotten-only scope is left out`
  - `memory-records / Named forgotten-only scope still reports`

  Verify: the three tests and the existing `memory-records / Scope counts` test pass.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test records`: 60 passed, 0 failed (incl. scope_counts).
- [x] 2.2 In `scopes` (`src/ops/read.rs`), list only scopes holding a memory that is not forgotten
  (design D5). `resources/list` and `memi://scopes` follow without their own change. Test in
  `tests/records.rs`:
  - `memory-records / Forgotten-only scope is hidden`

  Verify: the test and the existing `memory-records / Prefix filter` and
  `memory-records / Listings hide disallowed scopes` tests pass, and `tests/mcp.rs` still passes.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test records`: 60 passed, 0 failed; `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test mcp`: 52 passed, 0 failed.
- [x] 2.3 Confirm that `embeddings status`, `server status`, `memi://health` and `doctor` take the
  corrected counts from `stats` with no further change (design D4). Test in `tests/embedding.rs`:
  - `embedding-pipeline / Forgotten memories are not covered`

  Verify: the test and the existing `embedding-pipeline / Status after failures` test pass.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test embedding`: 33 passed, 0 failed. No change needed in `embeddings status`, `server status`, `memi://health` or `doctor`.

## 3. Text renderings

- [x] 3.1 In `render::text` (`src/render.rs`), render `recall`, `list` and `similar` rows as
  `id<TAB>scope<TAB>kind<TAB>summary` (design D6). Leave `render_tool`'s one-line form for single
  `memory` results. Tests in `tests/mcp.rs`:
  - `memory-mcp / Recall rows carry scope and kind`
  - `memory-mcp / Write results keep their one-line text`
  - `memory-mcp / Prompts show the same rows`

  Test in `tests/cli.rs`:
  - `memory-cli / Text rendering of a list`

  Verify: the four tests pass, and the existing `memory-mcp / Recall result`,
  `memory-cli / Text rendering of a recall` and `memory-mcp` prompt tests still pass.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test mcp`: 52 passed, 0 failed (incl. recall_result and the four prompt tests); `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test cli text_rendering`: 3 passed, 0 failed.
- [x] 3.2 Render `get` as full labelled records, then missing IDs (design D6). Tests in
  `tests/mcp.rs`:
  - `memory-mcp / Get text shows the whole memory`
  - `memory-mcp / Get text lists missing IDs`

  Test in `tests/cli.rs`:
  - `memory-cli / Text rendering of a get`

  Verify: the three tests pass, and the existing `memory-mcp / Output schema is opt-in` test still
  passes.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test mcp`: 52 passed, 0 failed; `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test cli text_rendering`: 3 passed, 0 failed.

## 4. Documentation and checks

- [x] 4.1 Document scope patterns (reads only, policy behaviour, quoting in shells), the
  forgotten-only scope rule and the new text renderings in `docs/` and `skills/memi/SKILL.md`. Say
  that writes take scopes literally. Verify: `cargo test --features test-hooks --test docs` passes.
  Done: `nix develop -c timeout -k 10 900 cargo test --features test-hooks --test docs --test mcp`: docs 9, mcp 52 passed, 0 failed. Updated `docs/records.md`, `docs/retrieval.md`, `docs/mcp.md`, `skills/memi/SKILL.md` and `README.md`.
- [x] 4.2 Run the full checks: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --features test-hooks` and `openspec validate update-scope-queries-and-output
  --strict`. Verify: all pass, with every scenario of this change covered by its named test.
  Done (all inside `nix develop -c`, bounded with `timeout -k 10`): `cargo fmt --check`: pass; `cargo clippy --all-targets -- -D warnings`: pass; `cargo clippy --all-targets --features test-hooks -- -D warnings`: pass; `cargo test --features test-hooks`: 392 passed, 0 failed, 5 ignored; `cargo test --no-default-features --target-dir target/no-default-features --test ui_build`: 3 passed; `npm --prefix web/ui run test` (vitest): 61 passed in 6 files; `npm --prefix web/ui run test:e2e` (Playwright, headless): 12 passed; `openspec validate update-scope-queries-and-output --strict` and `openspec validate add-memi-ui --strict`: valid. No UI test expectation needed a change.
  Review: one-line fields of the text renderings now replace control characters with spaces
  (design D6; unit test `render::tests::rows_stay_one_line`), the `mcp_text` test helper is bounded
  by a 30 s deadline, and `--scope` has CLI help. Rerun: fmt and both clippy runs pass;
  `cargo test --features test-hooks`: 393 passed, 0 failed, 5 ignored; `ui_build`
  (`--no-default-features`): 3 passed; vitest: 61 passed; Playwright e2e: 12 passed; both
  `openspec validate --strict`: valid.
