## MODIFIED Requirements

### Requirement: Named views are reusable data

Each package `views` entry SHALL have a description, optional typed required parameters, and exactly one `query` or `lua` body. `query` remains data-only, accepts optional `columns`, substitutes `{"param":"name"}` only in value positions and never executes code or calls a view. `lua` is a read-only computed view. `memi query --view NAME --parameters <json>` and `memory_query` SHALL validate parameters, respect scope bindings, and return the view name and revision without granting access.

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
- **WHEN** an authorized reader calls a saved Luau view returning `false`
- **THEN** the response has `value:false`, name, revision, searched scopes and warnings, not `items` or a cursor; supplying `cursor` or `limit` fails before execution

### Requirement: Local views need no package fork

`memi view save --scope S --in FILE`, `memi view remove --scope S local.NAME` and `memory_view` with actions `save` and `remove` SHALL manage named declarative or Luau views in one existing literal scope. Require a `name`, description, view definition and the current `expected_version` to change or remove an existing definition. Apply read-only, scope and visibility rules to editing, reading and change events. Never shadow or edit a package.

#### Scenario: A second agent reuses a local question
- **WHEN** an authorized editor saves `local.follow-up` in `work`, another reader runs it there and a stale editor tries to replace it
- **THEN** the reader sees current matching data without rebuilding the query, stale save fails with `conflict` and no other scope supplies results

#### Scenario: Local names do not join unrelated scopes
- **WHEN** `local.follow-up` exists in two allowed scopes and a wildcard is supplied
- **THEN** execution asks for one literal scope rather than guessing or mixing definitions, and the reserved `local` namespace cannot be installed as a package

## ADDED Requirements

### Requirement: Local operations are stored definitions, not views

`memi operation save --scope S --in FILE`, `memi operation remove --scope S local.NAME` and `memory_operation` with `save` or `remove` SHALL apply local view naming, revision, parameter and scope rules to a Luau mutation definition. A name already used by the other category SHALL be refused. Stored source SHALL survive restart and be independent of client files. A definition change SHALL emit a content-free event with scope, name, revision and action.

#### Scenario: Save is not execution
- **WHEN** a writer saves `local.adjust`, removes the original source file, restarts the server and inspects the definition
- **THEN** stored source and parameters are intact, no script effects occurred, the event contains no source, and only explicit named write can run it

#### Scenario: No accidental category change
- **WHEN** a view and operation are saved under the same name, a stale revision is removed or a caller passes an operation name to `memory_query`
- **THEN** the collision or stale request returns `conflict`, the query cannot invoke the operation and existing data and definitions are unchanged

### Requirement: Catalog and execution do not depend on authorship

`memi catalog --scope S`, `memory_catalog` and search SHALL expose permitted names, category, implementation, description, revision, parameters and execution availability. Explicit `--view NAME` or `--operation NAME` (JSON `view` or `operation`) SHALL return visible source. The caller's policy, not the author's, SHALL control every invocation and nested read or mutation. Publishing and ad hoc permissions SHALL NOT be prerequisites for calling saved definitions.

#### Scenario: Inspect and reuse another caller's program
- **WHEN** a reader with no publishing or evaluation tools inspects and queries a visible saved script
- **THEN** the reader sees source on detail only, can run permitted reads, cannot use the author's additional scopes or tools and does not change usage

#### Scenario: No runtime available
- **WHEN** the server lacks the feature or has execution disabled
- **THEN** authorized clients can inspect source with availability false, executing the visible definition fails with `lua_unavailable`, and unrelated declarative views run normally

### Requirement: Nested view execution stays within one request

`memi.view(name, parameters)` SHALL accept visible declarative and Luau views. Use the same snapshot, preceding writes, caller permissions and shared budgets. A child SHALL receive only its own arguments, read-only bindings and scopes narrowed by both definitions; it SHALL NOT invoke an operation or perform a mutation. Reject cycles by definition identity. A failed nested invocation SHALL abort the enclosing request, including pending writes.

#### Scenario: Compose both kinds of view
- **WHEN** a computed view loops over a declarative view with multiple pages and calls a second computed view twice sequentially with different parameters
- **THEN** each call sees only its arguments and allowed scopes, both sequential calls work, and the single result uses every matching row once per traversal

#### Scenario: Direct and indirect recursion
- **WHEN** A calls itself or A calls B which calls A with different arguments
- **THEN** execution fails with `lua_cycle` before overflow, names the visible call chain and commits no mutations

#### Scenario: No budget reset or authority escalation
- **WHEN** individually small nested calls collectively exceed a budget, attempt an operation, request absent permissions or try a mutation from a view
- **THEN** execution stops with a limit or permission error, including when protected by `pcall`, and the parent cannot commit

#### Scenario: Missing dependency or narrowed binding
- **WHEN** a nested target is removed or its binding stops intersecting the caller's scopes
- **THEN** execution reports an unavailable dependency without exposing hidden definitions or falling back to an unrestricted lookup

#### Scenario: Read back tentative work
- **WHEN** a preview changes a field then calls a nested view that counts matching records
- **THEN** the count reflects the tentative edit, the view cannot call an embedding endpoint inside the mutation and the store is unchanged after preview
