## ADDED Requirements

### Requirement: Inputs that need Lua are hidden without it

While Lua is not built in or is switched off, tool schemas and descriptions SHALL leave out everything that needs it: `memory_lua_eval`, `memory_lua_write`, `operation`, `parameters`, `dry_run` and `max_answer_bytes` of `memory_write`, `max_answer_bytes` of `memory_query`, `lua` of `memory_saved` and `lua` of `memory_package`. The CLI SHALL keep its options, because it may talk to another server.

#### Scenario: The same tools with and without Lua
- **WHEN** a client lists all tools of a server with Lua on, switched off and not built in
- **THEN** only the first shows these tools and inputs, the other two lists are equal, and a call that sends such an input anyway fails with `lua_unavailable`

## MODIFIED Requirements

### Requirement: Ad hoc execution is a separate capability

The existing toolset policy SHALL distinguish `memory_lua_eval` (read-only `lua.eval`) and `memory_lua_write` (mutating `lua.write`, a preview with `dry_run: true`). Expose them only with execution enabled and the corresponding tool selected, including unrestricted admin. Neither tool belongs to the built-in reader, contributor or default. Inputs SHALL be `lua`, `scopes`, optional `parameters` and `max_answer_bytes`, and only for writes `dry_run`. No identity or profile-specific program logic is required.

#### Scenario: Authoring does not expand everyday profiles
- **WHEN** execution is enabled and a reader, contributor, unrestricted admin and profile allowing evaluation but not ad hoc writes list tools
- **THEN** the first two retain six and seven tools, admin sees both additions and the custom profile can evaluate a read but cannot submit even a mutation preview

#### Scenario: Data permissions remain the caller's
- **WHEN** a session permitted to evaluate but restricted to one scope tries a wildcard, an explicitly forbidden scope or a host operation not allowed to that session
- **THEN** wildcard results stay inside the permitted scope and disallowed requests fail without revealing hidden data, even when called indirectly

#### Scenario: Disabled execution has no callable MCP surface
- **WHEN** Lua is unavailable or the server is read-only
- **THEN** unavailable execution tools are not listed, read-only sessions cannot mutate or preview writes and passive evaluation remains possible only where enabled and permitted

### Requirement: Saved programs use ordinary tools

`memory_query`, `memory_write` and `memory_catalog` SHALL run views, invoke operations and inspect definitions under caller policy. Publishing via `memory_saved` and `memory_package` SHALL stay outside primary toolsets. `memory_saved` maps `saved.add` and `saved.remove` to the actions `add` and `remove`; `add` takes `scope`, optional `expected_version` and exactly one of `lua` (the text of a self-describing file) and `view` (an object with `name`, `description`, `query` and optional `parameters` and `columns`). `memory_view` and `memory_operation` SHALL NOT exist. Readers SHALL NOT mutate or preview.

#### Scenario: Same everyday interface after installation
- **WHEN** a package with both kinds of program is bound
- **THEN** the six reader tools and seven contributor tools are unchanged, readers can run allowed views, contributors can also invoke allowed operations and neither can install definitions or submit source by default

#### Scenario: Publishing and evaluating are independent
- **WHEN** one custom profile can publish a local view but not run ad hoc scripts, and another can evaluate but not save
- **THEN** neither gains the missing tool or access to definitions outside its effective scopes

#### Scenario: An agent saves both kinds
- **WHEN** an admin session adds a Lua file as `lua` and a declarative view as `view`, then sends both in one call or a path instead of the text
- **THEN** the first two are saved as by the CLI, and the others are refused without a change

### Requirement: Every CLI operation is an MCP tool

Every operational request SHALL map to a tool in the unrestricted admin catalog. Primary tools use `memory_<command>`. Groups use an `action`; maintenance keeps individual `memory_<subcommand>` tools. Package reads use `memory_catalog`, package changes `memory_package`, changes to saved views and operations `memory_saved`. CLI-only commands remain `saved show` (a catalog read printed as a file), serve, server, mcp, exec, config, completions, version and help. Request names use snake case.

#### Scenario: Parity check
- **WHEN** the operation registry and admin tools are compared
- **THEN** every operational request has a single canonical mapping, without one tool per package, type or view

#### Scenario: Same result as the CLI
- **WHEN** `memi query --scope s` and `memory_query` with `{"scopes":["s"]}` run on the same state
- **THEN** structured results agree apart from the CLI `ok` envelope

#### Scenario: Split groups map to two tools
- **WHEN** an admin lists definitions, binds software and creates a saved view
- **THEN** the calls use `memory_catalog`, `memory_package` and `memory_saved` respectively and the catalog cannot mutate definitions

### Requirement: Tools are grouped into toolsets

The `agent` toolset SHALL be exactly `memory_context`, `memory_recall`, `memory_get`, `memory_write`, `memory_query`, `memory_catalog` and `memory_history`. `admin` adds the other operational tools. Built-in `default` SHALL select `agent` without maintenance actions hidden inside `memory_write`.

#### Scenario: Default toolset
- **WHEN** a default agent connects before and after new packages are installed
- **THEN** it sees the same seven tools and callable schemas without per-domain tools

#### Scenario: All tools
- **WHEN** an unrestricted admin session lists tools
- **THEN** it also sees `memory_purge`, `memory_embeddings`, `memory_graph`, `memory_used` and `memory_doctor`

#### Scenario: Vocabulary and entity changes are admin tools
- **WHEN** `default` and `admin` sessions list tools
- **THEN** both offer the catalog and only admin offers `memory_package`, `memory_saved` and `memory_entity`

### Requirement: Tools carry accurate annotations

`readOnlyHint` SHALL be true for operations that do not alter domain data or settings, including usage-only operations. `destructiveHint` SHALL cover write, maintenance actions that remove or invalidate, entity edits and package/view changes that can replace earlier data. `idempotentHint` SHALL identify reads except `memory_used`, and idempotent link, restore, entity and package operations, not general writes. `openWorldHint` SHALL be false.

#### Scenario: Read-only tools for plan modes
- **WHEN** a client lists primary tools
- **THEN** only `memory_write` is mutating and it is not advertised as idempotent

#### Scenario: Admin tool annotations
- **WHEN** an admin compares tools
- **THEN** `memory_package` and `memory_saved` are mutating while `memory_catalog` and `memory_query` are read-only

### Requirement: Computed JSON has an explicit rendering

For computed views and operations only, `--text` and MCP text SHALL render the result object as JSON rather than record lines. The structured response and opt-in `outputSchema` SHALL distinguish computed `value`, ordinary `items` and normal write results. Operation errors remain tool errors. Updating packages SHALL NOT require regenerating a tool schema per definition.

#### Scenario: Non-record results survive transport
- **WHEN** a view returns null or a nested array and an operation returns a count
- **THEN** CLI and MCP convey the values and version, with parseable text, schema-valid structured content when enabled and no fabricated record, and declarative views still use record rows and footers
