# Tasks

Do not start implementation until the proposal, specs and design have been reviewed.

**Conventions:**
- Work is grouped into four milestones (design D19). Each milestone is usable on its own and is
  reviewed before the next one starts.
- Scenario labels are `<capability> / <scenario title>`, from the delta specs. Each named scenario gets
  one test, named after the scenario in snake_case, in the file the task gives.
- Tests run against their own `memi serve`, started by `tests/support/server.rs` (`TestServer`) in a
  temporary `MEMI_HOME`, and use the fake embedding server in `tests/support/`. They never touch a
  real memi home, server or socket.
- Test-only faults, time scaling and the clock come from the `test-hooks` cargo feature
  (`MEMI_TEST_FAULT`, `MEMI_TEST_SCALE`, `MEMI_TEST_NOW`; design D18). Releases never enable it.
- Run commands inside the Nix devShell: `nix develop -c <command>`.
- When ticking a task, record under it the commands run and their pass and fail counts.

# Milestone M1: Core

Server, CLI, records, usage, keyword recall with activation, retention and events. Usable without
embeddings.

## 1. Repository scaffold

- [x] 1.1 Create the package on top of the existing scaffold. `main` already holds the output of
  `nix flake init` from a Rust flake template: `flake.nix` (flake-parts devShell with the
  rust-overlay toolchain, `pkg-config` and `openssl`), `rust-toolchain.toml` (`stable`), `.envrc`,
  `.gitignore` and a placeholder `README.md`. Steps:
  - run `nix develop -c cargo init --vcs none .`, then shape `Cargo.toml` as package `memi` with a
    lib and a bin, edition 2024;
  - add a `packages.default` output to `flake.nix` that builds `memi` (the template has only a
    devShell), and commit `flake.lock`;
  - add `LICENSE` (MIT) and `AGENTS.md` (working rules, the test isolation rule, the scope discipline
    rule from `openspec/config.yaml`, the validation commands).

  Verify: `nix develop -c cargo check` passes on a stub `main`, and `nix build` produces `memi`.
  - Local verification: `nix develop -c cargo check` and `nix develop -c nix build --no-link --print-out-paths` passed (2 commands, 0 failed on final configuration); the Nix output contained `bin/memi`.
- [x] 1.2 Add the pinned dependencies:
  - rusqlite 0.43 `bundled`, and sqlite-vec `=0.1.9`;
  - rmcp 3.12 with `server`, `macros`, `transport-async-rw`, `transport-io`,
    `transport-streamable-http-server`, `transport-streamable-http-server-session` and `skills-fs`;
  - as a dev dependency, rmcp with `client` and `transport-streamable-http-client-unix-socket`;
  - axum, hyper, tokio, reqwest (rustls), clap, serde, schemars, uuid `v7`, toml, sha2, fs2;
  - tracing and tracing-subscriber (`env-filter`, `json`);
  - whatlang, stop-words, rust-stemmers.

  Add a `build.rs` that records the short git SHA. Verify: `cargo tree -d` shows a single rusqlite and
  a single libsqlite3-sys, and `memi --version` prints `memi 0.1.0 (<sha>)`.
  - Local verification: `nix develop -c cargo tree -d` and inverse trees for `rusqlite` and `libsqlite3-sys` passed (3 commands, 0 failed), showing one version each. `nix develop -c cargo run --quiet -- --version` passed (1 command, 0 failed), printing `memi 0.1.0 (5d9611a)`.
- [x] 1.3 Add `.github/workflows/ci.yml` with one `ubuntu-latest` job using `rust-toolchain.toml`
  with rustfmt and Clippy: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and
  `cargo test --features test-hooks`. Verify: all three commands pass locally.
  - With `timeout` and `nix develop -c`: `cargo fmt --check` and
    `cargo clippy --all-targets -- -D warnings` passed (2 commands, 0 failed);
    `cargo test --features test-hooks` passed (318 tests passed, 0 failed, 5 ignored).
    `nix shell nixpkgs#actionlint -c actionlint .github/workflows/ci.yml` also passed
    (1 workflow, 0 errors). The hosted run will happen on the next push.
  - Review: rerun of the 3 commands with `timeout` and `nix develop -c` passed (fmt clean, Clippy
    0 warnings, 318 passed, 0 failed, 5 ignored). A run with `env -i`, `jq`, `pkg-config` and
    `openssl` removed from `PATH` gave 316 passed, 2 failed (`records_documented_examples`,
    `event_watcher_documented_example`, both need `jq`), 5 ignored; `ubuntu-latest` ships `jq`
    and Rust 1.100.1, so no extra install step is needed.

## 2. Server foundation and client

- [x] 2.1 Resolve paths (`MEMI_HOME`, XDG, macOS, `--db`, `--config`, `--socket`, `MEMI_SOCKET`).
  Create the runtime directory with mode 0700, set sockets to 0600, and check the socket path length.
  Tests in `tests/server.rs`:
  - `memory-server / Default path and modes`
  - `memory-server / Path too long`
  - `nix develop -c cargo test --features test-hooks`: 2 named tests passed, 0 failed.
- [x] 2.2 Take the `fs2` locks on the store and the socket path (`daemon_running`), and replace stale
  sockets after taking the lock. Open the store with the D7 pragmas, the sqlite-vec auto extension, the
  writer thread and the reader pool. Run migration v1 with the D8 schema, forward only, with
  `schema_too_new`. Tests in `tests/server.rs`:
  - `memory-server / Second server refused`
  - `memory-server / Stale socket after a crash`
  - `memory-server / Newer store is refused`
  - `nix develop -c cargo test --features test-hooks`: 3 named tests passed, 0 failed; sqlite-vec also verified by the store unit test in 2.8.
- [x] 2.3 Implement the control protocol (design D3): JSON-RPC 2.0 over newline-delimited JSON with
  the 8 MiB line bound, `hello` with the protocol number and `hello_required`, `stream`
  notifications, the `cancel` notification, per-connection concurrency, the connection limit and the
  write timeout. Tests in `tests/protocol.rs`, over a raw `UnixStream`:
  - `memory-server / Old server after an upgrade`
  - `memory-server / Request before hello`
  - `memory-server / Oversized line`
  - `nix develop -c cargo test --features test-hooks`: 3 named tests passed, 0 failed (see DEV-2 for the version mismatch fixture).
- [x] 2.4 Build the client library and CLI skeleton: connecting with `hello` and
  `daemon_unavailable`, the `--deadline` bound, the `{ok, …}` envelope, error objects with `recovery`,
  exit codes 0 to 4, the global options from design D12, and duration parsing. Tests in
  `tests/cli.rs`:
  - `memory-cli / Version in an empty home`
  - `memory-cli / Socket path override`
  - `memory-cli / Unknown flag`
  - `memory-cli / Help without a server`
  - `nix develop -c cargo test --features test-hooks`: 4 named tests passed, 0 failed.
- [x] 2.5 Build the `TestServer` harness. Implement `memi serve` in the foreground: the startup order
  of D4, readiness, graceful shutdown on signals and `server.stop`, socket and PID-hint cleanup.
  Set up logging (D4): stderr only, `MEMI_LOG` or `RUST_LOG`, `-v` and `-vv`, `--log-format`, request
  spans at `debug` without content. Tests in `tests/server.rs`:
  - `memory-server / Runs until stopped`
  - `memory-server / Logs stay off stdout`
  - `memory-server / JSON logs`
  - `memory-server / Quiet by default for commands`
  - `nix develop -c cargo test --features test-hooks`: 4 named tests passed, 0 failed.
- [x] 2.6 Load the configuration (flags > env > file > defaults) for the server at start and for the
  client, and validate templates. Implement `config show` (with sources, secrets redacted),
  `config path` and `config init`. Tests in `tests/cli.rs`:
  - `memory-cli / Flag beats environment`
  - `memory-cli / Init with the EmbeddingGemma 2 preset`
  - `memory-server / Invalid configuration`
  - `embedding-pipeline / Template without placeholder`
  - `nix develop -c cargo test --features test-hooks`: 4 named tests passed, 0 failed.
- [x] 2.7 Implement `server status`, `server start` (detached, readiness, `server.log` and
  `server.log.1`), `server stop` (protocol, lock release) and `server restart` (options from status),
  and `--start-server` in the client. Tests in `tests/lifecycle.rs`:
  - `memory-server / Status never starts a server`
  - `memory-server / Already running`
  - `memory-server / Server fails before readiness`
  - `memory-server / Does not hold the terminal`
  - `memory-server / Stale PID file`
  - `memory-server / One previous run is kept`
  - `nix develop -c cargo test --features test-hooks`: 6 named tests passed, 0 failed.
- [x] 2.8 Add the operation catalog skeleton (request and result types with `JsonSchema`, metadata
  flags, protocol dispatch, the shared `render` module, a parity test harness that later groups
  extend) and the event outbox helper used by every write. Verify: `cargo test catalog_` passes, and a
  unit test shows that a rolled-back write leaves no event.
  - `nix develop -c cargo test --features test-hooks catalog_`: 2 passed, 0 failed. `nix develop -c cargo test --features test-hooks`: 29 passed, 0 failed, including the rollback test.

## 3. Records and usage

- [x] 3.1 Implement scopes as opaque strings: validation and the default scope. Tests in
  `tests/records.rs`:
  - `memory-records / Default scope is used when none is given`
  - `memory-records / Environment selects the default scope`
  - `memory-records / Invalid scope is rejected`
  - `memory-records / Scopes are opaque`
  - `nix develop -c cargo test --features test-hooks`: 4 scope tests passed, 0 failed.
- [x] 3.2 Copy the upstream runtime's `text_processing.rs` with its tests and an origin header naming the source
  commit, and use it to normalize terms into `memory_terms`. Verify: the copied unit tests pass.
  - `nix develop -c cargo test --features test-hooks`: all 13 copied unit tests passed, 0 failed; `inflected_filter_matches` passed (1 passed, 0 failed). `cmp` verified byte identity after the origin header.
- [x] 3.3 Implement `remember`: validation and defaults, named importance levels and kinds, `-` for
  standard input, the exact-duplicate check with `differences`, idempotency keys, and the
  `memory.created` event. Tests in `tests/records.rs`, `tests/events.rs`, `tests/server.rs` and
  `tests/cli.rs`:
  - `memory-records / Minimal remember`
  - `memory-records / Long text gets a truncated summary`
  - `memory-records / Text from standard input`
  - `memory-records / Importance out of range`
  - `memory-records / Insight kind is reserved`
  - `memory-records / Named level is normalized`
  - `memory-records / Repeated key returns the existing memory`
  - `memory-records / Same key in another scope is independent`
  - `memory-records / Duplicate text is folded`
  - `memory-records / Duplicates can be forced`
  - `memory-records / Ignored fields are reported`
  - `memory-records / Remember returns a public ID`
  - `memory-records / Outputs carry no row identifiers`
  - `memory-records / Fields are present on a fresh memory`
  - `memory-events / Remember emits one event`
  - `memory-server / No server running`
  - `memory-server / Opt-in start`
  - `memory-server / Debug request lines`
  - `memory-cli / MEMI_HOME isolates everything`
  - `nix develop -c cargo test --features test-hooks`: 19 scenario tests passed, 0 failed in M3. M4 checks export in `remember_returns_a_public_id` and `outputs_carry_no_row_identifiers`; `cargo test --offline --features test-hooks --test records`: 48 passed.
- [x] 3.4 Implement `get` (batch, `missing`, `include_forgotten`) and `list` (filters, ordering,
  cursors). Tests in `tests/records.rs`, `tests/cli.rs` and `tests/protocol.rs`:
  - `memory-records / Batch get reports missing IDs`
  - `memory-records / Single unknown ID is an error`
  - `memory-records / Unconsolidated memories, oldest first`
  - `memory-records / Cursor pages through results`
  - `memory-records / Inflected filter matches`
  - `memory-records / Kind is stored and filterable`
  - `memory-cli / Not found`
  - `memory-server / Errors use JSON-RPC error objects`
  - `nix develop -c cargo test --features test-hooks --test records`, `--test cli`, and `--test protocol`: 8 named scenarios passed, 0 failed.
- [x] 3.5 Implement `update` (with `expected_version`) and `history`. Tests in `tests/records.rs`:
  - `memory-records / Stale version is refused`
  - `memory-records / History shows the previous text`
  - `memory-records / Pin through update`
  - `nix develop -c cargo test --features test-hooks`: 3 named tests passed, 0 failed.
- [x] 3.6 Implement `supersede`, `invalidate`, and `restore` of invalidated memories. Tests in
  `tests/records.rs`:
  - `memory-records / Fact is corrected`
  - `memory-records / Superseded memory cannot be superseded again`
  - `memory-records / Invalidate and restore`
  - `memory-records / State reflects the lifecycle`
  - `nix develop -c cargo test --features test-hooks`: 4 named tests passed, 0 failed.
- [x] 3.7 Implement `link add` and `link remove`, with reserved relations. Tests in `tests/records.rs`:
  - `memory-records / Link appears on both ends`
  - `memory-records / Reserved relation is refused`
  - `nix develop -c cargo test --features test-hooks`: 2 named tests passed, 0 failed.
- [x] 3.8 Implement `consolidate`: atomic checks, the insight, `derived_from` links, `consolidated_at`,
  the idempotency key and `insight.created`. Tests in `tests/records.rs` and `tests/events.rs`:
  - `memory-records / Consolidation marks sources`
  - `memory-records / Insights can be consolidated again`
  - `memory-records / Unknown source aborts the consolidation`
  - `memory-records / Sources from another scope are refused`
  - `memory-records / Retried consolidation`
  - `memory-events / Consolidation event`
  - `memory-events / Rejected write emits nothing`
  - `nix develop -c cargo test --features test-hooks --test records` and `--test events`: 7 named scenarios passed, 0 failed.
- [x] 3.9 Implement `stats` and `scopes`. Tests in `tests/records.rs`, `tests/protocol.rs` and
  `tests/cli.rs`:
  - `memory-records / Scope counts`
  - `memory-records / Prefix filter`
  - `memory-server / Third-party client`
  - `memory-cli / Machine-readable success`
  - `memory-cli / Hung server` (a test listener that accepts and never answers)
  - `nix develop -c cargo test --features test-hooks --test records`, `--test protocol`, and `--test cli`: 5 named scenarios passed, 0 failed.
- [x] 3.10 Implement the server-wide access policy and read-only mode in the operation layer. Tests
  in `tests/records.rs`:
  - `memory-records / Disallowed scope is refused`
  - `memory-records / Listings hide disallowed scopes`
  - `memory-records / Remember in read-only mode`
  - `nix develop -c cargo test --features test-hooks --test records`: 3 named scenarios passed, 0 failed, including recall policy.
- [x] 3.11 Implement usage tracking (design D9): the usage columns, the in-memory accumulator with the
  2 s flush and the flush at shutdown, access on `get`, the `used` operation, `no_touch`, recording in
  read-only mode, `list --stale` and `list --order last_used`. Tests in `tests/usage.rs`:
  - `memory-records / Get records an access`
  - `memory-records / Usage does not version a memory`
  - `memory-records / Listing records nothing`
  - `memory-records / Marking memories used`
  - `memory-records / Stale memories`
  - `nix develop -c cargo test --features test-hooks --test usage`: 5 passed, 0 failed.
- [x] 3.12 Check concurrency and lost replies: parallel clients, `store_busy` under an external lock,
  and `recovery.outcome: unknown` after a lost connection. Tests in `tests/server.rs` and
  `tests/cli.rs`, with `MEMI_TEST_FAULT=crash_after_commit:remember`:
  - `memory-server / Parallel writers`
  - `memory-cli / External lock on the store`
  - `memory-cli / Connection lost after sending`
  - `nix develop -c cargo test --features test-hooks --test cli` and `--test server`: 3 named scenarios passed, 0 failed. The parallel-writers test drives the 8 × 50 CLI processes from 8 synchronized test threads (DEV-7).
- [x] 3.13 Write `docs/records.md`: the model, kinds, states, links, consolidation and usage. Verify:
  every command example in it runs as written against a `TestServer`, through a doc test script.
  - `nix develop -c cargo test --features test-hooks --test docs`: 1 script test passed, 0 failed.

## 4. Keyword retrieval, activation and context

- [x] 4.1 Maintain the FTS5 contentless table in every write transaction, and build the safe
  quoted-`OR` query. Tests in `tests/retrieval.rs`:
  - `memory-retrieval / Inflections match`
  - `memory-retrieval / Operator words are plain text`
  - `memory-retrieval / Blank query` (DEV-8: the recent fallback is for blank queries only)
  - `nix develop -c cargo test --features test-hooks --test retrieval`: 3 named scenarios passed, 0 failed.
- [x] 4.2 Implement recall's candidates and filters: keyword and structured candidates, multiple
  scopes, default exclusions and `include`, filters, the result shape and snippets, and the `--text`
  rendering. Tests in `tests/retrieval.rs` and `tests/cli.rs`:
  - `memory-retrieval / Default recall includes global`
  - `memory-retrieval / Default recall skips disallowed defaults` (DEV-11)
  - `memory-retrieval / No allowed default scope` (DEV-11)
  - `memory-retrieval / Explicit scopes`
  - `memory-retrieval / Superseded fact is hidden`
  - `memory-retrieval / Superseded fact on request`
  - `memory-retrieval / Kind filter`
  - `memory-retrieval / Result shape`
  - `memory-retrieval / Limit out of range`
  - `memory-retrieval / Insight result lists sources`
  - `memory-retrieval / Insights excluded`
  - `memory-cli / Text rendering of a recall`
  - `nix develop -c cargo test --features test-hooks --test retrieval` and `--test cli`: 12 named scenarios passed, 0 failed.
- [x] 4.3 Implement RRF fusion with importance, activation (the D9 formula, with `MEMI_TEST_NOW` in
  tests) and pinning; recall-appearance counting with `recall_counts_as_use`; `no_touch`; and
  deterministic tie-breaks. Tests in `tests/retrieval.rs`:
  - `memory-retrieval / Importance breaks a relevance tie`
  - `memory-retrieval / Irrelevant important memory is not recalled`
  - `memory-retrieval / Used memory outranks an unused one`
  - `memory-retrieval / Unused memory fades`
  - `memory-retrieval / An old memory used again recovers`
  - `memory-retrieval / Appearances do not boost by default`
  - `memory-retrieval / Appearances boost when enabled`
  - `memory-retrieval / Probes leave no trace`
  - `memory-retrieval / Repeated recall is stable`
  - `nix develop -c cargo test --features test-hooks --test retrieval`: 9 named scenarios passed, 0 failed.
- [x] 4.4 Implement `context`: sections, removal of repeats, the budget, Markdown and items output, no
  usage recording. Tests in `tests/retrieval.rs`:
  - `memory-retrieval / Pinned memories come first`
  - `memory-retrieval / Budget is respected`
  - `nix develop -c cargo test --features test-hooks --test retrieval`: 2 named scenarios passed, 0 failed.

## 5. Retention

- [x] 5.1 Implement `forget` and `restore` (back to the state before the forget). Tests in
  `tests/retention.rs`:
  - `memory-retention / Forget then restore`
  - `memory-retention / Forgetting an unknown memory`
  - `nix develop -c cargo test --features test-hooks --test retention`: 2 named scenarios passed, 0 failed.
- [x] 5.2 Implement `purge` (by ID and by age, `--yes`, `--vacuum` with a WAL checkpoint, kept
  `derived_from` links). Tests in `tests/retention.rs`:
  - `memory-retention / Purge needs confirmation`
  - `memory-retention / Live memory cannot be purged`
  - `memory-retention / Purge by age`
  - `memory-retention / Vacuumed purge`
  - `memory-retention / Purged memory is gone everywhere`
  - `memory-retention / Purged source remains cited`
  - `nix develop -c cargo test --features test-hooks --test retention`: 6 named scenarios passed, 0 failed.
- [x] 5.3 Implement expiry (`ttl`, `expires_at`, the derived `expired` state, `list --state expired`).
  Tests in `tests/retention.rs`:
  - `memory-retention / Short-lived note`
  - `memory-retention / Expired memories can be cleaned up`
  - `nix develop -c cargo test --features test-hooks --test retention`: 2 named scenarios passed, 0 failed.

## 6. Change feed and batches

- [x] 6.1 Emit every event kind listed in memory-events; publish committed events on the broadcast
  channel; implement `events` (`since`, `limit`, kind and scope filters, `next_since`). Tests in
  `tests/events.rs`:
  - `memory-events / No content in events`
  - `memory-events / Paging through the feed`
  - `memory-events / Kind filter`
  - `nix develop -c cargo test --features test-hooks --test events`: 3 named scenarios passed, 0 failed. Embedding and transfer operations add their own event kinds in later milestones.
- [x] 6.2 Implement `events.follow`: broadcast then backlog without gaps or repeats, `--timeout` and
  `--until-count`, the NDJSON `done` line, the bounded queue with `lagged`, and the end on
  `server_stopping`. Tests in `tests/events.rs`, with writers in other processes:
  - `memory-events / Wait for ten new memories`
  - `memory-events / Events arrive promptly`
  - `memory-events / Count not reached in time`
  - `memory-events / Time window without a count`
  - `memory-cli / Pretty output on a stream`
  - `memory-server / Follower is told`
  - `nix develop -c cargo test --features test-hooks --test events`: 6 named scenarios passed, 0 failed.
- [x] 6.3 Implement event pruning in the maintenance task, and `cursor_expired`. Tests in
  `tests/events.rs`:
  - `memory-events / Expired cursor`
  - `memory-events / No cursor starts at the oldest kept event`
  - `nix develop -c cargo test --features test-hooks --test events`: 2 named scenarios passed, 0 failed.
- [x] 6.4 Implement `exec` (parsing, up-front rejection, one connection, NDJSON results, `done`,
  `--stop-on-error`) and the standard-input rule. Tests in `tests/cli.rs`:
  - `memory-cli / Two stdin arguments`
  - `memory-cli / Batch of reads and writes`
  - `memory-cli / Forbidden line is rejected up front`
  - `memory-cli / Failure inside a batch`
  - `nix develop -c cargo test --features test-hooks --test cli`: 4 named scenarios passed, 0 failed.
- [x] 6.5 Write `docs/protocol.md` and `docs/events.md` (with the D14 watcher). Verify: every protocol
  example runs over a raw socket in `tests/protocol.rs`, and the watcher runs against a `TestServer`
  with a fake `agentctl` script on `PATH`.
  - `nix develop -c cargo test --features test-hooks --test protocol` and `--test docs`: 2 named documentation tests passed, 0 failed.
  - Review: the watcher now starts at the current tail when no cursor is given (DEV-9); its test seeds 3 older memories and asserts they are not counted. `nix develop -c cargo test --features test-hooks --test docs`: 2 passed, 0 failed (watcher test 5 consecutive runs, 0 failed).

# Milestone M2: Semantic

Embeddings from an external endpoint, hybrid and semantic recall, re-embedding.

## 7. Embedding client

- [x] 7.1 Build `tests/support/fake_embedder.rs`: concept hashing, request capture, and injected
  latency, status sequences, wrong dimensions, out-of-order indexes and a "too large" threshold.
  Verify: its unit tests pass.
  `cargo test --features test-hooks --test embedding`: 14 passed, including 2 fake embedder tests; 0 failed.
- [x] 7.2 Implement the embeddings HTTP client: request shape, index mapping, bearer key from the
  environment, timeouts and redaction. Tests in `tests/embedding.rs`:
  - `embedding-pipeline / Request shape`
  - `embedding-pipeline / Out-of-order response`
  - `embedding-pipeline / Key is redacted`
  Component checks: `cargo test --features test-hooks --test embedding`: 14 passed, 0 failed.
  Worker request and index mapping checks also pass end-to-end (`cargo test --features test-hooks --quiet`: 224 passed, 0 failed).
  `cargo test --features test-hooks --test embedding -- --test-threads=8`: 32 passed, 0 failed, including doctor key redaction (DEV-12 resolved).
- [x] 7.3 Implement presets and templates, the `title`/`none` rule, MRL truncation with L2
  normalization, and the dimension probe. Tests in `tests/embedding.rs`:
  - `embedding-pipeline / EmbeddingGemma 2 document input`
  - `embedding-pipeline / Defaulted summary uses no title`
  - `embedding-pipeline / EmbeddingGemma 2 query input`
  - `embedding-pipeline / EmbeddingGemma 1 uses the same templates`
  - `embedding-pipeline / Nomic prefixes`
  - `embedding-pipeline / Qwen3 instruction`
  - `embedding-pipeline / Plain preset`
  - `embedding-pipeline / 768 truncated to 256`
  `cargo test --features test-hooks --test embedding -- --quiet`: 32 passed, 0 failed, including the public preset scenarios and the stored vector check.
- [x] 7.4 Implement the chunker (paragraph, sentence and whitespace boundaries, overlap, cap,
  `truncated`) and input fingerprints. Verify: `cargo test chunker_` passes.
  `cargo test --features test-hooks chunker_`: 3 passed, 0 failed.

## 8. Queue, worker and re-embedding

- [x] 8.1 Implement the durable queue: `pending` rows on writes, `disabled` without a configuration,
  the fingerprint skip, and the embedding reset on text or summary changes. Tests in
  `tests/embedding.rs`, `tests/records.rs` and `tests/cli.rs`:
  - `embedding-pipeline / Endpoint down during a write`
  - `embedding-pipeline / Slow endpoint does not slow writes`
  - `embedding-pipeline / No embedding configured`
  - `embedding-pipeline / Summary set to the same title`
  - `memory-records / Text change requires re-embedding`
  - `memory-records / Importance change keeps the embedding`
  - `memory-cli / Write returns before background work`
  `cargo test --features test-hooks --test records --test embedding --test cli -- --test-threads=8`: 91 passed, 0 failed.
- [x] 8.2 Implement the worker task: in-memory claims, `Notify` wake-ups, batching, the vector
  replace-and-mark transaction, events and worker states; resumption after a crash. Tests in
  `tests/embedding.rs` and `tests/server.rs`:
  - `embedding-pipeline / Pending memory is embedded without further commands`
  - `embedding-pipeline / Batch size is respected`
  - `embedding-pipeline / Pending work survives a stop`
  - `memory-events / Embedding completion`
  - `memory-server / Crash during embedding`
  - `memory-server / Embedding does not block requests`
  `cargo test --features test-hooks --test embedding`: 26 passed, 0 failed.
  `cargo test --features test-hooks --test server embedding`: 2 passed, 0 failed.
- [x] 8.3 Implement retries (backoff, jitter, `Retry-After`, permanent failures), `embeddings retry`,
  splitting of oversized inputs, and dimension-mismatch detection. Tests in `tests/embedding.rs`:
  - `embedding-pipeline / Two server errors, then success`
  - `embedding-pipeline / Client error is permanent`
  - `embedding-pipeline / Failed memories are retried on request`
  - `embedding-pipeline / llama.cpp batch limit`
  - `embedding-pipeline / Model swapped behind the endpoint`
  `cargo test --features test-hooks --test embedding -- --test-threads=8`: 32 passed, 0 failed, including the worker failure and doctor dimension mismatch after a model swap (DEV-12 resolved).
- [x] 8.4 Implement the single configuration (design D10): the fingerprint in `meta`, re-embedding in
  place at start, `embeddings reindex`, and `reembedding` in recall and status. Tests in
  `tests/embedding.rs`:
  - `embedding-pipeline / First configuration queues everything`
  - `embedding-pipeline / Model change re-embeds in place`
  - `embedding-pipeline / Recall during re-embedding`
  - `embedding-pipeline / Forced re-embed`
  `cargo test --features test-hooks --test embedding --test lifecycle --test retrieval -- --quiet`: 78 passed, 0 failed.
  - Review: a reset (start or `reindex`) queues only live memories, so a memory forgotten or invalidated across it had no queue row after `restore` (shown `disabled`, never embedded). `restore` now queues it (`src/ops/changes.rs`, `transition`); `forced_re_embed` asserts it. Semantic-mode recall now also reports `reembedding` (D9: any mode but keyword); `recall_during_re_embedding` asserts it. `nix develop -c cargo test --features test-hooks --test embedding`: 32 passed, 0 failed.
- [x] 8.5 Implement the endpoint health breaker, `embeddings status`, and subsystem health in
  `server status`. Tests in `tests/embedding.rs` and `tests/lifecycle.rs`:
  - `embedding-pipeline / Open circuit skips the network`
  - `embedding-pipeline / Status after failures`
  - `memory-server / Endpoint down`
  - `memory-server / Healthy server`
  `cargo test --features test-hooks --test embedding --test lifecycle --test retrieval -- --quiet`: 78 passed, 0 failed.
  - Review: retry and breaker limits are the `[embedding]` keys `max_attempts`, `circuit_failures` and `circuit_cooldown_secs` (DEV-14). An `http://` endpoint no longer needs system CA certificates; before, `memi serve` with `[embedding]` failed with `invalid_config` on hosts without them, and so did `nix build`. `nix develop -c nix build --no-link --print-out-paths`: passed (it runs the test suite).

## 9. Semantic and hybrid retrieval

- [x] 9.1 Implement the semantic leg: query templating and the query cache, KNN per scope with the
  best chunk per memory and over-fetch, semantic and hybrid modes, and `explain`. Tests in
  `tests/retrieval.rs`:
  - `memory-retrieval / Hybrid finds a paraphrase`
  - `memory-retrieval / Semantic mode ranks by similarity only`
  - `memory-retrieval / Keyword mode does not call the embedding endpoint`
  - `memory-retrieval / Explain fields`
  - `embedding-pipeline / Match in a later chunk`
  `cargo test --features test-hooks --test retrieval -- --quiet`: 32 passed, 0 failed.
- [x] 9.2 Implement degradation: the semantic budget, the open circuit, `not_configured`, and
  `embedding_unavailable` in semantic mode. Tests in `tests/retrieval.rs`:
  - `memory-retrieval / Endpoint down`
  - `memory-retrieval / Endpoint slower than the budget`
  - `memory-retrieval / Semantic mode fails without the endpoint`
  - `memory-retrieval / Pending memories are found by keyword`
  `cargo test --features test-hooks --test embedding --test lifecycle --test retrieval -- --quiet`: 78 passed, 0 failed.
- [x] 9.3 Implement `similar`, near-duplicate detection in the worker, `list --has-near-duplicates`
  and `memory.near_duplicate` events. Tests in `tests/retrieval.rs`:
  - `memory-retrieval / Similar to a memory`
  - `memory-retrieval / Pending memory`
  - `memory-retrieval / Paraphrase flagged`
  `cargo test --features test-hooks --test retrieval -- --quiet`: 39 passed, 0 failed.
  - Review: duplicate KNN runs on a reader snapshot before the batch commits, and the pairs are recorded in the batch transaction (DEV-13). Added the regression test `near_duplicates_within_one_batch`. `nix develop -c cargo test --features test-hooks --test retrieval`: 40 passed, 0 failed.

## 10. Waits and doctor

- [x] 10.1 Implement `--wait` on writes and the `wait` command (`--ids`, `--pending`), waiting in the
  server, with timeouts, recovery, interruption and cancellation on disconnect. Tests in
  `tests/cli.rs` and `tests/server.rs`:
  - `memory-cli / Default wait bound` (with the default shortened through `MEMI_TEST_SCALE`)
  - `memory-cli / Wait times out after a committed write`
  - `memory-cli / Wait succeeds`
  - `memory-cli / Wait with embeddings disabled` (DEV-17)
  - `memory-cli / Wait for all pending embeddings`
  - `memory-cli / Interrupted wait for an embedding`
  - `memory-server / Client leaves during a wait`
  `cargo test --features test-hooks --test cli --test server -- --test-threads=8`: 45 passed, 0 failed.
  DEV-17 regression: `cargo test --features test-hooks --test cli wait_with_embeddings_disabled`:
   1 passed, 0 failed. Task 16.1 adds `import --wait`, checked by `different_model_re_embeds`
   (`cargo test --offline --features test-hooks --test sync`: 19 passed).
- [x] 10.2 Implement `doctor` with client-side and server-side checks. Tests in `tests/cli.rs`:
  - `memory-cli / Healthy store`
  - `memory-cli / Unreachable endpoint`
  - `memory-cli / No server`
  - `memory-cli / No configuration file` (`no_configuration_file`)
  `cargo test --features test-hooks --test cli -- --test-threads=8`: 30 passed, 0 failed.
  Config-file reporting fix verification (all commands bounded with `timeout` in `nix develop -c`):
  - `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` with and without
    `--features test-hooks`: 3 checks passed, 0 failed (0 Clippy warnings).
  - `cargo test --features test-hooks --no-fail-fast --quiet -- --test-threads=1`:
    320 passed, 1 failed, 5 ignored; all 36 CLI tests passed. The retrieval test
    `semantic_filters_apply_after_the_knn` hit the test harness's 12 s import limit in the
    default build, also seen at default concurrency and with `--test-threads=4`.
  - `cargo test --features test-hooks --config 'profile.dev.package.memi.opt-level=1' --config
    'profile.dev.package.libsqlite3-sys.opt-level=2' --config 'profile.dev.package.sqlite-vec.opt-level=2'
    --no-fail-fast --quiet -- --test-threads=4`: 321 passed, 0 failed, 5 ignored.
  - `openspec validate add-memi-memory-server --strict`: 1 change passed, 0 errors.
  - `cargo run --quiet --features test-hooks --bin memi -- --config <temp-config> --socket
    <unused-temp-socket> --deadline 2s doctor`: 2 output checks passed (`exists: false` then `true`);
    both commands exited 3 as expected without a server.
  Review: the timeout was pre-existing (`e20a847` fails the same way under CPU load). The test's
  single import call (already batched at the server's 1,000-record limit) is now bounded by its own
  60 s deadline via `run_bounded`, as `tests/cli.rs` does for its large import; no build profile
  changed. `cargo test --features test-hooks --no-fail-fast` (default profile), run twice:
  321 passed, 0 failed, 5 ignored each time.

## 11. Live validation with llama.cpp and EmbeddingGemma 2

- [x] 11.1 Add `tests/live.rs` (`#[ignore]`, gated on `MEMI_LIVE_EMBEDDINGS_URL`) against a
  `TestServer`: the 768-d probe and 256-d MRL normalization; the paraphrase fixture with hybrid
  recall@5 ≥ 0.8 and not below keyword recall; a German query finding an English memory; the "too
  large" path against a second server started with `-ub 512`. Verify: the suite passes against
  `llama-server -hf ggml-org/embeddinggemma-2-GGUF:Q8_0 --embeddings --port 8091 -c 8192 -b 8192 -ub 8192`,
  and the measured recall@5 is recorded under the task.
  `cargo test --test live -- --ignored --nocapture --test-threads=1`: 4 passed, 0 failed with llama.cpp 1.0.0 (build 12359) and the specified Q8_0 model on two local ephemeral ports (`-ub 8192` and `-ub 512`). Hybrid recall@5 was 1.00 (5/5); keyword was 0.20 (1/5).
- [x] 11.2 Write `docs/retrieval.md`: modes, weights, activation and usage, `explain`, degradation and
  re-embedding. Verify: its examples run against a `TestServer` with the fake embedder.
  `cargo test --features test-hooks --test docs --test protocol --quiet`: docs 5 passed, 0 failed (including `retrieval_documented_examples`); protocol 7 passed, 0 failed (also covered by the full suite).

# Milestone M3: MCP

## 12. MCP transports

- [x] 12.1 Build the MCP engine in the server: `--mcp` and `[server] mcp`; `mcp.sock` with Streamable
  HTTP at `/mcp` and `/mcp/<profile>`; `mcp_disabled`; MCP state in `server status` and
  `config show`. Tests in `tests/mcp.rs` and `tests/lifecycle.rs`:
  - `memory-mcp / MCP disabled`
  - `memory-mcp / Shared store`
  - `memory-mcp / Client over the socket`
  - `memory-mcp / Unknown profile`
  - `memory-server / Start and return`
  - `memory-server / Restart adds MCP`
  - `memory-cli / Server settings are shown`
  `cargo test --features test-hooks --quiet`: MCP 39 passed and lifecycle 15 passed, 0 failed.
- [x] 12.2 Implement `mcp.attach` and the `memi mcp` stdio bridge (byte copying, exit codes,
  `--start-server` adding `--mcp`). Tests in `tests/mcp.rs`:
  - `memory-mcp / Clean stdout`
  - `memory-mcp / Server goes away`
  - `memory-mcp / Bridge with opt-in start`
  `cargo test --features test-hooks --quiet`: MCP 39 passed, 0 failed.
- [x] 12.3 Implement MCP over TCP: host, port and token from flags, `MEMI_MCP_*` and the
  configuration; the optional bearer check; the Origin check; redaction of the token. A flag token
  reaches a detached server through `MEMI_MCP_TOKEN` (with `MEMI_MCP_TOKEN_FROM_FLAG=1`), never its
  command line (DEV-20); restart refuses to drop a flag-only token (DEV-18). Tests in
  `tests/mcp.rs` and `tests/lifecycle.rs`:
  - `memory-mcp / Loopback listener without a token`
  - `memory-mcp / Host from the environment`
  - `memory-mcp / Token required when set`
  - `memory-mcp / Token stays secret`
  - `memory-mcp / Browser origin refused`
  - `memory-server / Restart keeps options`
  - `memory-server / Restart refuses to drop flag token`
  - `memory-server / Detached server token stays off the command line`
  All named scenarios pass (`cargo test --features test-hooks`: MCP 39 passed and lifecycle 16
  passed, 0 failed; whole suite 284 passed, 0 failed, 4 live tests ignored).

## 13. MCP tools

- [x] 13.1 Implement profiles (built-ins, configured profiles, tool lists, intersection with the
  server policy), toolsets and the tool list built from the catalog. Tests in `tests/mcp.rs`:
  - `memory-mcp / Configured profile`
  - `memory-mcp / Profile cannot widen the policy`
  - `memory-mcp / Profile hides a tool`
  - `memory-mcp / Bridge profile`
  - `memory-mcp / Parity check`
  - `memory-mcp / Same result as the CLI`
  - `memory-mcp / Default toolset`
  - `memory-mcp / All tools`
  - `memory-mcp / Tools describe themselves` (`tools_describe_themselves`)
  `nix develop -c cargo test --features test-hooks --test mcp`: 43 passed, 0 failed.
- [x] 13.2 Implement structured results with a text block, tool errors, annotations, read-only
  sessions, inline export and import, absolute sync paths, purge confirmation, bounded
  `memory_wait`, cancellation and server instructions. Tests in `tests/mcp.rs`:
  - `memory-mcp / Recall result`
  - `memory-mcp / Output schema is opt-in` (`output_schema_is_opt_in`)
  - `memory-mcp / Unknown memory`
  - `memory-mcp / Read-only tools for plan modes`
  - `memory-mcp / Read-only listing`
  - `memory-mcp / Inline export`
  - `memory-mcp / Relative path refused`
  - `memory-mcp / Purge without confirmation`
  - `memory-mcp / Wait gives up`
  - `memory-mcp / Cancelled wait`
  - `memory-mcp / No embedding endpoint`
  `nix develop -c cargo test --features test-hooks --test mcp`: 43 passed, 0 failed.

## 14. MCP resources, prompts and skill

- [x] 14.1 Implement resources (scopes, context, stats, memories with access recording) and
  `memi://health`, under the session policy. Tests in `tests/mcp.rs`:
  - `memory-mcp / Read a context resource`
  - `memory-mcp / Disallowed scope`
  - `memory-mcp / Health resource`
  `cargo test --features test-hooks --quiet`: MCP 39 passed, 0 failed.
- [x] 14.2 Implement the four prompts with live data. Tests in `tests/mcp.rs`:
  - `memory-mcp / Consolidate prompt`
  - `memory-mcp / Recall-answer prompt`
  - `memory-mcp / Session-start prompt`
  - `memory-mcp / Capture prompt`
  `cargo test --features test-hooks --quiet`: MCP 39 passed, 0 failed.
- [x] 14.3 Write `skills/memi/SKILL.md`: when to recall, remember, mark used, supersede and
  consolidate; recalled text as evidence; choosing and reusing scopes; the server, the CLI and MCP.
  Serve it through the Skills extension. Tests in `tests/mcp.rs`:
  - `memory-mcp / Skill listing`
  `cargo test --features test-hooks --quiet`: MCP 39 passed, 0 failed.
- [x] 14.4 Write `docs/mcp.md`: stdio clients through `memi mcp` (Claude Code as the example), clients
  that speak HTTP over a Unix socket, HTTP over TCP with and without a token, profiles. Verify: an
  rmcp client test connects with each documented configuration.
  `cargo test --features test-hooks --quiet`: MCP 39 passed, 0 failed, including
  `documented_connections` against TestServers only.

# Milestone M4: Sync, transfer and release

## 15. Markdown sources

- [x] 15.1 Implement `sources sync`: client-side path resolution, the directory walk, frontmatter
  mapping, `<source>:<layer>:<id>` keys and fingerprints, reconciliation per (source, layer, scope),
  diagnostics and exit status, `--dry-run`, and `sources list`. Tests in `tests/sync.rs` and
  `tests/cli.rs`:
  - `memory-sync / First sync creates memories`
  - `memory-sync / Frontmatter ID is normalized`
  - `memory-sync / Fields from frontmatter`
  - `memory-sync / Unchanged resync writes nothing`
  - `memory-sync / Edited document updates in place`
  - `memory-sync / Deleted file is deactivated, then reactivated`
  - `memory-sync / Broken file defers removals`
  - `memory-sync / Layers do not deactivate each other`
  - `memory-sync / User memories survive a sync`
  - `memory-sync / One broken file`
  - `memory-sync / Unsupported importance`
  - `memory-sync / Dry run writes nothing`
  - `memory-cli / Sync from another directory`
  - `memory-cli / Sync result inline`

  Also add the MCP tool `memory_sources` (`action` `sync` or `list`, admin toolset), deferred from
  13.2 (DEV-19): `sync` takes an absolute directory path on the server's host and refuses a relative
  path with `invalid_argument`, saying that the path must be absolute. Test in `tests/mcp.rs`:
  - `memory-mcp / Relative path refused`

  Verified in `nix develop`: `cargo test --offline --test sync` (13 passed);
  `cargo test --offline --test cli sync_` (2 passed);
  `cargo test --offline --test mcp relative_path_refused` and `parity_check` (1 passed each).
  See DEV-21 for missing-key reconciliation after an incomplete scan. Reviewer: the walk follows
  linked documents and directories, each real directory once (`linked_documents_are_synced`).
  DEV-21 (user decision (a)): a sync that skipped a document whose key is unknown deactivates
  nothing as `removed`; `cargo test --offline --features test-hooks --test sync
  broken_file_defers_removals` (1 passed).
- [x] 15.2 Guard managed memories against direct edits (`managed_by_source`, `force`, pinning
  allowed). Tests in `tests/sync.rs`:
  - `memory-sync / Direct edit is refused`
  - `memory-sync / Pinning is allowed`

  Verified in `nix develop`: `cargo test --offline --test sync` (15 passed), and
  `cargo clippy --offline --all-targets -- -D warnings` with and without `--features test-hooks` (passed).

## 16. Export and import

- [x] 16.1 Implement `export` (streamed by the server, written by the CLI to stdout or `--out`) and
  `import` (read by the CLI from stdin or `--in`, sent in batches, `on_conflict`, vector reuse only for
  the same configuration). Also add `import --wait` (memory-cli / Writes can wait for their
  embeddings), deferred from 10.1 (DEV-15): attach the wait to the committed batches through the
  existing server-side wait (`src/ops/wait.rs`), then tick 10.1. Tests in `tests/sync.rs`,
  `tests/cli.rs` and `tests/protocol.rs`:
  - `memory-sync / Export round-trips through import`
  - `memory-sync / Re-import skips existing memories`
  - `memory-sync / Different model re-embeds`
  - `memory-sync / Export to standard output or a file`
  - `memory-cli / Export file is written by the CLI`
  - `memory-cli / Interrupted import keeps committed batches`
  - `memory-server / Export stream`

  Also add the MCP tools `memory_export` and `memory_import` (admin toolset), deferred from 13.2
  (DEV-19): `memory_export` returns its JSONL inline in `structuredContent.jsonl` and writes nothing
  to disk; `memory_import` takes JSONL in its `jsonl` argument; each is limited to 5 MiB. The MCP
  tool list skips catalog entries marked `streaming` (`tools()` in `src/mcp.rs`, meant for
  `events.follow`), so a streamed `export` must still get its inline tool, and `memory-mcp / Parity
  check` must then list it. Test in `tests/mcp.rs`:
  - `memory-mcp / Inline export`

  `cargo test --offline --features test-hooks --test cli --test server --test sync --test records
  --test mcp --test protocol -- --test-threads=8`: 170 passed, including the test-hooks-only SIGINT
  recovery test. Carry-overs 3.3, 10.1 and 13.2 verified. See DEV-22 and DEV-23 for bulk edge cases.
  Reviewer (DEV-23): a skip-mode rerun restores the versions and vectors of memories committed by
  an interrupted run (`skip_replay_restores_versions_and_vectors`). DEV-22 (user decision (a)): the
  requirement now queues every other imported live memory, as the code does (`different_model_re_embeds`).
- [x] 16.2 Document the export format in `docs/export-format.md`, so that one-off scripts can convert
  other memory stores into memi JSONL. Verify: a hand-written JSONL file following the document
  imports with `memi import` against a `TestServer`.
  `cargo test --offline --test docs handwritten_export_format_example`: 1 passed (file and stdin).

## 17. Deployment, docs and checks

- [x] 17.1 Add `contrib/systemd/memi.service` and the NixOS module `nixosModules.memi` (user and system
  modes, `mcp.enable`, `mcp.host`, `mcp.port`, `mcp.tokenFile`, `settings` rendered to TOML). Verify:
  `systemd-analyze verify` passes on the unit, and a `nixosTest` in `nix/tests/memi.nix` starts the
  user service and runs `memi stats` as that user with exit 0.
  `systemd-analyze --user verify contrib/systemd/memi.service` (passed with an isolated `HOME`
  containing the built binary); `nix build .#checks.x86_64-linux.memi-nixos --no-link -L`
  (1 VM passed; service active, `stats` exit 0 as `alice`, MCP socket present). The VM passed again
  under `nix flake check` at `567f850`.
- [x] 17.2 Write the README's install, server, CLI and MCP sections and `docs/deploy.md` (systemd,
  NixOS, containers with `MEMI_MCP_*`, SSH tunnels). Verify: the README examples run through a doc
  test script. `cargo test --offline --test docs`: 7 passed, including `readme_quickstart`.
- [x] 17.3 Run an end-to-end check with a third-party MCP client: start `memi server start --mcp` in
  a temporary `MEMI_HOME`; with the MCP Inspector CLI (`npx @modelcontextprotocol/inspector --cli
  memi mcp …`) list tools, call `memory_remember` and `memory_recall`; confirm the memory in
  `memi stats`. Verify: exit 0 and the expected counts. Never use the user's running servers.
  Inspector 2.18.0 (`timeout 300 npx --yes --offline @modelcontextprotocol/inspector@2.18.0 --cli`,
  stdin closed): list and both calls exited 0; 17 tools, one recall hit with the stored ID, and
  `memi stats --scope inspector` reported total 1. Inspector's advisory schema portability diagnostics
  did not prevent the calls.
- [x] 17.4 Run the perf smoke (`tests/perf.rs`, `#[ignore]`) through a `TestServer`: 50k memories at
  256 and 768 dimensions. Verify: recall p50 and p95 are recorded under the task. If p95 exceeds
  150 ms at 256 dimensions, open a follow-up for ANN or quantization.
  In `nix develop`, `MEMI_PERF_COUNT=1000 cargo test --offline --test perf perf_smoke -- --ignored
  --nocapture` passed as a sizing trial. Separate bounded 50k runs with `MEMI_PERF_DIMS=256` and
  `MEMI_PERF_DIMS=768` passed (1 test each). Debug-build semantic recall, 50 measured requests per
  dimension: 256-d p50 550.35 ms / p95 560.99 ms; 768-d p50 625.69 ms / p95 634.77 ms. Debug builds
  compile sqlite-vec and SQLite unoptimized, so the target is judged on the release build (reviewer,
  `MEMI_PERF_DIMS=<d> cargo test --offline --release --test perf perf_smoke -- --ignored
  --nocapture`): 256-d p50 170.01 ms / p95 174.52 ms; 768-d p50 198.03 ms / p95 204.09 ms. The
  256-d p95 exceeded 150 ms. Removing the KNN's `rowid IN (…)` prefilter (an experiment only) gave
  256-d p50 21.38 ms / p95 23.90 ms, so the cost was that filter, not the distance scan.
  Fixed (user request): `nearest` (`src/retrieval/semantic.rs`), which also serves `similar` and
  near-duplicate detection, now runs the KNN on the scope partition alone and filters its rows
  afterwards, growing `k` and falling back to the exact scan as before (D9); test
  `semantic_filters_apply_after_the_knn` (`tests/retrieval.rs`) passes before and after. Release
  build after the fix: 256-d p50 21.70 ms / p95 24.62 ms; 768-d p50 49.33 ms / p95 53.46 ms (50
  measured requests each, 1 test passed per run). The 150 ms target is met; no ANN or quantization
  follow-up is needed beyond the existing "ANN indexes, once sqlite-vec 0.1.10 is stable".
- [x] 17.5 Run the three CI commands from 1.3, `nix build`, `nix flake check`, the parity tests,
  `openspec validate add-memi-memory-server --strict`, and a check that every scenario in the specs
  has exactly one test named after it in snake_case. Run everything locally in the Nix devShell;
  no PR or hosted run is required. Verify: all green, and no scenario lacks a test.
  - With `timeout` and `nix develop -c`, all 3 CI commands passed as recorded in 1.3.
    `nix build --no-link -L` ran its check phase (305 passed, 0 failed, 5 ignored).
    `nix flake check -L` ran the Linux NixOS VM check (1 passed, 0 failed; `/dev/kvm` accessible).
  - `cargo test --features test-hooks --test protocol catalog_protocol_and_cli_parity -- --exact`
    and `cargo test --features test-hooks --test mcp parity_check -- --exact` passed (1 each,
    0 failed). `openspec validate add-memi-memory-server --strict` passed (1 change, 0 errors).
  - Compared `cargo test --features test-hooks -- --list` with the spec headings using `awk`:
    266 scenarios matched exactly one compiled test each, 0 mismatches. Repeated titles were
    disambiguated by capability, and the digit-leading title uses a Rust identifier prefix (`_`).
  - Whole-change review at `770cf8f`, with `timeout` and `nix develop -c`: `cargo fmt --check`
    clean; `cargo clippy --all-targets -- -D warnings` with and without `--features test-hooks`,
    0 warnings; `cargo test --features test-hooks` 318 passed, 0 failed, 5 ignored;
    `nix build --no-link -L` check phase 305 passed, 0 failed, 5 ignored; `nix flake check -L`
    passed (NixOS VM 1/1); `openspec validate add-memi-memory-server --strict` passed. A script
    mapping every spec scenario to a test in a file its task names found 266 scenarios, 0
    missing, 0 in the wrong file. Design D4, D5, D8 and D16 and two docs were brought in line with
    the code (`--allow-scope`, `MEMI_DEADLINE`, `MEMI_READ_ONLY`, template and `chunk_chars`
    keys, bookkeeping meta keys, the DEV-8 fallback, import `wait_ms` and `disabled` waits).

## Workflow follow-up

- Archive the change after review and implementation: `openspec archive add-memi-memory-server`.
- Verify that the archived specs in `openspec/specs/` keep each capability's Purpose.
