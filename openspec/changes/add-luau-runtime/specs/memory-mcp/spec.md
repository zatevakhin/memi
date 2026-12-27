## ADDED Requirements

### Requirement: Ad hoc execution is a separate capability

The existing toolset policy SHALL distinguish `memory_lua_eval` (read-only `lua.eval`) and `memory_lua_write` (mutating `lua.write`, explicit `mode:preview` or `mode:commit`). Expose them only with execution enabled and the corresponding tool selected, including unrestricted admin. Neither tool belongs to the built-in reader, contributor or default. Inputs SHALL be `script`, `scopes`, optional `parameters` and only for writes `mode`. No identity or profile-specific program logic is required.

#### Scenario: Authoring does not expand everyday profiles
- **WHEN** execution is enabled and a reader, contributor, unrestricted admin and profile allowing evaluation but not ad hoc writes list tools
- **THEN** the first two retain six and seven tools, admin sees both additions and the custom profile can evaluate a read but cannot submit even a mutation preview

#### Scenario: Data permissions remain the caller's
- **WHEN** a session permitted to evaluate but restricted to one scope tries a wildcard, an explicitly forbidden scope or a host operation not allowed to that session
- **THEN** wildcard results stay inside the permitted scope and disallowed requests fail without revealing hidden data, even when called indirectly

#### Scenario: Disabled execution has no callable MCP surface
- **WHEN** Lua is unavailable or the server is read-only
- **THEN** unavailable execution tools are not listed, read-only sessions cannot mutate or preview writes and passive evaluation remains possible only where enabled and permitted

### Requirement: Evaluation is transport independent

CLI, control and enabled MCP transports SHALL share execution semantics, normal operation errors and return data. `memory_lua_eval` SHALL be read-only; `memory_lua_write` SHALL NOT be advertised as read-only or idempotent. Return a JSON text rendering as well as `structuredContent`, including false and null. Script failures SHALL be tool errors, not malformed transport errors. The UI SHALL NOT accept source for evaluation.

#### Scenario: One script across clients
- **WHEN** equivalent permitted calls run over a local socket, `/api`, an HTTP MCP session and the stdio bridge
- **THEN** value and error semantics match, text parses as the result, optional output schemas accept it and `POST /ui/api/lua.eval` and `POST /ui/api/lua.write` return 404
