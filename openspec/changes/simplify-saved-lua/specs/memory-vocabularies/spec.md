## MODIFIED Requirements

### Requirement: Explicit program definitions are portable

A package SHALL take its Lua programs as self-describing files. `views` SHALL hold only declarative views, and `operations` SHALL NOT be a section people write. Each program becomes `PACKAGE.NAME`, a view or an operation as its file says. Names SHALL be distinct within the package. Applying a package with Lua files SHALL need a server that can run Lua, SHALL read each file's table without calling `run`, and SHALL be all or nothing. Bind, import, startup and discovery SHALL run nothing, and import SHALL preserve programs also without Lua.

#### Scenario: Installation is not invocation
- **WHEN** a package includes a valid operation that writes a note and a view whose `run` raises an error, and an admin applies and binds it
- **THEN** both definitions are discoverable, no note is created and the error occurs only when that view is invoked

#### Scenario: Malformed update is atomic
- **WHEN** an enabled server receives a Lua file with invalid syntax, two definitions with one name, or a view in `views` with `lua` or `lua_file`
- **THEN** apply fails with `invalid_argument` identifying the offending file or definition and the line where applicable, and the previous package version remains usable

#### Scenario: One file for a scope and a package
- **WHEN** the same Lua file is added to a scope and listed in a package that is bound to it
- **THEN** `local.total` and `costs.total` give the same answer

### Requirement: Only the submitting CLI resolves files

For `memi package apply --in FILE`, the CLI SHALL accept `lua_files`, a list of paths. It SHALL read each as a bounded regular UTF-8 file relative to the package file and send only the text, as the list `lua`. Refuse absolute paths, traversal or symlink escape outside that directory. Control, MCP and imported definitions SHALL never interpret paths as code references; `memory_package` takes the texts as `lua`.

#### Scenario: Equivalent sources have one revision
- **WHEN** JSON, YAML and TOML packages listing the same Lua files are applied from a different working directory
- **THEN** matching source yields an unchanged package version, changing source bumps the version and the program still runs after removing the files

#### Scenario: Refuse unsafe or ambiguous file references
- **WHEN** a file is absent, escapes the package file's directory or is invalid text, or `memory_package` supplies `lua_files`
- **THEN** the request fails before changing the store, names the path or field and the server opens no client file
