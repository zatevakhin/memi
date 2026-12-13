# memory-vocabularies Specification

## Purpose
Defines memi's vocabularies: entity types and relation types, the built-in `core` vocabulary,
bindings to scope patterns, enforcement on every write path, violations with the closest valid
form, `check`, versioning and narrowing, and the vocabulary read and admin operations.

## Requirements

### Requirement: Vocabularies define entity types and relation types

A vocabulary SHALL have a name, a description, a version and its definitions. An entity type SHALL have a name, an optional anchored key pattern, a case rule (`lower` or `exact`), a description and up to 5 examples that pass its rules. A relation type SHALL have a name, `from` and `to` ends (each `memory`, `entity` or type names), a description, an optional inverse label and optional roles. Type and relation names SHALL be unique across the store.

#### Scenario: A vocabulary is applied and shown
- **WHEN** `memi vocab apply --in software.json` runs with a definition holding type `mr` and relation `stacked_on`, then `memi vocab show --name software`
- **THEN** both exit 0, the first reports `version` 1 and `changed` true, and the second returns the same types and relations with `version` 1

#### Scenario: A duplicate name across vocabularies is refused
- **WHEN** vocabulary `software` defines type `mr`, vocabulary `infra` exists, and `memi vocab add-type infra mr --description x` runs
- **THEN** memi exits 1 with error code `invalid_argument` naming `mr` and vocabulary `software`, and `infra` is unchanged

#### Scenario: An example that breaks its type is refused
- **WHEN** `memi vocab add-type software pr --pattern '^[a-z0-9-]+#[0-9]+$' --example 'Repo#1' --case exact --description x` runs
- **THEN** memi exits 1 with error code `invalid_argument` naming the example, and no type `pr` exists

### Requirement: The core vocabulary applies to every scope

memi SHALL ship a built-in vocabulary `core` that applies to every scope and cannot be changed, bound, unbound or exported. Its types SHALL be person, org, place, host, device, project and event; its relations about, part_of, related, contradicts, elaborates, depends_on, owned_by, member_of, happened_at, located_at, and the reserved supersedes and derived_from.

#### Scenario: Core works in an unbound scope
- **WHEN** no vocabulary is bound and `memi remember --scope global --entity person:Alex "x"` runs
- **THEN** it exits 0, and the memory's `entities` is `["person:alex"]`

#### Scenario: Core cannot be changed
- **WHEN** `memi vocab add-type core thing --description x` and `memi vocab unbind core '*'` run
- **THEN** both exit 1 with error code `invalid_argument` saying that `core` is built in

### Requirement: Vocabularies bind to scope patterns

`memi vocab bind <vocabulary> <pattern>` SHALL bind a vocabulary to an exact scope, `*` or `prefix*`. The rules in effect for a scope SHALL be `core` plus every vocabulary with a binding that matches it. A binding SHALL not need the scope to exist. Binding the same vocabulary and pattern again SHALL be a no-op.

#### Scenario: A binding applies to matching scopes only
- **WHEN** `software` is bound to `project:*`, and `memi remember --scope project:new --entity mr:demo!1 "x"` and `memi remember --scope global --entity mr:demo!1 "y"` run
- **THEN** the first exits 0 although `project:new` did not exist, and the second exits 1 with error code `invalid_argument` and rule `entity_type_unknown`

#### Scenario: The union of bindings applies
- **WHEN** `software` is bound to `project:*` and `workspace` to `project:a`, and `memi remember --scope project:a --entity mr:demo!1 --entity decision:0067 "x"` runs
- **THEN** it exits 0 with both entities stored

### Requirement: Entity strings follow their type

An entity SHALL be written as `<type>:<key>`. The type, lowercased, SHALL be in effect for the write's scope. The key SHALL be non-empty, without control characters or surrounding whitespace, cased by the type's rule, and SHALL match the type's pattern unless it is an alias. The stored and returned string SHALL be the canonical key.

#### Scenario: Case is normalized by the type's rule
- **WHEN** in a scope bound to `software`, `memi remember --entity MR:WebApp!61 --entity 'path:src/Main.rs' "x"` runs
- **THEN** the memory's `entities` are `mr:webapp!61` and `path:src/Main.rs`

#### Scenario: Untyped and broken entities are refused
- **WHEN** in a scope bound to `software`, `memi remember --entity Node1 "x"` and `memi remember --entity 'mr:webapp 61' "y"` run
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
- **WHEN** an entity `thing:x` of no defined type is given to `memi update <id> --entity`, `memi supersede <id> --entity`, `memi consolidate --entity` and `memory_remember`
- **THEN** each fails with error code `invalid_argument` and rule `entity_type_unknown`, and no memory, version or link changes

#### Scenario: CLI and MCP report the same violation
- **WHEN** `memi remember --entity 'mr:WebApp !61' "x"` and `memory_remember` with the same entity run in a scope bound to `software`
- **THEN** the CLI error and the tool's `structuredContent` have the same message and `details`

#### Scenario: Old data does not block other changes
- **WHEN** a migrated memory still has the entity `Node1`, and `memi update <id> --pin` and `memi update <id> --summary s` run
- **THEN** both exit 0, and the memory still has the entity `Node1`

### Requirement: Violations name the rule and the closest valid form

A violation error SHALL name the first violation's value, rule, type or relation, and vocabulary, and its closest valid form when one exists. `details.violations` SHALL list every violation with `field`, `index`, `value`, `rule` and `suggestion`; `recovery.suggestions` SHALL map each value to its form. Suggestions SHALL use only entities visible to the session.

#### Scenario: The closest valid form is suggested
- **WHEN** in a scope bound to `software`, `memi remember --entity 'mr:WebApp !61' "x"` runs
- **THEN** memi exits 1, the message names `entity_key_invalid`, type `mr` and `software`, and `recovery.suggestions` maps `mr:WebApp !61` to `mr:webapp!61`

#### Scenario: An untyped key finds its entity
- **WHEN** entity `host:node1` is mentioned in an allowed scope, and `memi remember --entity Node1 "x"` runs
- **THEN** memi exits 1 with rule `entity_untyped`, and `recovery.suggestions` maps `Node1` to `host:node1`

#### Scenario: Suggestions disclose no disallowed scope
- **WHEN** the policy allows `work:*`, `host:node1` is mentioned only in `home:a`, and `memi remember --scope work:a --entity Node1 "x"` runs once with and once without that memory
- **THEN** both runs fail with the same error and no suggestion

### Requirement: Check lists stored violations

`memi vocab check` and `memory_vocab` with action `check` SHALL list each stored entity string of a memory that is not forgotten and each relation that breaks the rules of its scope, or is not canonical, with scope, value, rule and closest valid form, plus `total` and counts per rule. It SHALL read only allowed scopes. With `--name`, it SHALL check as if that vocabulary were bound to the selected scopes.

#### Scenario: Check lists legacy strings
- **WHEN** a migrated store has memories with entities `Node1`, `mr:WebApp!61` and `person:alex`, and `memi vocab check` runs
- **THEN** it exits 0 listing `Node1` with `entity_untyped` and `mr:WebApp!61` with `entity_type_unknown`, and not `person:alex`

#### Scenario: Check tries a binding first
- **WHEN** `software` is not bound, a memory in `project:a` has `mr:WebApp!61`, and `memi vocab check --name software --scope 'project:*'` runs
- **THEN** it lists that string with `entity_not_canonical` and suggestion `mr:webapp!61`, and no binding is created

#### Scenario: Check reads only allowed scopes
- **WHEN** the policy allows `work:*`, and `memi vocab check` runs once with a violating memory in `home:a` and once without it
- **THEN** both runs return the same result

### Requirement: Vocabularies change only through admin operations

Vocabularies SHALL change only through `memi vocab apply|add-type|add-relation|bind|unbind` and the admin tool `memory_vocab_admin`, in a session whose policy allows every scope. Each definition change SHALL increment the version and be kept in the history. An identical apply or add SHALL be a no-op; a different add of an existing name SHALL fail with `conflict`.

#### Scenario: Agents cannot extend a vocabulary
- **WHEN** a session with the `default` profile lists tools and calls `memory_vocab_admin`
- **THEN** `tools/list` has no `memory_vocab_admin`, the call fails, and `memi vocab list` is unchanged

#### Scenario: Additive change bumps the version
- **WHEN** `software` is at version 1 without relation `backports`, and `memi vocab add-relation software backports --from commit --to release --description x` runs twice
- **THEN** the first returns `version` 2 and `changed` true, and the second returns `version` 2 and `changed` false

#### Scenario: Restricted session cannot change vocabularies
- **WHEN** the policy allows only `work:*` and `memi vocab bind software 'work:*'` runs
- **THEN** memi exits 3 with error code `permission_denied`, and no binding exists

### Requirement: Narrowing is refused while stored data would break

Removing a type, relation, end, role or binding, and adding or changing a pattern or case rule, SHALL apply only when no stored data in any affected scope breaks the narrowed rule. Otherwise the change SHALL fail with `invalid_state`, write nothing, and list the first 100 breaking items and the total in `details`. Stored data SHALL never be rewritten by a vocabulary change.

#### Scenario: Unbind refused while in use
- **WHEN** `software` is bound to `project:*`, a memory in `project:a` mentions `mr:demo!1`, and `memi vocab unbind software 'project:*'` runs
- **THEN** memi exits 3 with error code `invalid_state` listing that memory, and the binding remains

#### Scenario: Unused type can be removed
- **WHEN** `software.json` without type `ci` is applied while no memory or relation uses `ci:`
- **THEN** it exits 0 with a new version, and `memi vocab show --name software` has no `ci`

### Requirement: Agents can read the vocabulary in effect

`memi vocab show [--scope S]` and `memory_vocab` with action `show` SHALL return the types and relations in effect for a literal scope (default: the default scope), each naming its vocabulary, with the vocabularies' versions and bindings. `memi vocab list` SHALL list every vocabulary with its version, bindings and counts.

#### Scenario: Show returns the union for a scope
- **WHEN** `software` is bound to `project:*` and `memory_vocab` is called with `{"action":"show","scope":"project:a"}` in a `default` session
- **THEN** the result lists core's and software's types and relations, each with its vocabulary, and equals `memi vocab show --scope project:a`

#### Scenario: List shows bindings and versions
- **WHEN** `software` at version 3 is bound to `project:*` and `work:acme*`, and `memi vocab list` runs
- **THEN** the result has `software` with `version` 3 and both bindings, and `core` with no binding

### Requirement: Fixed-width numeric keys get a safe suggestion

For an active type requiring exactly N decimal digits, a shorter digit-only key SHALL receive a zero-padded suggestion if it is valid and unambiguous. CLI and MCP `entity_key_invalid` messages SHALL state the active key pattern when defined, even without a suggestion. Show any suggested form in text and existing structured recovery fields. The original write SHALL still fail with `invalid_argument`. Suggestions SHALL NOT depend on invisible entities.

#### Scenario: Correctable width error
- **WHEN** a bound `decision` type requires `^[0-9]{4}$` and an agent tries `memi remember --entity decision:101 "Check the release"` or equivalent `memory_remember`
- **THEN** `entity_key_invalid` shows `^[0-9]{4}$` in the message and `decision:0101` in the message, violation suggestion and `recovery.suggestions`, nothing is stored and an explicit corrected retry succeeds

#### Scenario: Ambiguity is not silently repaired
- **WHEN** a type accepts either three or five digits, no matching visible entity exists and the supplied key has two digits
- **THEN** the error shows the pattern without choosing a width or creating an entity
