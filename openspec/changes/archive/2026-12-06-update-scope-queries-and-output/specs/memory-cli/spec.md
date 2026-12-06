# memory-cli Delta

## MODIFIED Requirements

### Requirement: Human-readable output is available on request

`--pretty` SHALL indent the JSON result. `--text` SHALL print, instead of JSON, the concise rendering that the MCP tools return as text: memory IDs, summaries and key fields, with scope and kind on the rows of `recall`, `list` and `similar`, and full records for `get`. The exit status SHALL be the same in every output mode.

#### Scenario: Text rendering of a recall
- **WHEN** `memi --text recall "postgres"` runs
- **THEN** stdout lists each result with its ID and summary and is not JSON, and memi exits 0

#### Scenario: Text rendering of a list
- **WHEN** scope `a` holds a `fact` and `memi --text list --scope a` runs
- **THEN** stdout is one line `<id>\ta\tfact\t<summary>`, and memi exits 0

#### Scenario: Text rendering of a get
- **WHEN** `memi --text get <id>` runs on a memory with a multi-line text
- **THEN** stdout equals the text block of `memory_get` for that ID, including the full text, and memi exits 0
