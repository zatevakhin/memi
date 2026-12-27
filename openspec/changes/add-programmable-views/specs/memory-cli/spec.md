## MODIFIED Requirements

### Requirement: A write distinguishes intent by its target

`memi write [TEXT]` creates, `memi write --id ID` patches, `memi write --supersede ID` replaces and `memi write --scope S --operation NAME` invokes a named transaction. JSON uses no target, `id`, `supersede` or `operation`. `--type`, `--kind`, `--fields` JSON and `--expected-version` SHALL map to request properties. `--in FILE` or `--in -` supplies the whole request, including `writes` for an atomic batch. Ambiguous forms SHALL fail before committing. `memi write -` SHALL preserve plain-text stdin support.

#### Scenario: Flags and JSON agree
- **WHEN** `memi write --id <id> --expected-version 2 --fields '{"status":"done"}'` and its JSON equivalent run against identical initial states
- **THEN** both change just status, return the same ID and version 3 and preserve unrelated fields and attribution

#### Scenario: Never guess intent
- **WHEN** `id` and `supersede` appear together, a batch includes another batch, an operation is combined with record fields or a batch, or input file mode is mixed with inline mutation options
- **THEN** the request fails with `invalid_argument` before any mutation

## ADDED Requirements

### Requirement: Invoke named operations through write

`memi write --scope S --operation NAME --parameters <json>` and `memory_write` with `scope`, `operation` and `parameters` SHALL commit the named transaction. `--dry-run` or `dry_run:true` SHALL preview it instead. Require one allowed literal scope, a visible in-scope operation and valid typed arguments. Return `operation`, `revision`, `value`, `changes` and `committed` instead of a single-record response. The runtime's restricted host surface, atomicity and rollback rules SHALL apply.

#### Scenario: Preview then commit through ordinary write
- **WHEN** a permitted contributor previews a named correction and then calls it without `dry_run` with the original versions
- **THEN** only the second request commits, affected IDs and fields are reported, and a conflicting intervening update would abort the whole correction

#### Scenario: Invoking a name does not authorize code submission
- **WHEN** a caller supplies inline source, a view name, an unbound operation, an invalid parameter or multiple scopes to an operation request
- **THEN** the request fails without partial effects and caller-supplied source is never executed
