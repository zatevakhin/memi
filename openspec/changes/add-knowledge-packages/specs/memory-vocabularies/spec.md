## MODIFIED Requirements

### Requirement: Vocabularies define entity types and relation types

A package SHALL replace a vocabulary. Its JSON has `name`, `description`, optional `entities` and `relations` arrays and optional `kinds`, `types` and `views` maps. The store versions definitions. Entities retain name, anchored key pattern, lower/exact case, description and up to five valid examples. Relations retain name, allowed ends (memory, entity or named entity types), description, inverse and roles. Names SHALL be unique per category across the store.

#### Scenario: A vocabulary is applied and shown
- **WHEN** `memi package apply --in software.json` installs entity type `mr` and relation `stacked_on`, then `memi catalog --package software` runs
- **THEN** both exit 0, the first reports `version` 1 and `changed` true, and the catalog reports the same definitions and revision to an unrestricted admin

#### Scenario: A duplicate name across vocabularies is refused
- **WHEN** another package attempts to declare the existing `mr` entity type
- **THEN** apply exits 1 with `invalid_argument`, names `mr` and its owning package and changes nothing

#### Scenario: An example that breaks its type is refused
- **WHEN** a package declares example `Repo#1` for the exact pattern `^[a-z0-9-]+#[0-9]+$`
- **THEN** apply exits 1 naming the example and no part of the package is installed

### Requirement: The core vocabulary applies to every scope

Memi SHALL embed and version `core` in the same format as user packages, always active, not editable, removable, bindable or exported. It defines note, fact, preference, procedure, event and insight kinds; person, org, place, host, device, project and event entities; about, part_of, related, contradicts, elaborates, depends_on, owned_by, member_of, happened_at, located_at, supersedes and derived_from relations. The last two remain engine-managed.

#### Scenario: Core works in an unbound scope
- **WHEN** `memi write --scope global --entity person:Alex "x"` runs with no local packages
- **THEN** it exits 0 with kind `note`, `entities` `["person:alex"]` and a discoverable core definition

#### Scenario: Core cannot be changed
- **WHEN** a caller attempts `memi package apply` with name `core` or `memi package unbind core '*'`
- **THEN** both fail with `invalid_argument` identifying the embedded package

### Requirement: Vocabularies bind to scope patterns

`memi package bind <name> <pattern>` SHALL activate definitions for a literal scope, `*` or `prefix*` including future matches. Effective rules SHALL be core plus the union of matching packages without inheritance, overrides or separate identity spaces. An identical binding SHALL be a no-op.

#### Scenario: A binding applies to matching scopes only
- **WHEN** software is bound to `project:*` and writes mention `mr:demo!1` in new `project:new` and unbound `global`
- **THEN** the former works and the latter fails with `entity_type_unknown`

#### Scenario: The union of bindings applies
- **WHEN** software and commitments overlap in one scope while only commitments applies in another
- **THEN** both allow `person:alex` as the same entity, but only the first offers the `agent` alternative provided by software

### Requirement: Vocabularies change only through admin operations

Only `memi package apply|bind|unbind` and admin `memory_package` with those actions SHALL mutate packages in a writable session allowed every scope. Applying a full definition replaces it atomically, recording change history and incrementing version on actual definition changes only. CLI resolves `--in` locally; MCP sends inline JSON. The `vocab` commands and tools including incremental add operations SHALL be removed.

#### Scenario: Agents cannot extend a vocabulary
- **WHEN** a default agent attempts `memory_package` or a retired vocabulary tool
- **THEN** neither is advertised or callable and no definition changes

#### Scenario: Additive change bumps the version
- **WHEN** software 1 is applied twice with the same added `backports` relation
- **THEN** changes report version 2 first with `changed:true` then `changed:false`

#### Scenario: Restricted session cannot change vocabularies
- **WHEN** policy allows only `work:*` and `memi package bind software 'work:*'` runs
- **THEN** it exits 3 with `permission_denied` and no binding is added

### Requirement: Narrowing is refused while stored data would break

A change breaking stored entity or relation rules, orphaning a kind, type, field or saved view, or changing an in-use identity, behavior or field type SHALL fail atomically with `invalid_state`, a total and the first 100 affected items. Adding required fields SHALL be allowed without rewriting records. Validation SHALL use the active definition; historical values and recorded revisions SHALL remain available.

#### Scenario: Unbind refused while in use
- **WHEN** unbinding software would invalidate a stored `mr:demo!1` or orphan a used type
- **THEN** the change fails listing affected IDs and leaves the binding intact

#### Scenario: Unused type can be removed
- **WHEN** software is reapplied without an unreferenced `ci` entity type
- **THEN** a new version is installed without `ci`

#### Scenario: New requirements do not invent facts
- **WHEN** a package adds a required priority field with a default to previously complete records
- **THEN** old records lacking it become incomplete without new memory versions, new writes get the default and an agent can patch existing records incrementally

## ADDED Requirements

### Requirement: Packages describe data rather than code

Each kind SHALL have a description. A type SHALL name a kind, description, behavior (`record`, `current` or `event`) and named scalar fields with optional descriptions, required flags and valid defaults. Supported field types SHALL be `string`, `integer`, `number`, `boolean`, `enum` with `values`, `date` (calendar YYYY-MM-DD), `datetime` (RFC 3339) and `entity` with `accepts` alternatives. No executable expressions, inheritance or coercion of strings to numbers are supported.

#### Scenario: Check a definition before use
- **WHEN** apply receives an unknown field type, default outside an enum, duplicate field, missing kind definition or malformed derived edge
- **THEN** it reports the definition path and reason, commits nothing and retains the prior usable package

#### Scenario: A person and an agent can participate
- **WHEN** a responsibility field accepts person, agent or org but the target scope has only person and org active
- **THEN** these alternatives work, the catalog lists them as usable and a supplied `agent` is unresolved until available and explicitly corrected, never silently created

### Requirement: Behavior and projections are explicit

Only `current` SHALL declare `identity`, a nonempty ordered set of required scalar field names, and optional `on_match` (`conflict` by default, or `patch`). Optional `derive` rules SHALL specify `from` and `to` entity fields and a declared compatible relation, never an engine-managed relation. Entity references SHALL follow canonical key and alias rules.

#### Scenario: Reject ambiguous ownership
- **WHEN** a type declares `current` without an identity, uses an optional identity component or requests matching patches on an event
- **THEN** installation fails before that type is writable

#### Scenario: Portable starter definitions
- **WHEN** the documented software, personal, infrastructure and commitments examples are applied and bound together in a fresh store
- **THEN** software keys still validate, personal birthdays accept month and day without a year, commitments accept agents or people, and machine records are addressable by host without redefining core types

## REMOVED Requirements

### Requirement: Check lists stored violations
**Reason**: Validation now includes incomplete typed assertions and belongs to package checks, not a vocabulary tool.
**Migration**: Use `memi package check` or `memory_catalog` with `check:true`. Keep the scope-limited non-forgotten entity and relation diagnostics, suggestions, rule counts, and non-mutating `--name` binding preview. Add field diagnostics.

### Requirement: Agents can read the vocabulary in effect
**Reason**: A single catalog replaces vocabulary show and list.
**Migration**: Use `memi catalog --scope S` or `memory_catalog` for the effective union, owners, bindings and revisions; `memi catalog --package NAME` for one package.
