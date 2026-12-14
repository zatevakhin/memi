## ADDED Requirements

### Requirement: One public operation map replaces the old commands

`memi --help` SHALL group `context`, `recall`, `get`, `write`, `query`, `catalog` and `history` as primary. `write` replaces remember, update and supersede; `query` replaces list; `catalog` replaces scopes and vocabulary discovery. `package` replaces vocabulary administration and `view` manages local views. `used`, `consolidate`, `invalidate`, `restore`, `forget`, `purge` and `describe-scope` SHALL move under `memi maintenance` with the same protections. No retired aliases SHALL run.

#### Scenario: Upgrade is explicit across interfaces
- **WHEN** a user upgrades, reads help and completions, invokes `memi remember` or `memi list`, or sends a retired RPC method after a successful protocol 2 hello
- **THEN** current guidance uses the replacements, old CLI names fail before writes with exit 1, removed methods are unknown, and a protocol 1 peer is refused at hello with `protocol_mismatch`

#### Scenario: Retention is still deliberate
- **WHEN** `memi maintenance purge` is attempted without the existing confirmation
- **THEN** no records are removed and the command explains the required confirmation

### Requirement: A write distinguishes intent by its target

`memi write [TEXT]` creates, `memi write --id ID` patches and `memi write --supersede ID` replaces. The JSON equivalents are no target, `id` or `supersede`. `--type`, `--kind`, `--fields` JSON and `--expected-version` SHALL map to request properties. `--in FILE` or `--in -` supplies the whole request, including `writes` for an atomic batch. Ambiguous forms SHALL fail before committing. `memi write -` SHALL preserve plain-text stdin support.

#### Scenario: Flags and JSON agree
- **WHEN** `memi write --id <id> --expected-version 2 --fields '{"status":"done"}'` and its JSON equivalent run against identical initial states
- **THEN** both change just status, return the same ID and version 3 and preserve unrelated fields and attribution

#### Scenario: Never guess intent
- **WHEN** `id` and `supersede` appear together, a batch includes another batch, or input file mode is mixed with inline mutation options
- **THEN** the request fails with `invalid_argument` before any mutation

### Requirement: Shared write outcomes support recovery

A single result SHALL include `result`, `created`, `memory` with public ID and version, and validation; `result` distinguishes created, updated, formalized, superseded, reused and unchanged. Batch `items` SHALL use that shape in request order. Existing retry, error, wait and committed-ID reporting SHALL apply to write. An incomplete commit SHALL succeed with issues visible in JSON and text. A rejected request SHALL NOT be described as committed.

#### Scenario: Lost reply and a harmless replay
- **WHEN** a keyed create loses its reply after commit and the caller retries with the same scope and key
- **THEN** the retry reports the original ID, `result:reused` and whether content matched, not a second capture

#### Scenario: Waiting did not undo an atomic capture
- **WHEN** a write with two items commits and an explicit embedding wait subsequently times out
- **THEN** the CLI exits 4 with both committed IDs in recovery and both are readable

### Requirement: The breaking release teaches the new surface

The release SHALL update README, command examples, help, completions, HTTP consumers, MCP prompts and skill, control protocol, configuration samples, test fixtures and current spec examples. A migration table SHALL name retired commands, JSON selectors, RPC methods, profile entries, new counterparts and intentional removals. Historical material SHALL NOT be rewritten. An obsolete configured tool name SHALL fail configuration with an actionable hint, never widen a profile.

#### Scenario: A client author can switch without guesswork
- **WHEN** an agent follows the published map for a prior list, remember, supersede, scopes and vocabulary workflow
- **THEN** it can run the equivalent query, write, catalog and package workflow without old tools, including reading `.items[].id`, `.items[].version` and `.memory.id`
