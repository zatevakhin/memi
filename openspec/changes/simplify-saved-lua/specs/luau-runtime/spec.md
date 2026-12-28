## ADDED Requirements

### Requirement: A Lua file describes itself

A saved Lua program SHALL be one file that returns a table with `type` (`view` or `operation`), `name` (without prefix), `description`, optional typed `parameters` and a function `run`. Other keys SHALL be refused by name. Running the program SHALL call `run` with the validated parameters as its only argument.

#### Scenario: Mistakes in the table are named
- **WHEN** a file has the key `paramters`, no `run`, an unknown `type`, the name `local.total` or returns a number
- **THEN** it is refused with `invalid_argument` naming the key and what is expected, for the name also that it takes no prefix

#### Scenario: Top-level helpers work
- **WHEN** a file defines local functions and `local query = memi.query` before it returns the table, and `run` uses them
- **THEN** it can be added and run, and two runs share no state

### Requirement: Adding a file only reads its table

To read the table, memi SHALL run the outer part of the file in the sandbox under the usual limits, outside any write transaction. It SHALL NOT call `run`, and SHALL refuse every `memi.*` call made in the outer part, there and on every later run. The type, name, description and parameters recorded when the file was added SHALL apply.

#### Scenario: Adding reads the file but does not run it
- **WHEN** an operation file whose `run` writes a note is added, and then a file that calls `memi.query` or loops forever in its outer part
- **THEN** the first is saved and no note exists; the second is refused with the line and "use memi inside run", or with `lua_limit`, nothing is saved and other clients could write meanwhile

### Requirement: An answer has a size limit

The `value` of an evaluation, computed view or operation SHALL be at most `[lua] max_answer_bytes` bytes as JSON, default 131072. A caller MAY set `max_answer_bytes` (CLI `--max-answer-bytes`) for one request, up to 1048576, above or below the server's setting. Only the outermost program is measured. A longer answer SHALL fail with `lua_limit`, never be cut, and SHALL state its size, the limit, how to return less and how to ask for more. An operation that fails this way SHALL commit nothing.

#### Scenario: Too much for the context
- **WHEN** a view returns a string that takes 153602 JSON bytes, and the caller repeats the call with `max_answer_bytes` 153602
- **THEN** the first call fails naming both sizes, the parameter and its maximum, and the second returns the whole value

#### Scenario: A long answer does not half-write
- **WHEN** an operation changes a record and returns more than the limit, as a preview and for real
- **THEN** both fail with the same error and the record is unchanged

#### Scenario: The limit is not for other requests
- **WHEN** `max_answer_bytes` is given with an ordinary query, a declarative view, an ordinary write or a value above the maximum
- **THEN** the request fails with `invalid_argument` before anything runs

### Requirement: People read the word Lua

CLI help, messages, tool descriptions, the web UI, the README and the documentation SHALL say "Lua". One page, `docs/reference/lua.md`, SHALL hold everything about Lua and SHALL explain once that memi runs Luau, with a link and the differences that matter to someone who knows ordinary Lua. Other pages SHALL link to it.

#### Scenario: One place explains Luau
- **WHEN** help, tool descriptions, error messages, the UI and all pages under `docs` and the README are searched for "Luau"
- **THEN** only `docs/reference/lua.md` has it

## MODIFIED Requirements

### Requirement: Execution is optional twice

The default Cargo build SHALL omit the interpreter and its build dependencies. Cargo feature `lua` SHALL enable embedded Lua independently of `ui`. The published Docker image SHALL be built with it. A capable server SHALL execute only when `[lua] enabled = true`; default off, also in the image. `memi server status` SHALL distinguish compiled support and effective enablement. Disabled builds and servers SHALL still open the same current store and support ordinary operations. When execution is enabled, memi SHALL NOT ask for confirmation or elicit input before running Lua.

#### Scenario: Build matrix and runtime switch
- **WHEN** the server is built with neither feature, `ui` alone, `lua` alone and both, and each starts with the switch off and on
- **THEN** only builds with `lua` and the switch on execute a script, no build needs a system interpreter, and status distinguishes missing support from disabled execution

#### Scenario: A disabled server is usable
- **WHEN** a caller uses `memi lua eval --in -` against an unavailable runtime, then `memi query` against the same server
- **THEN** evaluation exits 2 with `lua_unavailable`, no program runs and ordinary query succeeds

#### Scenario: Lua in the Docker image
- **WHEN** the image starts without settings, and then with `[lua] enabled = true`
- **THEN** status shows Lua compiled and disabled, then enabled, and only the second evaluates a script

### Requirement: Source is evaluated only on request

`memi lua eval --scope S --in FILE` or `--in -` SHALL send text as `lua` to `lua.eval` and return `value` in the normal result envelope. `--parameters` SHALL accept a JSON object, default `{}`. A plain script gets it as the global `args`. A file that returns a table with a function `run` SHALL be checked and run like a saved program, with its declared parameters validated. Default evaluation SHALL be passive and read-only. Source and parameters SHALL NOT be saved, logged, copied to events or treated as templates. The server SHALL accept no script path or bytecode.

#### Scenario: An expression is not an installation
- **WHEN** stdin contains `return args.n * 2` and `memi lua eval --scope demo --in - --parameters '{"n":21}'` runs
- **THEN** it exits 0 with `value:42`, catalog and usage are unchanged after restart and no definition or event has appeared

#### Scenario: Source errors are actionable
- **WHEN** a client sends invalid syntax, malformed parameters or compiled bytecode
- **THEN** the CLI exits 1 with `invalid_argument`, locating a syntax error by line, and no store change occurs

#### Scenario: Try the file you are going to save
- **WHEN** a view file is evaluated and then added and queried with the same parameters, and an operation file is evaluated without a write mode, with `--dry-run` and with `--write`
- **THEN** both view answers are equal, the operation is refused without a mode and named as an operation, previewed with the second and committed with the third, and evaluation saves no definition

### Requirement: Every invocation is isolated and bounded

Each top-level invocation SHALL run with fresh Lua state. Only safe computation and the documented memi bindings SHALL be available. Deny file, process, network, dynamic loading, environment and direct database access. Enforce finite execution, VM memory, input, host work and output budgets across all calls including protected calls and nested views. One invocation SHALL select at most `[lua] max_rows` rows, default 10000, and the data it may read SHALL grow with that setting. Limits SHALL abort even if the script attempts to catch the error, and SHALL name the limit, its value and, where there is one, the way to stay below it or raise it. No incomplete exact result may be reported as success.

#### Scenario: No shared state or arbitrary I/O
- **WHEN** one program assigns a global and another reads it, or a program attempts to load code, replace a host binding or access a file
- **THEN** no global survives, protected operations are unavailable, no external effect occurs and the next request still succeeds

#### Scenario: Bounded failure releases the writer
- **WHEN** a script loops under `pcall`, exhausts memory, reads or writes too many rows, exceeds output limits or is interrupted mid-write
- **THEN** the invocation fails with `lua_limit` (exit 3) or the ordinary timeout/interruption error (exit 4), rolls back everything and a second client can immediately write after failure

#### Scenario: Count a whole store
- **WHEN** a script visits all of 10,000 records of about 2 KB each with the default settings, then one more record is added, then `max_rows` is raised
- **THEN** the first run counts all of them, the second fails naming `limit` and `[lua] max_rows`, and the third succeeds

### Requirement: Use one passive snapshot and existing data shapes

`memi.get(id)`, `memi.history(id)`, `memi.query(filters)`, `memi.view(name, parameters)`, `memi.catalog(request)`, `memi.stats(request)` and `memi.graph(request)` SHALL use the caller's policy and one consistent snapshot. Single get returns one record; exact query and declarative view return row iterators with automatic paging. `memi.query` SHALL accept `limit`, from 1 to the row limit, and then select and count only that many rows in the requested order. Others use ordinary structured responses. Nested requests SHALL NOT broaden outer scopes or expose hidden IDs, definitions, counts or relations. No read records usage.

#### Scenario: Complete iteration with concurrent changes
- **WHEN** a program iterates more than 100 matching records by typed order through both query and a declarative view while another client changes the store
- **THEN** it sees the same original ordered IDs once per traversal, with consistent get, history, catalog and stats answers and no new usage

#### Scenario: A graph is not an unrestricted search
- **WHEN** `memi.graph({node=args.node,depth=2})` runs under a scope narrower than the caller's normal policy
- **THEN** only eligible nodes and edges appear, ordinary graph bounds and `truncated` survive and a hidden record cannot be read by passing its ID to another binding

#### Scenario: The latest ten of many
- **WHEN** more records match than `max_rows` allows and a script calls `memi.query({limit=10})`, then with `limit` 0
- **THEN** the first gives the ten newest and uses ten rows of the budget, and the second fails with `invalid_argument`

### Requirement: Mutation is explicit and atomic

`memi lua eval --dry-run` and `memi lua eval --write` SHALL use `lua.write` in one literal scope, with and without `dry_run: true`. Only mutation programs MAY call `memi.write(request)` and `memi.link(request)`. Apply ordinary validation, conflict, managed-source and idempotency rules. All reads see earlier changes. A failed mutation, fatal budget violation, invalid result or uncaught error SHALL abort the entire invocation.

#### Scenario: Preview before changing data
- **WHEN** a preview creates a record, patches another with `expected_version`, links them and reads them back
- **THEN** it sees those changes, returns `value`, `committed:false` and ordered `changes` identifying actions, affected IDs, changed fields and validation issues, but leaves no rows, history, keys, links, queued jobs or events

#### Scenario: Commit and version conflict
- **WHEN** a caller repeats that program with `--write` and the original expected versions
- **THEN** unchanged inputs commit together with `committed:true` and ordinary events and indexing; if a target was edited meanwhile the caller gets `conflict` and no script changes commit

#### Scenario: Protected errors cannot commit half a change
- **WHEN** the last mutation fails inside `pcall`, or `error()` aborts after valid writes
- **THEN** all changes roll back, the caller receives the original operation error or `lua_error` with a visible source line and no successful commit is reported

#### Scenario: No implicit write or extra authority
- **WHEN** a default evaluation calls `memi.write`, a script attempts maintenance, or a writer supplies another scope or both CLI modes
- **THEN** execution is refused without effects; `lua.write` cannot override a read-only session
