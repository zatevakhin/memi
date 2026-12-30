## MODIFIED Requirements

### Requirement: Scopes have optional descriptions

`memi maintenance describe-scope <name> --description <text>` and admin `memory_describe_scope` with `name` and `description` SHALL set an existing literal scope's description, with an empty string clearing it. `memi catalog --scopes` and `memory_catalog` SHALL include `description` or null for visible scopes without changing selection or counts. Scope policy and read-only restrictions SHALL apply.

#### Scenario: Discover what a scope contains
- **WHEN** an admin sets the description of `docs` to "Service manuals" and then clears it
- **THEN** `memory_catalog` reports that text and then null; neither change creates a memory

#### Scenario: Scope description is not a scope creator
- **WHEN** an admin describes an unknown allowed scope or attempts a change on a read-only server
- **THEN** the calls fail with `not_found` and `read_only` respectively, and no scope is created

#### Scenario: Change privacy without rewriting the description
- **WHEN** `memi maintenance describe-scope diary --privacy confidential` is followed by a description edit and then `memory_describe_scope` with `{"name":"diary","privacy":"normal"}`
- **THEN** each changes only the supplied fields, privacy stays confidential during the description edit and resetting it preserves the description

### Requirement: Scopes can be listed

`scopes` SHALL list every scope that holds at least one live memory, optionally only those with a given prefix. With `all` (`--all`), it SHALL also list scopes whose memories are all superseded, invalidated, expired or inactive, but never a scope holding only forgotten memories. Each scope SHALL have its live memory count and the time of its last change. Memories of an unlisted scope SHALL stay reachable by naming the scope or the memory.

#### Scenario: Prefix filter
- **WHEN** scopes `project:/a`, `project:/b` and `global` exist and `memi catalog --scopes --prefix project:` runs
- **THEN** exactly the two project scopes are returned, each with its count

#### Scenario: Forgotten-only scope is hidden
- **WHEN** scope `old` holds only forgotten memories, scope `kept` holds only superseded ones, and `memi catalog --scopes --all` runs
- **THEN** `kept` is listed with `live` 0 and `old` is not listed, while `memi query --scope old --state forgotten` still returns the memories of `old`

#### Scenario: Scope without live memories is hidden
- **WHEN** scope `kept` holds only superseded memories, scope `s` holds one live memory, and `memi catalog --scopes` and `memory_catalog` with `{}` and with `{"all":true}` run
- **THEN** the first two list `s` and not `kept`, and the third lists both, `kept` with `live` 0, and equals `memi catalog --scopes --all`

#### Scenario: Seeing a name does not select it
- **WHEN** the list includes a scope above the read's privacy level
- **THEN** the exception in Scope names remain discoverable applies instead of the ordinary detail fields, even with `--all`

## ADDED Requirements

### Requirement: One privacy level per existing scope

The description operation SHALL accept `privacy` alone or with `description`. Require at least one. Allow exactly `normal` (default), `private`, `confidential`, in that order. Return the resulting `privacy` and `changed`. Emit one content-free `scope.updated` per actual change in the same transaction. Setting `normal` removes the stored override. Records have no independent level.

#### Scenario: A repeat is harmless
- **WHEN** an admin sets `privacy` to `private` twice, restarts and attempts an empty edit or an unknown level
- **THEN** only the first changes anything, the setting survives, the invalid edits fail with `invalid_argument`, and read-only, unknown and forbidden targets still fail as for a description

### Requirement: Scope names remain discoverable

Scope listings SHALL include `privacy`. As an exception to ordinary scope details, return only the allowed name and level for an omitted scope, not its description, count or last activity. Do not treat a missing count as zero. Keep existing inclusion rules. Higher or exact reads can show details. Discovery alone does not search records.

#### Scenario: Find the scope before using it
- **WHEN** `memi catalog --scopes`, `memory_catalog` or `memi://scopes` lists scopes at `privacy` level `private`
- **THEN** normal and private scopes have ordinary details, confidential ones show just name and level, and a policy-denied scope is absent entirely

### Requirement: Broad reads include levels up to the request

After policy and binding checks, reads SHALL include selected scopes at or below `privacy`, plus each selected literal or effective default regardless of level. Apply before ranking, filtering, grouping, limiting and paging. The CLI uses `--privacy` for that read only; JSON uses `privacy`. Default to the connection's level, otherwise `normal`. Reject unknown levels. Keep existing selector syntax, including where `*` is literal.

#### Scenario: Latest means latest eligible records
- **WHEN** the newest record is confidential, the next private and the third normal and `memi query --scope '*' --limit 1` runs at each level
- **THEN** each level returns its newest eligible record; keyword, semantic, hybrid and blank recall, similarity, source lists, package checks and stats apply the same rule and the next CLI invocation defaults to normal

#### Scenario: A literal wins and a policy still wins over it
- **WHEN** `memi recall --scope 'notes:*' --scope notes:one --privacy private "trip"` matches two confidential scopes, a private scope and one disallowed scope
- **THEN** the private scope and `notes:one` participate once, only the other confidential scope counts as omitted, and explicitly selecting the denied scope still fails with `permission_denied`

#### Scenario: A default is a choice
- **WHEN** a scope above the requested level is the effective default from `MEMI_SCOPE`, `default_scope` or a profile, and the caller uses a read that defaults to it
- **THEN** the literal default participates, including `global` for reads defaulting to it. An explicit pattern replaces those defaults. An extra `global` searched alongside a different default is not itself a deliberate choice and still needs the proper level.

#### Scenario: An implicit fallback is not a second choice
- **WHEN** `MEMI_SCOPE=notes memi recall "trip"` also searches `global` and `global` is confidential
- **THEN** a normal read includes `notes` and skips `global`; `MEMI_SCOPE=global memi recall "trip"` includes `global` even at normal. A wildcard read over only higher levels returns empty, never the default.

#### Scenario: Briefings filter before spending the budget
- **WHEN** a broad `memi context`, `memory_context` or start briefing would include pins or insights above its level
- **THEN** exclude them before selection; the same remaining candidates produce identical items, order, budget use and truncation with no usage recorded; literal and defaulted briefings keep their scope

### Requirement: Withheld records cannot influence word ranking

Word statistics SHALL exclude policy-denied scopes and scopes above the read level not deliberately selected by literal or effective default. Other unselected scopes may affect statistics, never supply hits. Use the shared index when nothing is withheld. Otherwise reuse an index of all non-withheld scopes for the same visibility, keeping it current across writes and level changes without rebuilding per read.

#### Scenario: Repeat a scoped search across writes
- **WHEN** keyword and hybrid searches and a task briefing repeat at a fixed time while matching text is added only to withheld scopes
- **THEN** scores, order, candidate cuts and briefing items stay identical. Repeated reads reuse the index; edits to visible text and changes to policy, privacy or exact choices reflect the read snapshot, never a broader cached selection.

### Requirement: Explain an omission once

Successful scope searches SHALL add one `warnings` entry with `code: privacy` only for omissions. Its `counts` groups distinct allowed scopes by level after scope and view selection but before record predicates. Omit names and zero groups. The message names the needed `privacy` values (`--privacy` on CLI) with "only if the task needs them". Preserve other warnings and the briefing budget.

#### Scenario: Overlapping patterns and empty pages
- **WHEN** `*` and `notes:*` overlap, no normal records match and one private and two confidential scopes are skipped
- **THEN** return empty results without fallback, omit those scopes from `searched_scopes` and say once: `1 private scope and 2 confidential scopes not searched. Use --privacy private or --privacy confidential only if the task needs them.` Naming one removes just its contribution.

#### Scenario: Broad totals agree
- **WHEN** confidential records account for the only failed embeddings and the only use of a topic
- **THEN** at normal and private, stats, embedding status, doctor, `memi://health`, pending counts and UI totals omit their contributions and record errors. Exact or confidential statistics include them. Store size and worker health remain operational facts. Waiting for explicitly written IDs still works.

### Requirement: Direct IDs do not expose neighbours

Within access policy, get, history, a memory resource and a graph root by ID SHALL return the requested record or versions. A direct ID is not a scope selection for other records. Omit excluded neighbours, relation endpoints, evidence or `derived_from` IDs, cross-scope replacements, leads, qualifications and duplicate previews without placeholders or contributions to counts. A similarity anchor cannot widen the result set.

#### Scenario: Follow only visible connections
- **WHEN** a visible record is linked to a private record and a visible relation cites private evidence
- **THEN** normal reads omit the link and evidence, without IDs, snippets or a placeholder; `memi get`, `memory_history`, `memi://memories/{id}` and graph by known private ID still work without opening other private records

#### Scenario: Direct get is not a scope search
- **WHEN** `memi get <id>` or `memory_get` reads a record with withheld neighbours
- **THEN** the record is returned without those neighbours and without a privacy omission notice; unrelated warnings remain

#### Scenario: Omission is not proof
- **WHEN** an insight or typed claim has excluded evidence, or its only evidence is a purged ID of uncertain scope
- **THEN** do not infer support from remaining rows, return hidden identifiers or put an uncertain claim into a briefing. Keep existing unfiltered purged-source behavior. Content written into a visible record itself is not redacted.

#### Scenario: Shared and independently described things
- **WHEN** a thing occurs only above the requested level, another is shared, and a third has been described on its own
- **THEN** broad entity and graph reads hide the first, show only visible counts for the second and retain the independently described thing without excluded contributions; exact scope selection restores eligible associations
