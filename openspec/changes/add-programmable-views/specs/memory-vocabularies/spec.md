## MODIFIED Requirements

### Requirement: Packages describe data rather than code

Each kind SHALL have a description. A type SHALL name a kind, description, behavior (`record`, `current` or `event`) and named scalar fields with optional descriptions, required flags and valid defaults. Supported fields are `string`, `integer`, `number`, `boolean`, `enum` with `values`, `date` (calendar YYYY-MM-DD), `datetime` (RFC 3339) and `entity` with `accepts` alternatives. Type rules, defaults, projections and declarative queries SHALL NOT execute expressions, inherit definitions or coerce strings to numbers. Only explicitly invoked Luau views and operations can execute code.

#### Scenario: Check a definition before use
- **WHEN** apply receives an unknown field type, default outside an enum, duplicate field, missing kind definition or malformed derived edge
- **THEN** it reports the definition path and reason, commits nothing and retains the prior usable package

#### Scenario: A person and an agent can participate
- **WHEN** a responsibility field accepts person, agent or org but the target scope has only person and org active
- **THEN** these alternatives work, the catalog lists them as usable and a supplied `agent` is unresolved until available and explicitly corrected, never silently created

## ADDED Requirements

### Requirement: Explicit program definitions are portable

Package `views` and `operations` SHALL have distinct names, descriptions, optional typed parameters and one `lua` body or, for views only, a `query`. Never run definitions on apply, bind, import, startup or discovery. Validate structure and preserve source even without Luau. With execution enabled, check syntax before publication and again on execution.

#### Scenario: Installation is not invocation
- **WHEN** a package includes a valid operation that writes a note and a view whose body raises an error, and an admin applies and binds it
- **THEN** both definitions are discoverable, no note is created and the error occurs only when that view is invoked

#### Scenario: Malformed update is atomic
- **WHEN** an enabled server receives a definition with invalid syntax, duplicate view and operation names or both `lua` and `query`
- **THEN** apply fails with `invalid_argument` identifying the offending definition and line where applicable, and the previous package revision remains usable

### Requirement: Only the submitting CLI resolves files

For `memi package apply --in FILE`, `memi view save --in FILE` and `memi operation save --in FILE`, the CLI MAY accept `lua_file` instead of `lua`. It SHALL read a bounded regular UTF-8 file relative to the definition file and send only inline source. Refuse absolute paths, traversal or symlink escape outside that directory. Control, MCP and imported definitions SHALL never interpret paths as code references.

#### Scenario: Equivalent sources have one revision
- **WHEN** equivalent inline and adjacent-file JSON, YAML and TOML packages are applied from a different working directory
- **THEN** matching source yields an unchanged package revision, changing source bumps the revision and the program still runs after removing the files

#### Scenario: Refuse unsafe or ambiguous file references
- **WHEN** the file is absent, escapes the definition directory, is invalid text, both forms are provided or `memory_package` supplies `lua_file`
- **THEN** the request fails before changing the store, names the invalid field and the server opens no client file
