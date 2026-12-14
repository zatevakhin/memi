# memory-vocabularies Specification

## Purpose
Defines memi's vocabularies: entity types and relation types, the built-in `core` vocabulary,
bindings to scope patterns, enforcement on every write path, violations with the closest valid
form, `check`, versioning and narrowing, and the vocabulary read and admin operations.

## Requirements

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

### Requirement: Entity strings follow their type

An entity SHALL be written as `<type>:<key>`. The type, lowercased, SHALL be in effect for the write's scope. The key SHALL be non-empty, without control characters or surrounding whitespace, cased by the type's rule, and SHALL match the type's pattern unless it is an alias. The stored and returned string SHALL be the canonical key.

#### Scenario: Case is normalized by the type's rule
- **WHEN** in a scope bound to `software`, `memi write --entity MR:WebApp!61 --entity 'path:src/Main.rs' "x"` runs
- **THEN** the memory's `entities` are `mr:webapp!61` and `path:src/Main.rs`

#### Scenario: Untyped and broken entities are refused
- **WHEN** in a scope bound to `software`, `memi write --entity Node1 "x"` and `memi write --entity 'mr:webapp 61' "y"` run
- **THEN** both exit 1 with error code `invalid_argument`, the first with rule `entity_untyped` and the second with `entity_key_invalid`, and nothing is stored

### Requirement: Relations follow their definitions

A relation write SHALL name a relation in effect for its scope, with ends whose kinds and types the relation's `from` and `to` list, and a role only from its roles. `supersedes` and `derived_from` SHALL be written only by supersede, consolidate and import. Removing a relation SHALL need no vocabulary.

#### Scenario: Ends must be allowed
- **WHEN** in a scope bound to `software`, `memi link add mr:demo!2 mr:demo!1 --relation stacked_on` and `memi link add host:node1 mr:demo!1 --relation stacked_on` run
- **THEN** the first exits 0, and the second exits 1 with error code `invalid_argument` and rule `relation_end_not_allowed`

#### Scenario: Unknown relations and roles are refused
- **WHEN** `memi link add <a> <b> --relation split_from` and `memi link add session:<id> pr:demo#1 --relation worked_on --role boss` run in a scope bound to `software`
- **THEN** both exit 1 with error code `invalid_argument`, with rules `relation_unknown` and `relation_role_not_allowed`

#### Scenario: A legacy relation can be removed
- **WHEN** a store migrated from schema 1 has a `split_from` link from `<a>` to `<b>`, and `memi link remove <a> <b> --relation split_from` runs
- **THEN** it exits 0 with `changed` true, and `memi get <a>` lists no `split_from` link

### Requirement: Every write path enforces the vocabularies

remember, update, supersede, consolidate and link add SHALL refuse a violation with `invalid_argument` and write nothing, through the CLI, the protocol and MCP alike. Import SHALL refuse the violating record and import the rest. Sources sync SHALL skip the violating document with an error diagnostic. A write SHALL check only the fields it sets.

#### Scenario: Every write refuses an unknown type
- **WHEN** an entity `thing:x` of no defined type is given to `memi write --id <id> --entity`, `memi write --supersede <id> --entity`, `memi maintenance consolidate --entity` and `memory_write`
- **THEN** each fails with error code `invalid_argument` and rule `entity_type_unknown`, and no memory, version or link changes

#### Scenario: CLI and MCP report the same violation
- **WHEN** `memi write --entity 'mr:WebApp !61' "x"` and `memory_write` with the same entity run in a scope bound to `software`
- **THEN** the CLI error and the tool's `structuredContent` have the same message and `details`

#### Scenario: Old data does not block other changes
- **WHEN** a migrated memory still has the entity `Node1`, and `memi write --id <id> --pin` and `memi write --id <id> --summary s` run
- **THEN** both exit 0, and the memory still has the entity `Node1`

### Requirement: Violations name the rule and the closest valid form

A violation error SHALL name the first violation's value, rule, type or relation, and vocabulary, and its closest valid form when one exists. `details.violations` SHALL list every violation with `field`, `index`, `value`, `rule` and `suggestion`; `recovery.suggestions` SHALL map each value to its form. Suggestions SHALL use only entities visible to the session.

#### Scenario: The closest valid form is suggested
- **WHEN** in a scope bound to `software`, `memi write --entity 'mr:WebApp !61' "x"` runs
- **THEN** memi exits 1, the message names `entity_key_invalid`, type `mr` and `software`, and `recovery.suggestions` maps `mr:WebApp !61` to `mr:webapp!61`

#### Scenario: An untyped key finds its entity
- **WHEN** entity `host:node1` is mentioned in an allowed scope, and `memi write --entity Node1 "x"` runs
- **THEN** memi exits 1 with rule `entity_untyped`, and `recovery.suggestions` maps `Node1` to `host:node1`

#### Scenario: Suggestions disclose no disallowed scope
- **WHEN** the policy allows `work:*`, `host:node1` is mentioned only in `home:a`, and `memi write --scope work:a --entity Node1 "x"` runs once with and once without that memory
- **THEN** both runs fail with the same error and no suggestion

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

### Requirement: Fixed-width numeric keys get a safe suggestion

For an active type requiring exactly N decimal digits, a shorter digit-only key SHALL receive a zero-padded suggestion if it is valid and unambiguous. CLI and MCP `entity_key_invalid` messages SHALL state the active key pattern when defined, even without a suggestion. Show any suggested form in text and existing structured recovery fields. The original write SHALL still fail with `invalid_argument`. Suggestions SHALL NOT depend on invisible entities.

#### Scenario: Correctable width error
- **WHEN** a bound `decision` type requires `^[0-9]{4}$` and an agent tries `memi write --entity decision:101 "Check the release"` or equivalent `memory_write`
- **THEN** `entity_key_invalid` shows `^[0-9]{4}$` in the message and `decision:0101` in the message, violation suggestion and `recovery.suggestions`, nothing is stored and an explicit corrected retry succeeds

#### Scenario: Ambiguity is not silently repaired
- **WHEN** a type accepts either three or five digits, no matching visible entity exists and the supplied key has two digits
- **THEN** the error shows the pattern without choosing a width or creating an entity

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

### Requirement: Package files may be JSON, YAML or TOML

`memi package apply --in FILE` SHALL accept JSON (`.json`), YAML (`.yaml`, `.yml`) or TOML (`.toml`), chosen by the extension, case-insensitively. The CLI SHALL parse the file into the JSON object a JSON file gives, keeping integers and floats distinct. The control protocol, MCP, storage, events, export and import SHALL carry JSON only.

#### Scenario: Each format is accepted by its extension
- **WHEN** the same definition is saved as `software.json`, `software.yaml`, `software.yml` and `software.toml` and `memi package apply --in` runs on each in a fresh store
- **THEN** each exits 0 and the stored definition is identical

#### Scenario: The same definition from three formats is one version
- **WHEN** `software.json` is applied, then `software.yaml` and `software.toml` with the same content
- **THEN** the first reports `version` 1 and `changed` true, the other two report `version` 1 and `changed` false

#### Scenario: Starter packages are TOML
- **WHEN** the documented starter packages in `docs/packages/` are applied
- **THEN** they are `.toml` files and define exactly the definitions the former JSON files did

### Requirement: Package file errors are explicit

A syntax error SHALL be reported as `invalid_argument` with the file path, the format and the line and column, and nothing SHALL be applied. Any other extension, including none, SHALL be refused with an error that names the supported extensions. Memi SHALL NOT infer the format from the content, and `package apply` has no standard-input form.

#### Scenario: A parse error names file, format and position
- **WHEN** `memi package apply --in broken.toml` (or `.yaml`, `.json`) names a file with a syntax error
- **THEN** it exits 1 with `invalid_argument` and a message that contains the file path, the format and the line and column, and nothing is applied

#### Scenario: An unknown extension is refused
- **WHEN** `memi package apply --in software.txt` or `--in software` or `--in -` runs
- **THEN** it exits 1 with `invalid_argument` naming `.json`, `.yaml`, `.yml` and `.toml`, and nothing is applied
