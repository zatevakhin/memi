# memory-records Delta

## ADDED Requirements

### Requirement: Reads accept scope patterns

The scope arguments of `recall`, `context`, `similar`, `list` and `stats` SHALL accept patterns: `*` matches every scope, and a value ending in `*` matches every scope that starts with the text before the `*`. A pattern SHALL select the existing scopes it matches, and SHALL combine with literal scopes as a union, each scope searched once. A request whose scopes select none SHALL succeed with empty results and SHALL NOT fall back to the default scope.

#### Scenario: Prefix pattern in recall
- **WHEN** scopes `fleet`, `fleet:a`, `fleet:b` and `project:x` each hold a memory matching "backup", and `memi recall --scope 'fleet:*' "backup"` runs
- **THEN** memi exits 0, and results come from `fleet:a` and `fleet:b` only

#### Scenario: Pattern combined with a literal scope
- **WHEN** the same store is searched with `memi recall --scope 'fleet:*' --scope fleet --scope fleet:a "backup"`
- **THEN** results come from `fleet`, `fleet:a` and `fleet:b`, and each memory appears once

#### Scenario: Pattern in list and stats
- **WHEN** `memi list --scope 'fleet:*'` and `memi stats --scope 'fleet:*'` run on the same store
- **THEN** the list holds the live memories of `fleet:a` and `fleet:b` newest first, and the stats `scopes` map has exactly `fleet:a` and `fleet:b`, with totals equal to their sum

#### Scenario: Pattern in context and similar
- **WHEN** the memories are embedded, and `memi context --scope 'fleet:*'` and `memi similar --query "backup" --scope 'fleet:*'` run
- **THEN** every briefing item and every similar result has scope `fleet:a` or `fleet:b`

#### Scenario: Pattern that matches nothing
- **WHEN** the default scope holds memories, and `memi recall --scope 'nope:*' "backup"`, `memi list --scope 'nope:*'` and `memi stats --scope 'nope:*'` run
- **THEN** each exits 0, with no results, an empty `memories` list, and a zero `total` with an empty `scopes` map

#### Scenario: Patterns work over MCP
- **WHEN** an MCP client calls `memory_recall` with `{"scopes":["fleet:*"],"query":"backup"}` and `memory_list` with `{"scope":"fleet:*"}`, and `memi recall --scope 'fleet:*' "backup"` and `memi list --scope 'fleet:*'` run on the same store
- **THEN** each tool's `structuredContent` lists the same memory IDs as the matching CLI JSON output

### Requirement: Scope patterns stay inside the access policy

A pattern SHALL select only scopes that the access policy allows, including the narrowing of an MCP profile. A pattern SHALL never fail with `permission_denied`, and its result SHALL be the same whether or not disallowed scopes match it. A literal scope outside the policy SHALL still fail with `permission_denied`, also when combined with patterns.

#### Scenario: Pattern under a narrowing policy
- **WHEN** the policy allows `fleet:a` and `project:*`, scopes `fleet:a`, `fleet:b` and `project:x` hold matching memories, and `memi recall --scope '*' "backup"` runs
- **THEN** memi exits 0, and results come from `fleet:a` and `project:x` only

#### Scenario: Pattern discloses no disallowed scope
- **WHEN** the policy allows `work:*`, and `memi stats --scope 'home:*'` runs once with a memory in scope `home:a` and once on a store without it
- **THEN** both runs exit 0 with the same result: a zero `total` and an empty `scopes` map

#### Scenario: Disallowed literal scope beside a pattern
- **WHEN** the policy allows `work:*` and `memi recall --scope 'work:*' --scope global "x"` runs
- **THEN** memi exits 3 with error code `permission_denied`

#### Scenario: Profile narrows a pattern
- **WHEN** the server has no policy, a configured profile `notes` allows `notes:*`, scopes `notes:a` and `work:a` hold matching memories, and a session with that profile calls `memory_recall` with `{"scopes":["*"],"query":"x"}`
- **THEN** the call succeeds, and every result has scope `notes:a`

### Requirement: Scopes are literal outside read arguments

Only the arguments named in "Reads accept scope patterns" SHALL be patterns. The scope of every write, the default scope (from `MEMI_SCOPE`, `default_scope`, an MCP profile, or a request's `default_scope`), the `scope` argument of MCP prompts, and the scopes of `export`, `purge`, `wait`, `events`, `sources` and `scopes --prefix` SHALL be literal: a trailing `*` there SHALL be part of the scope name.

#### Scenario: Writes take scopes literally
- **WHEN** scope `fleet:a` holds one memory and `memi remember --scope 'fleet:*' "x"` runs
- **THEN** the new memory has scope `fleet:*` exactly, and `fleet:a` still holds one memory

#### Scenario: Default scope is literal
- **WHEN** scope `fleet:a` holds a memory matching "backup", and `memi list` and `memi recall "backup"` run with `MEMI_SCOPE='fleet:*'`
- **THEN** both exit 0, and neither returns the memory of `fleet:a`

#### Scenario: Prompt scope is literal
- **WHEN** scope `fleet:a` holds an unconsolidated memory matching "backup", and an MCP client gets prompt `recall_answer` with `{"question":"backup","scope":"fleet:*"}` and prompt `consolidate` with `{"scope":"fleet:*"}`
- **THEN** both calls succeed, and neither message contains the ID of the memory of `fleet:a`

## MODIFIED Requirements

### Requirement: Statistics describe each scope

`stats` SHALL return totals and per-scope counts for one scope, a scope pattern, or every scope:
- memories per state and per kind;
- unconsolidated memories, insights and pinned memories;
- the latest memory and insight times;
- embedding coverage: embedded, pending and failed;
- memories never accessed or marked used.

Forgotten memories SHALL count only in the `forgotten` state count. A scope with no memory but forgotten ones SHALL be left out of the per-scope counts unless named literally.

#### Scenario: Scope counts
- **WHEN** a scope holds three live notes, two of them consolidated into one insight, and `memi stats --scope s` runs
- **THEN** the result reports 4 live memories, 1 unconsolidated, 1 insight, and a `latest_insight_at` equal to the insight's `created_at`

#### Scenario: Forgotten memories count only as forgotten
- **WHEN** scope `s` holds two embedded live notes and one embedded, pinned, never-used fact that is then forgotten, and `memi stats` runs
- **THEN** the totals and `s` report `total` 2, `states.forgotten` 1, `kinds.note` 2, `kinds.fact` 0, `unconsolidated` 2, `pinned` 0, `never_used` 2 and `embedding.embedded` 2

#### Scenario: Forgotten-only scope is left out
- **WHEN** scope `old` holds three memories, all forgotten, scope `s` holds one live memory, and `memi stats` runs
- **THEN** `scopes` has `s` and not `old`, and the totals report `states.forgotten` 3 and `total` 1

#### Scenario: Named forgotten-only scope still reports
- **WHEN** the same store is queried with `memi stats --scope old`
- **THEN** `scopes` has `old` with `states.forgotten` 3 and `total` 0

### Requirement: Scopes can be listed

`scopes` SHALL list every scope that holds at least one memory that is not forgotten, optionally only those with a given prefix. Each scope SHALL have its live memory count and the time of its last change. Forgotten memories of an unlisted scope SHALL stay reachable by naming the scope or the memory.

#### Scenario: Prefix filter
- **WHEN** scopes `project:/a`, `project:/b` and `global` exist and `memi scopes --prefix project:` runs
- **THEN** exactly the two project scopes are returned, each with its count

#### Scenario: Forgotten-only scope is hidden
- **WHEN** scope `old` holds only forgotten memories, scope `kept` holds only superseded ones, and `memi scopes` runs
- **THEN** `kept` is listed with `live` 0 and `old` is not listed, while `memi list --scope old --state forgotten` still returns the memories of `old`
