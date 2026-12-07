# Vocabularies

A vocabulary is a named, versioned set of entity types and relation types. Entities are written as `<type>:<key>`, such as `person:alex` or `mr:webapp!61`. A type has a name, an optional anchored key pattern (`^...$`, matched with the `regex` crate in linear time), a case rule (`lower` lowercases the key, `exact` keeps it), a description and up to five examples that must pass its rules. A relation type has a name, the allowed `from` and `to` ends (`memory`, `entity` for any type, or type names), a description, an optional `inverse` label for the incoming direction and an optional closed list of `roles`. Type and relation names are unique across the store, so vocabularies never disagree about a name. `supersedes`, `derived_from`, `mentions` and `near_duplicate` are reserved.

## Core

The built-in vocabulary `core` applies to every scope. It cannot be changed, bound, unbound or exported, and `memi vocab show --name core` shows it. Its types are `person`, `org`, `host`, `device` and `project` (a lowercase slug such as `alex` or `node1`), `place` (a slug that may nest with `/`, such as `de/berlin`) and `event` (a date with an optional slug, such as `2026-12-06-launch`). Its relations are `about`, `part_of`, `related`, `contradicts`, `elaborates`, `depends_on`, `owned_by`, `member_of`, `happened_at`, `located_at`, and the reserved `supersedes` and `derived_from`.

## Defining and binding

Every other vocabulary is data, changed only by admin operations in a session whose scope policy allows every scope; a restricted session gets `permission_denied`. The MCP tool for changes is `memory_vocab_admin`, in the `admin` toolset only. A read-only server refuses changes with `read_only`.

```sh
memi vocab apply --in docs/vocabularies/software.json
memi vocab bind software 'project:*'
memi vocab add-type software ticket --pattern '^[a-z]+-[0-9]+$' --description 'Tracker ticket' --example abc-12
memi vocab add-relation software backports --from commit --to release --description 'Backported into the release'
memi vocab show --scope project:demo
memi vocab list
```

`memi vocab apply --in FILE` reads the file in the CLI, so a relative path is resolved where the command runs. Apply is declarative: the stored definition becomes the file's, and a type or relation missing from the file is removed. Applying the same definition again is a no-op (`changed` false, the same `version`). `add-type` and `add-relation` add one definition; repeating an identical one is a no-op, and a different one under an existing name fails with `conflict`. Each change of a definition increments the vocabulary's `version` and is kept in its history; binding and unbinding are recorded without changing the version. Every change appends a `vocabulary.changed` event with the vocabulary, version and action, never the definition.

`memi vocab bind <vocabulary> <pattern>` binds a vocabulary to an exact scope, `*`, or `prefix*`, with the scope policy's syntax. The rules in effect for a scope are `core` plus every vocabulary bound to a matching pattern. A binding does not need the scope to exist, and binding twice is a no-op.

[`vocabularies/software.json`](vocabularies/software.json) is an example vocabulary for software work (repositories, pull and merge requests, commits, releases, agent sessions, CI runs). It is not built in: apply it, or your own file, to the stores that need it.

## Reading the rules

`memi vocab show [--scope S]` (the MCP tool `memory_vocab`, action `show`) returns the types and relations in effect for a literal scope, default the default scope, each naming its vocabulary, and the vocabularies in effect with their versions and bindings. `memi vocab show --name V` returns V's definition in the `apply` format with its `version`, `updated_at` and `bindings`. `memi vocab list` lists every vocabulary with its version, bindings and counts.

Under a restricted scope policy, `vocab show --scope S` of a scope outside the policy fails with `permission_denied`, and every read lists only the bindings that can match an allowed scope (a binding to `home:a` or `home:*` is hidden from a session allowed only `work:*`; `*` stays). The rules in effect for an allowed scope are the same either way.

## Check

`memi vocab check [--scope PATTERN]... [--name V] [--limit N]` (`memory_vocab`, action `check`) lists every stored entity string of a memory that is not forgotten, and every relation, that breaks the rules in effect for its scope, with its scope, value, rule and, where one exists, the closest valid form in `suggestion`. Rules are `entity_untyped`, `entity_type_unknown`, `entity_key_invalid`, `entity_not_canonical` (it resolves, but is stored in another form, such as `mr:WebApp!61` for `mr:webapp!61`), `relation_unknown`, `relation_end_not_allowed` and `relation_role_not_allowed`. The result has `total`, `counts` per rule and at most `limit` items (default 100, at most 1000). Only scopes the session may read are checked. With `--name V`, check evaluates as if V were also bound to the selected scopes, which tries a binding before making it:

```sh
memi vocab check --name software --scope 'project:*'
```

## Narrowing

Adding is always allowed: a new type, relation, end, role or example, a changed description or inverse label, a removed pattern. A narrowing (removing a type, relation, end, role or binding, or adding or changing a pattern or case rule) applies only when no stored data would newly break. Otherwise it fails with `invalid_state`, writes nothing, and lists the first 100 breaking items in `details.violations` with the `total`. Stored data is never rewritten by a vocabulary change; data that was already listed by `check` does not block a narrowing.

## Schema 2 migration

Vocabularies need store schema 2. When a newer `memi serve` starts on a schema 1 store, it first writes a consistent copy beside the store with `VACUUM INTO`, named `memi.db.schema1-<UTC time>.bak`, then migrates in one transaction: it creates the vocabulary, entity and relation tables, moves every link into the relation table (a link whose two ends are both unknown is unreachable and dropped), lowercases the entity filter index instead of stemming it, and sets the schema to 2. The log reports the relations moved and dropped. If the copy or the migration fails, the server exits and the store file is unchanged. A fresh store is created at schema 2 directly, and a store already at schema 2 is opened without a copy.

The migration is a one-way door: an older memi refuses a schema 2 store with `schema_too_new`. To roll back, stop the server, put the `.bak` file back in place of the store, and run the older binary; writes made after the migration are lost unless re-entered.

Rehearse on a copy first. Copy the stopped store file into a temporary `MEMI_HOME`, start the new binary there, apply and bind your vocabularies, and run `memi vocab check`:

```sh
rehearsal=$(mktemp -d)
cp /path/to/stopped/memi.db "$rehearsal/memi.db"
MEMI_HOME=$rehearsal memi serve &
MEMI_HOME=$rehearsal memi vocab apply --in docs/vocabularies/software.json
MEMI_HOME=$rehearsal memi vocab check
```

When the rehearsal is clean, stop the old server, start the new one on the live store, and apply the same vocabularies right away.
