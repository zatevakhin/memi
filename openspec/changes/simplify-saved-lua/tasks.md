## 1. The file is the definition

- [x] 1.1 Read a self-describing Lua file: run the outer part without `memi` calls and outside the write transaction, check the table, keep the source text and what it says. Cover A Lua file describes itself and Adding a file only reads its table in `tests/lua.rs`, including a loop, memory exhaustion and a refused `memi` call in the outer part.
- [x] 1.2 Call `run` for saved views, operations, nested views and `memi lua eval`; keep `args` for plain scripts. Verify Try the file you are going to save, Nested view execution stays within one request (unchanged) and Save is not execution in `tests/lua.rs`.
- [x] 1.3 Replace `view.*` and `operation.*` by `saved.add` and `saved.remove`, with `memi saved` and `memory_saved`; remove the old commands and tools. Verify One command saves views and operations, One command for saved files and An agent saves both kinds in `tests/cli.rs`, `tests/mcp.rs` and `tests/protocol.rs`, on servers with and without Lua.
- [x] 1.4 Add `memi saved show`. Verify A saved file comes back as a file in `tests/cli.rs` by comparing bytes.
- [x] 1.5 Take `lua_files` in packages and refuse Lua inside `views` and `operations`. Verify Explicit program definitions are portable and Only the submitting CLI resolves files in `tests/package_files.rs`, `tests/vocab.rs` and `tests/sync.rs`, including import into a server without Lua.

## 2. Limits

- [x] 2.1 Accept `limit` in `memi.query`, add `[lua] max_rows` and let the data budget follow it. Verify The latest ten of many and Count a whole store in `tests/lua.rs`. Measure the 10,000 records of 2 KB in a release build and note time and peak memory in the deviations; if the run does not fit the default deadline of 30 seconds, stop and report instead of changing a limit.
- [x] 2.2 Limit answers with `[lua] max_answer_bytes`, `max_answer_bytes` and `--max-answer-bytes`; the UI asks for the maximum. Verify An answer has a size limit in `tests/lua.rs`, `tests/mcp.rs` and `tests/cli.rs`, and People see the whole answer in `tests/ui_api.rs`.
- [x] 2.3 Give Lua resource limit errors their values and guidance as in the table in `design.md`. Keep the ordinary request timeout error for elapsed time. Verify the Lua limit texts in `tests/lua.rs`.

## 3. Names and visibility

- [x] 3.1 Use `lua`, `dry_run` and `version` as in `design.md`, also in change events and the UI; keep the export format and `definition_revision`. Verify that an export made by 0.3.0 with a saved view imports and runs in `tests/sync.rs`.
- [x] 3.2 Hide inputs and tools that need Lua while it is off. Verify Inputs that need Lua are hidden without it in `tests/mcp.rs`.
- [x] 3.3 Say "Lua" everywhere and move everything about it to `docs/reference/lua.md`, with the one explanation of Luau. Update README, changelog (with the breaking changes and what to use instead), reference pages, the skill and the example files. Verify One place explains Luau and every documented command in `tests/docs.rs`.

## 4. Build and safety

- [x] 4.1 Build the Docker image with `lua`. Verify Lua in the Docker image by building and starting it; note the change in image size in the deviations.
- [x] 4.2 Try the safe `pcall` wrapper of decision 10 against the present tests for protected calls, memory, time, cancellation, rollback and error identity. Keep whichever passes; if that is the unsafe code, write the reason and the soundness of each block next to it. Have this part reviewed on its own by a reviewer with Rust guidelines on unsafe code.
- [x] 4.3 Run formatting, lints and all tests without and with `lua`, the UI checks and browser tests, and compare the result once more with the proposal as a user: save each kind of file, get it back, exceed each limit, and read every new message. Import portable program fixtures in the no-Lua browser run to verify passive inspection and unavailable execution without changing existing test names or assertions (DEV-36).

### Staged verification (DEV-41–43)

The release measurement is in `deviations-archive.md`. Repeat the debug count with a client timeout that allows the normal server deadline (2.1). Replay a real 0.3.0 export, not just a current round trip (3.1). Resolve the transition failures listed in DEV-43 before final acceptance; the partial checks do not replace 4.3.
