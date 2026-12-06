# memory-retrieval Delta

## MODIFIED Requirements

### Requirement: Recall searches several scopes

`recall` SHALL search the scopes given with `scope` (repeatable; literal scopes or patterns, memory-records). Without one, it SHALL search the default scope and `global`, once each. Every result SHALL carry its memory's scope. The access policy SHALL apply to each literal scope. Without a requested scope, recall SHALL search only the members of that default set that the policy allows, and SHALL fail with `permission_denied` when it allows none of them.

#### Scenario: Default recall includes global
- **WHEN** the default scope is `project:/a`, memories exist in `project:/a`, `global` and `project:/b`, and `memi recall "x"` runs
- **THEN** results come only from `project:/a` and `global`

#### Scenario: Default recall skips disallowed defaults
- **WHEN** the policy allows `project:*`, the default scope is `project:/a`, and `memi recall "x"` runs
- **THEN** memi exits 0, and results come only from `project:/a`

#### Scenario: No allowed default scope
- **WHEN** the policy allows `project:*`, the default scope is `global`, and `memi recall "x"` runs
- **THEN** memi exits 3 with error code `permission_denied`

#### Scenario: Explicit scopes
- **WHEN** `memi recall --scope project:/b "x"` runs
- **THEN** results come only from `project:/b`

#### Scenario: Pattern scopes skip the defaults
- **WHEN** the default scope is `project:/a`, memories exist in `project:/a`, `global` and `project:/b`, and `memi recall --scope 'project:/b*' "x"` runs
- **THEN** results come only from `project:/b`
