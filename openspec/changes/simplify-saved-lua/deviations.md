# Deviations

## Owner summary (decided; full rulings in deviations-archive.md)

- DEV-33: Add and named calls block outer bindings. Ad hoc evaluation recognizes a file only on return; earlier reads are possible, but mutations roll back.
- DEV-34: A leading `{` selects JSON. Show uses catalog view detail, then operation detail only on `not_found`; errors go to stderr, not the redirected file.
- DEV-35: Superseded for CLI source diagnostics by the operator's update (DEV-45). Server errors still use the ordered `lua[index]` and line or the duplicate name, without sending paths. Package authors use `lua_files`, not `operations`.
- DEV-36: Without Lua, import portable definitions for passive browser inspection. Only the live late-reply scenario needs Lua.
- DEV-37, DEV-38 and DEV-41–43: Shared red fixtures and staged handoffs were accepted, not a waiver of final verification. Measurements and replay evidence follow below. Task 4.2 is separate.
- Public changes: use `saved add/show/remove`, `memory_saved`, unprefixed file names, `lua`, `dry_run` and `version`. Omitting `dry_run` commits a write. Export `revision` and record `definition_revision` stay unchanged. Lua defaults to off, 10,000 rows and 131,072 answer bytes; the UI requests 1,048,576 bytes.
- DEV-39: Keep the 128-bit answer size counter. At `u128::MAX`, report a lower bound and refuse the answer.
- DEV-40: Keep the ordinary request timeout message (`request deadline elapsed`) without a numeric deadline. Lua resource errors report their own limits.

## Review verification (no deviation)

- Review tree `d842b5799b50e529ba94c10219d454536da72d32`: same-source Linux Docker builds with eight Cargo jobs, differing only by `--features lua`, measured 130,221,154 bytes without and 132,888,370 bytes with Lua (+2,667,216 bytes, 2.54 MiB). The latter reported compiled in both states. Default evaluation exited 2 with `lua_unavailable`; enabling returned 42. Ordinary query worked in both.
- Release image, fresh store, 10,000 notes with 2,048-byte text: count 10,000 in 0.864 s, peak server RSS 30,352 KiB through the response including seeding. No deadline change.
- Staged writes rolled back on row, host-call, answer, VM, execution, mutation and JSON-depth limits. A new client could write after each. Oversized local and package operation answers failed in preview and commit. Deleting source preserved exact show output; an escaping package symlink was refused. A no-Lua binary imported the export, showed exact source, refused invocation and removed the operation.
- Restored the package unavailable assertion (DEV-36). Both browser variants passed; reviewed both themes at both sizes. Added the documented JSON command round trip to both builds. Source-size failures now give the existing evaluation guidance on add, package read and definition validation, preserving error codes and paths.

## Coder verification notes (no deviation)

- 2.1: The 10,000 x 2 KiB release count was 0.823 s wall time and 32,024 KiB peak server RSS, as recorded in `deviations-archive.md`. The debug regression now extends only the test socket's read timeout (35 s); all four row tests passed and the server deadline remains 30 s.
- 3.1: Built the source at local commit `b82b7d7` (0.3.0), saved a JSON view with the old CLI, and exported it. The imported view runs under the new CLI with `version: 1`, and the saved-view export record, including `revision`, is unchanged. The actual export is the `tests/sync.rs` fixture.
- 4.1: Docker image sizes from `docker image inspect` on Linux x86-64: 130,210,474 bytes before, 132,832,274 with Lua, +2,621,800 bytes (2.50 MiB). Without settings, status reported compiled/disabled, evaluation failed with exit 2 `lua_unavailable`, and ordinary query succeeded. With `[lua] enabled = true`, status reported compiled/enabled and evaluation returned `42`.
- DEV-36 implementation: The passive inspection scenario keeps its Lua assertions and imports schema-4 fixtures without Lua, testing unavailable execution, package and local source inspection, Home pins and declarative reads. The separate late-reply test still needs live execution.
- 4.3: Coder tree `6b521f9a72e5fe53d0cf1e5743232212bad8ee2e`: 700 Rust tests passed without Lua and 777 with it (8 ignored each); 101 UI unit tests passed; Playwright passed 96 without Lua (late-reply only skipped) and 97 with it. Reviewed desktop and phone screenshots, light and dark, for both builds. Manual CLI checks round-tripped JSON, a Lua view and a Lua operation, previewed a write, and checked row, answer, host call, VM, execution and JSON-depth diagnostics.
- 4.2: A safe wrapper around native `pcall` checked the host latch and typed callback errors after the body and, for `xpcall`, separately after the handler. Of 18 unchanged tests, `lua_rollback_protected_memory`, `lua_rollback_protected_handler_memory`, and `bounded_failure_releases_the_writer` failed: real allocator failures returned `false` with an ordinary string, losing the VM status and permitting commits. Matching the string would misclassify `error("not enough memory", 0)`. Kept the raw `LUA_ERRMEM` checks, scoped and documented each unsafe operation, and reran the same 18 tests successfully. An isolated CLI probe confirmed that the same user-raised string is catchable via `pcall` and in both `xpcall` phases. Route the protected-call diff to the independent Rust unsafe-code reviewer.
