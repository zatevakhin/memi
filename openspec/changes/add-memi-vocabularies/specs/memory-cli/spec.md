## MODIFIED Requirements

### Requirement: Local paths and files are handled by the CLI

Before sending a request, the CLI SHALL resolve relative directory paths against its own working directory, so that the server receives only absolute paths. The CLI SHALL itself read import files and vocabulary files (`vocab apply --in`) and write export files, streaming their records through the connection. The CLI SHALL read `MEMI_*` environment variables, such as `MEMI_SCOPE`, from its own environment. Scopes SHALL be sent exactly as given.

#### Scenario: Sync from another directory
- **WHEN** the server was started in `/`, and `memi sources sync ./notes --source notes` runs in `/work/app`
- **THEN** the server reads `/work/app/notes`

#### Scenario: Export file is written by the CLI
- **WHEN** `memi export --scope s --out ./s.jsonl` runs in `/work`
- **THEN** `/work/s.jsonl` is written by the `memi` process, and the server writes no file

#### Scenario: Vocabulary file is read by the CLI
- **WHEN** the server was started in `/`, and `memi vocab apply --in ./software.json` runs in `/work`
- **THEN** the vocabulary in `/work/software.json` is applied, and memi exits 0

### Requirement: Human-readable output is available on request

`--pretty` SHALL indent the JSON result. `--text` SHALL print, instead of JSON, the concise rendering that the MCP tools return as text: memory IDs, summaries and key fields, with scope and kind on the rows of `recall`, `list` and `similar`, the `searched:` and `warning:` lines of `recall`, `list` and `context`, and full records for `get`. The exit status SHALL be the same in every output mode.

#### Scenario: Text rendering of a recall
- **WHEN** `memi --text recall "postgres"` runs
- **THEN** stdout lists each result with its ID and summary and is not JSON, and memi exits 0

#### Scenario: Text rendering of a list
- **WHEN** scope `a` holds a `fact` and `memi --text list --scope a` runs
- **THEN** stdout is the line `<id>\ta\tfact\t<summary>` followed by the line `searched: a`, and memi exits 0

#### Scenario: Text rendering of a get
- **WHEN** `memi --text get <id>` runs on a memory with a multi-line text
- **THEN** stdout equals the text block of `memory_get` for that ID, including the full text, and memi exits 0
