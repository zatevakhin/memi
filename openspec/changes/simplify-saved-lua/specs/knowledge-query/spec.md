## RENAMED Requirements

- FROM: `### Requirement: Local views need no package fork`
- TO: `### Requirement: One command saves views and operations`

## REMOVED Requirements

### Requirement: Local operations are stored definitions, not views

**Reason**: Saving views and operations is one job. The file says which one it is.
**Migration**: `memi saved add FILE` and `memi saved remove`. The rules for names, versions, events and restarts are in "One command saves views and operations".

## MODIFIED Requirements

### Requirement: Named views are reusable data

Each view SHALL have a name, a description, optional typed required parameters, and either a `query` or a Lua `run`. `query` remains data-only, accepts optional `columns`, substitutes `{"param":"name"}` only in value positions and never executes code or calls a view. A Lua view is read-only and computed. `memi query --view NAME --parameters <json>` and `memory_query` SHALL validate parameters, respect scope bindings, and return the view's name and `version` without granting access.

#### Scenario: One saved definition works for multiple participants
- **WHEN** a declarative `commitments.by-person` runs for a person and then for an agent
- **THEN** each result matches the equivalent direct typed query in the same scope, with the same stable ordering, counts per page, versions and diagnostics

#### Scenario: A view cannot be rewritten by its caller
- **WHEN** a parameter is missing, extra, malformed or used as a field name, or a call combines a view with an overriding predicate or source
- **THEN** the invalid definition or invocation fails with `invalid_argument` naming the problem; paging overrides apply only to declarative views

#### Scenario: Package bindings constrain a view
- **WHEN** a wildcard selects scopes with and without the package
- **THEN** only permitted bound scopes participate, `searched_scopes` reflects the intersection and an empty intersection never falls back to another scope or runs code over unbound data

#### Scenario: A computed answer is not a page
- **WHEN** an authorized reader calls a saved Lua view returning `false`
- **THEN** the response has `value:false`, name, version, searched scopes and warnings, not `items` or a cursor; supplying `cursor` or `limit` fails before execution

### Requirement: One command saves views and operations

`memi saved add FILE --scope S`, `memi saved remove local.NAME --scope S` and `memory_saved` with the actions `add` and `remove` SHALL manage the views and operations of one existing literal scope. A definition is a self-describing Lua file or a JSON view with `name`, `description`, `query` and optional `parameters` and `columns`. Its name has no prefix; memi saves it as `local.NAME`. JSON with `lua` or `lua_file` SHALL be refused. Changing or removing a definition SHALL need its current `expected_version`; a conflict SHALL name the current version. A name belongs to either a view or an operation. Adding a Lua file SHALL need a server that can run Lua; everything else here SHALL NOT. Source SHALL survive restart and not depend on client files. Each change SHALL make a content-free event with scope, name, version and action. Apply read-only, scope and visibility rules. Never shadow or edit a package.

#### Scenario: A second agent reuses a local question
- **WHEN** an authorized editor adds a view named `follow-up` in `work`, another reader runs `local.follow-up` there and a stale editor tries to replace it
- **THEN** the reader sees current matching data without rebuilding the query, the stale change fails with `conflict` and the current version, and no other scope supplies results

#### Scenario: Local names do not join unrelated scopes
- **WHEN** `local.follow-up` exists in two allowed scopes and a wildcard is supplied
- **THEN** execution asks for one literal scope rather than guessing or mixing definitions, and the reserved `local` namespace cannot be installed as a package

#### Scenario: Save is not execution
- **WHEN** a writer adds an operation file, deletes the file, restarts the server and inspects the definition
- **THEN** source and parameters are intact, no script effects occurred, the event contains no source, and only an explicit named write can run it

#### Scenario: No accidental category change
- **WHEN** a file of type `operation` is added under the name of a view, a stale version is removed or a caller passes an operation name to `memory_query`
- **THEN** the collision or stale request returns `conflict`, the query cannot invoke the operation and existing data and definitions are unchanged

#### Scenario: One way to save Lua
- **WHEN** a JSON definition has `lua` or `lua_file`, or a Lua file is added to a server without Lua
- **THEN** the first is refused and points to a Lua file, the second fails with `lua_unavailable`, and a JSON view can still be added there

### Requirement: Catalog and execution do not depend on authorship

`memi catalog --scope S`, `memory_catalog` and search SHALL expose permitted names, category, implementation, description, version, parameters and execution availability. Explicit `--view NAME` or `--operation NAME` (JSON `view` or `operation`) SHALL return visible source. The caller's policy, not the author's, SHALL control every invocation and nested read or mutation. Publishing and ad hoc permissions SHALL NOT be prerequisites for calling saved definitions.

#### Scenario: Inspect and reuse another caller's program
- **WHEN** a reader with no publishing or evaluation tools inspects and queries a visible saved script
- **THEN** the reader sees source on detail only, can run permitted reads, cannot use the author's additional scopes or tools and does not change usage

#### Scenario: No runtime available
- **WHEN** the server lacks the feature or has execution disabled
- **THEN** authorized clients can inspect source with availability false, executing the visible definition fails with `lua_unavailable`, and unrelated declarative views run normally
