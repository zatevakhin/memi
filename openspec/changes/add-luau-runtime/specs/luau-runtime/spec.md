## Purpose

Execute a caller-supplied Luau program against existing memi operations, without installing code or granting new data access.

## ADDED Requirements

### Requirement: Execution is optional twice

The default build SHALL omit the interpreter and its build dependencies. Cargo feature `lua` SHALL enable embedded Luau independently of `ui`. A capable server SHALL execute only when `[lua] enabled = true`; default off. `memi server status` SHALL distinguish compiled support and effective enablement. Disabled builds and servers SHALL still open the same current store and support ordinary operations.

#### Scenario: Build matrix and runtime switch
- **WHEN** the server is built with neither feature, `ui` alone, `lua` alone and both, and each starts with the switch off and on
- **THEN** only builds with `lua` and the switch on execute a script, no build needs a system interpreter, and status distinguishes missing support from disabled execution

#### Scenario: A disabled server is usable
- **WHEN** a caller uses `memi lua eval --in -` against an unavailable runtime, then `memi query` against the same server
- **THEN** evaluation exits 2 with `lua_unavailable`, no program runs and ordinary query succeeds

### Requirement: Source is evaluated only on request

`memi lua eval --scope S --in FILE` or `--in -` SHALL send text to `lua.eval` and return `value` in the normal result envelope. `--parameters` SHALL accept a JSON object exposed as `args`, default `{}`. Default evaluation SHALL be passive and read-only. Source and parameters SHALL NOT be saved, logged, copied to events or treated as templates. The server SHALL accept no script path or bytecode.

#### Scenario: An expression is not an installation
- **WHEN** stdin contains `return args.n * 2` and `memi lua eval --scope demo --in - --parameters '{"n":21}'` runs
- **THEN** it exits 0 with `value:42`, catalog and usage are unchanged after restart and no definition or event has appeared

#### Scenario: Source errors are actionable
- **WHEN** a client sends invalid syntax, malformed parameters or compiled bytecode
- **THEN** the CLI exits 1 with `invalid_argument`, locating a syntax error by line, and no store change occurs

### Requirement: Every invocation is isolated and bounded

Each top-level invocation SHALL run with fresh Luau state. Only safe computation and the documented memi bindings SHALL be available. Deny file, process, network, dynamic loading, environment and direct database access. Enforce finite execution, VM memory, input, host work and output budgets across all calls including protected calls and nested views. Limits SHALL abort even if the script attempts to catch the error. No incomplete exact result may be reported as success.

#### Scenario: No shared state or arbitrary I/O
- **WHEN** one program assigns a global and another reads it, or a program attempts to load code, replace a host binding or access a file
- **THEN** no global survives, protected operations are unavailable, no external effect occurs and the next request still succeeds

#### Scenario: Bounded failure releases the writer
- **WHEN** a script loops under `pcall`, exhausts memory, reads or writes too many rows, exceeds output limits or is interrupted mid-write
- **THEN** the invocation fails with `lua_limit` (exit 3) or the ordinary timeout/interruption error (exit 4), rolls back everything and a second client can immediately write after failure

### Requirement: Use one passive snapshot and existing data shapes

`memi.get(id)`, `memi.history(id)`, `memi.query(filters)`, `memi.view(name, parameters)`, `memi.catalog(request)`, `memi.stats(request)` and `memi.graph(request)` SHALL use the caller's policy and one consistent snapshot. Single get returns one record; exact query and declarative view return row iterators with automatic paging. Others use ordinary structured responses. Nested requests SHALL NOT broaden outer scopes or expose hidden IDs, definitions, counts or relations. No read records usage.

#### Scenario: Complete iteration with concurrent changes
- **WHEN** a program iterates more than 100 matching records by typed order through both query and a declarative view while another client changes the store
- **THEN** it sees the same original ordered IDs once per traversal, with consistent get, history, catalog and stats answers and no new usage

#### Scenario: A graph is not an unrestricted search
- **WHEN** `memi.graph({node=args.node,depth=2})` runs under a scope narrower than the caller's normal policy
- **THEN** only eligible nodes and edges appear, ordinary graph bounds and `truncated` survive and a hidden record cannot be read by passing its ID to another binding

### Requirement: Retrieval modes respect the transaction boundary

Read-only scripts SHALL support `memi.recall(request)`, `memi.context(request)` and `memi.similar(request)` with the normal modes, scopes, scores, warnings, truncation and degradation. Only the server's existing embedding client MAY make a retrieval request. In a mutation, including preview, allow explicit keyword recall, queryless context and similarity by stored ID only; reject other retrieval forms before contacting an endpoint.

#### Scenario: Semantic results compose with exact reads
- **WHEN** a script recalls using hybrid and semantic modes, requests task context and compares by text against a fake embedding endpoint
- **THEN** responses agree with the corresponding passive operations, including hybrid fallback on endpoint failure, and waiting for embeddings holds no write lock

#### Scenario: No inference while writing
- **WHEN** a writing script attempts hybrid or semantic recall, task context or text similarity after an edit, even through a nested view
- **THEN** it fails with `invalid_argument`, no endpoint request or data change occurs, while a script using only the local alternatives can complete

### Requirement: Mutation is explicit and atomic

`memi lua eval --dry-run` and `memi lua eval --write` SHALL use `lua.write` with `mode` `preview` and `commit` respectively in one literal scope. Require exactly one write mode for that method. Only mutation programs MAY call `memi.write(request)` and `memi.link(request)`. Apply ordinary validation, conflict, managed-source and idempotency rules. All reads see earlier changes. A failed mutation, fatal budget violation, invalid result or uncaught error SHALL abort the entire invocation.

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
- **WHEN** a default evaluation calls `memi.write`, a script attempts maintenance or a writer supplies another scope, both CLI modes or no mutation mode to `lua.write`
- **THEN** execution is refused without effects; specifying a mode cannot override a read-only session

### Requirement: A script returns one JSON value

Script results SHALL represent JSON objects, arrays, strings, finite numbers, booleans and null without executing returned content. Preserve JSON null and array identity when round-tripping parameters. A plain empty table denotes an object. Unsupported or lossy conversions SHALL fail before commit, not silently coerce or omit fields.

#### Scenario: Preserve computed data
- **WHEN** a script returns a nested object containing a sum, false, zero, a string, an input null, an empty array and a dense one-based list
- **THEN** MCP structured content and CLI JSON convey the same value with each JSON type intact

#### Scenario: Unrepresentable data is not a successful write
- **WHEN** a mutation returns a cyclic table, mixed-key table, non-finite number or function, or receives an integer that cannot round-trip exactly
- **THEN** the operation fails with a conversion diagnostic, nothing commits and the result is never served as partial JSON
