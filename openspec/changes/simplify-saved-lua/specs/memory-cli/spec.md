## ADDED Requirements

### Requirement: A saved file comes back as a file

`memi saved show NAME --scope S` SHALL print the definition as a file on standard output, without a JSON envelope or label. A Lua program SHALL come back byte for byte. A JSON view SHALL come back as JSON that `memi saved add` accepts. It SHALL work for `local.NAME` and `PACKAGE.NAME`, for views and operations, without Lua on the server, and SHALL change nothing. Errors SHALL be reported as for every command.

#### Scenario: Round trip of a Lua file
- **WHEN** a Lua file with comments, blank lines and no final newline is added, shown and compared with the original
- **THEN** both files are equal, and adding the shown file with the current version gives `unchanged`

#### Scenario: Round trip of a JSON view
- **WHEN** a JSON view is added, shown into a file and that file is added again with the current version
- **THEN** the result is `unchanged`

#### Scenario: Show what cannot run here
- **WHEN** a server without Lua holds an imported operation and a caller shows it, then asks for an unknown name
- **THEN** the first prints the source, and the second exits as `not_found` with nothing on standard output

### Requirement: One command for saved files

`memi saved` SHALL have `add FILE`, `show NAME` and `remove NAME`. `add -` SHALL read standard input. A file whose content is a JSON object is a view; all other content is Lua. `memi view` and `memi operation` SHALL NOT exist. `memi catalog` lists saved definitions, `memi query --view` runs views and `memi write --operation` runs operations.

#### Scenario: The content decides
- **WHEN** a JSON view and a Lua file are each added from a file and from standard input
- **THEN** each is saved as what it is, without an option for the format

## MODIFIED Requirements

### Requirement: Invoke named operations through write

`memi write --scope S --operation NAME --parameters <json>` and `memory_write` with `scope`, `operation` and `parameters` SHALL commit the named transaction. `--dry-run` or `dry_run: true` SHALL preview it instead. Require one allowed literal scope, a visible in-scope operation and valid typed arguments. Return `operation`, `version`, `value`, `changes` and `committed` instead of a single-record response. The runtime's restricted host surface, atomicity and rollback rules SHALL apply.

#### Scenario: Preview then commit through ordinary write
- **WHEN** a permitted contributor previews a named correction and then calls it without `dry_run` with the original versions
- **THEN** only the second request commits, affected IDs and fields are reported, and a conflicting intervening update would abort the whole correction

#### Scenario: Invoking a name does not authorize code submission
- **WHEN** a caller supplies inline source, a view name, an unbound operation, an invalid parameter or multiple scopes to an operation request
- **THEN** the request fails without partial effects and caller-supplied source is never executed
