# knowledge-query Specification

## Purpose
Give agents and people a shared, discoverable way to retrieve a complete ordered set of records and reuse useful questions without rewriting filters or relying on similarity ranking.

## Requirements

### Requirement: Discover knowledge progressively

`memi catalog` and `memory_catalog` SHALL list visible packages and views with names and descriptions. `search` SHALL match names and descriptions without an embedding endpoint. Selectors `package`, `type`, `view`, `section:scopes` and literal `scope` SHALL expose relevant definitions, revisions, owners, bindings, kinds, scope descriptions, effective entity and relation rules, behavior, required fields, defaults, examples and parameter shapes without needing a prior write.

#### Scenario: An unfamiliar agent discovers a useful question
- **WHEN** `memory_catalog` with `{"search":"commitment","scope":"personal"}` matches a type and the `commitments.by-person` view
- **THEN** the result describes the type, active participant alternatives, statuses, view purpose and `person` parameter, with enough information to write or query in one subsequent call

#### Scenario: No accidental domain disclosure
- **WHEN** a restricted reader requests a package or local view visible only elsewhere or looks up an unbound scope pattern as a literal scope
- **THEN** discovery exposes neither hidden bindings, values, names nor counts; an explicit forbidden scope is refused and an unknown visible definition is `not_found`

#### Scenario: Check a binding without applying it
- **WHEN** `memi package check --name software --scope 'project:*'` or `memory_catalog` with `check:true` and equivalent arguments runs
- **THEN** it previews that binding, reporting visible non-forgotten entity, relation and typed-field violations with suggestions and counts by rule, without changing bindings, usage or data

### Requirement: Query matches values rather than ranked candidates

`memi query --in -` and `memory_query` SHALL accept the same JSON. In addition to ordinary filters they SHALL accept `type`, `validation` (`untyped`, `complete`, `incomplete`) and a conjunction `where` of `{field,op,value}` conditions on a named type. Support `eq`, `ne`, `in`, `not_in`, `lt`, `lte`, `gt`, `gte` and boolean `exists`. Compare only valid fields; absent values satisfy only `exists:false`. No query SHALL depend on retrieval scores or an embedding request.

#### Scenario: Find every outstanding promise
- **WHEN** a query selects type `commitment`, beneficiary equal to the canonical person for an alias, and status not in `done,cancelled` via `not_in` with an array
- **THEN** all matching live records are reachable across pages regardless of text or importance, including incomplete records whose tested fields are valid and excluding unknown statuses

#### Scenario: Invalid filters cannot silently broaden results
- **WHEN** a predicate uses an undeclared field, wrong type, invalid enum, non-array membership argument or unsupported operator
- **THEN** it fails with `invalid_argument` identifying the field and operation, never an unfiltered fallback

#### Scenario: Review incomplete knowledge separately
- **WHEN** `memi query --scope '*' --validation incomplete` runs
- **THEN** only permitted live incomplete records appear with issues, independently of support status, and `--validation untyped` instead pages ordinary records

### Requirement: Typed order is stable across pages

`order_by` SHALL name one declared field and `direction` (`asc` or `desc`). Sort numbers numerically, dates by calendar, datetimes by instant, entities by canonical key, booleans false before true and strings/enums by exact text. Missing values SHALL sort last in both directions. Break ties by ascending public ID. Apply policy, filters and order before pagination. Reject mismatched cursors. Every row SHALL include its ID, scope, version and validation status.

#### Scenario: A deadline list is complete
- **WHEN** allowed matching promises have equal deadlines, an earlier deadline and an absent deadline interspersed with out-of-scope records, and pages have limit 1
- **THEN** both directions return each match exactly once on an unchanged store, undated last, and the final page has no `next_cursor`

#### Scenario: Do not resume a different question
- **WHEN** a caller reuses a cursor after changing parameters, order, effective scope, policy, view revision or type revision
- **THEN** the operation rejects it as `invalid_argument` and tells the caller to restart paging

### Requirement: Named views are reusable data

A package `views` entry SHALL define a description, query, optional required typed `parameters` and optional display `columns`. `memi query --view <package.name> --parameters <json>` and `memory_query` SHALL bind `{"param":"name"}` only in value positions and return ordinary query results with the view name and revision. Views SHALL NOT execute code, call other views, interpolate syntax or grant access. Definitions SHALL be checked before activation.

#### Scenario: One saved definition works for multiple participants
- **WHEN** `commitments.by-person` runs for a person and then for an agent
- **THEN** each result matches the equivalent direct typed query in the same scope, with the same stable ordering, counts per page, versions and diagnostics

#### Scenario: A view cannot be rewritten by its caller
- **WHEN** a required parameter is missing, extra, malformed or used as a field name, or a call combines a view with an overriding predicate
- **THEN** the invalid definition or invocation fails with `invalid_argument` and names the problem; scopes and pagination remain the only execution overrides

#### Scenario: Package bindings constrain a view
- **WHEN** an allowed wildcard would select scopes both with and without the package
- **THEN** only permitted bound scopes participate, `searched_scopes` reflects the intersection and an empty intersection does not fall back to another scope

### Requirement: Local views need no package fork

`memi view save --scope S --in FILE` and `memi view remove --scope S local.NAME` and admin `memory_view` with actions `save` and `remove` SHALL manage non-executable named views in an existing literal scope. Local definitions SHALL use the same schema with an additional `name`, require the current `expected_version` to change or remove and never shadow or edit a package. Scope, read-only and visibility rules SHALL apply to definitions, execution and change events.

#### Scenario: A second agent reuses a local question
- **WHEN** an admin saves `local.follow-up` in `work`, a second reader looks it up and runs it against `work`, and a stale editor tries to replace it
- **THEN** the reader sees current matching records without rebuilding the query, stale save fails with `conflict`, and no scope outside `work` supplies results

#### Scenario: Local names do not join unrelated scopes
- **WHEN** `local.follow-up` exists in two allowed scopes and a wildcard is supplied for that local name
- **THEN** execution asks for one literal scope rather than guessing or mixing definitions, and the reserved `local` namespace cannot be installed as a package
