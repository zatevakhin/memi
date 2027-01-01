# Packages

A package defines words for a store: kinds, types with fields, entity types, relations and views. It is a file in TOML, YAML or JSON and holds data, never code. This applies the starter package for software work and uses it in all scopes that start with `project:`:

```sh
memi package apply --in docs/packages/software.toml
memi package bind software 'project:*'
memi catalog --scope project:demo
memi catalog
```

You do not need a package. `memi write` with plain text works without one. For a first example that starts from a need, read [Add structure](../guides/add-structure.md).

The [ready-made packages](../packages/README.md) cover software work, promises, birthdays, machines, open tasks and what agents have learned. They are examples, not built in. Apply the ones you want, or write your own.

Two lists of commands apply and bind several of them at once. Run them in the folder `docs/packages`, because the names of the files in them have no folder:

| Command | Sets up |
| --- | --- |
| `memi exec --in agents.txt` | [One memory for several agents](../guides/several-agents.md): `software`, `knowhow`, `work` and `infrastructure` |
| `memi exec --in demo.txt` | The packages and scopes of the [demo](../guides/get-started.md#what-the-demo-is-made-of): `software`, `commitments`, `personal` and `infrastructure`. Put your own scopes into it first. |

## What a file holds

A file has a `name`, a `description` and any of these sections:

| Section | Defines | With |
| --- | --- | --- |
| `kinds` | What sorts of records there are | A description |
| `types` | Records with fields | See [Types and fields](#types-and-fields) |
| `entities` | Types of things | `name`, `description`, `pattern`, `case`, up to five `examples` that fit |
| `relations` | How things and records are connected | `name`, `description`, `from`, `to`, and perhaps `inverse` and `roles` |
| `views` | Declarative saved questions | A `query`; see [Views](query.md#views) |
| `lua_files` | Computed views and operations | [Self-describing Lua files](lua.md#save-a-program) |

- **An entity** is written `type:key`, such as `person:alex` or `mr:webapp!61`. `pattern` is a regular expression for the key, from `^` to `$`, in the syntax of Rust's `regex`. `case` is `lower` (the key becomes lowercase) or `exact`.
- **A relation** allows certain ends: `memory`, `entity` for any thing, or names of entity types. `inverse` is its name when read from the other end. `roles` is a closed list.
- **Names** are unique in the whole store, for each of entity types, relations, kinds and types. So packages cannot disagree about one. A kind and a type may have the same name. `supersedes`, `derived_from`, `mentions` and `near_duplicate` are reserved.
- **All packages share one set of things.** `person:alex` is the same Alex everywhere.

### Core

The package `core` is built in and applies to every scope. You cannot change, bind, unbind or export it. `memi catalog --package core` shows it.

| Core has | |
| --- | --- |
| Kinds | `note`, `fact`, `preference`, `procedure`, `event`, `reference`, and `insight` for consolidation |
| Record types | `reference`, one per exact `place` in each scope |
| Entity types with a simple lowercase key, such as `alex` | `person`, `org`, `host`, `device`, `project` |
| `place` | May be nested, such as `de/berlin` |
| `event` | A date and perhaps a name, such as `2026-12-06-launch` |
| Relations | `about`, `part_of`, `related`, `contradicts`, `elaborates`, `depends_on`, `owned_by`, `member_of`, `happened_at`, `located_at`, and the reserved `supersedes` and `derived_from` |

A core `reference` has a title in `summary`, your own summary in `text`, and an optional `fields.author_description` from the author's OKF `description`. `place` is free text and is never fetched. See [Keep a reference](records.md#keep-a-reference).

If the server warns that an installed package already owns the `reference` kind or type, both core entries stay disabled throughout that store, even if the package is unbound. OKF sync is refused until the collision is resolved. The old definition and records stay in place. Check `memi catalog --package core` and `memi catalog --package OWNER` (the warning names the owner). Back up with JSONL before changing the package. If the name is unused, remove it from the definition and reapply the package. If records use it, add a differently named definition and plan a migration in an isolated store first; package apply refuses to remove definitions still in use. Unbinding alone does not resolve the collision. New packages cannot claim either name.

## Defining and binding

Only an admin changes packages: the command line, or the MCP tool `memory_package` in a [profile](mcp.md#profiles) that has it, such as `admin`. The session must be allowed to use every scope, else it gets `permission_denied`. A read-only server refuses with `read_only`. Agents read definitions with `memory_catalog`.

### Apply

- `memi package apply --in FILE` reads the file where the command runs. The ending decides the format: `.json`, `.yaml`, `.yml` or `.toml`. Any other ending is refused, and there is no form for standard input.
- The same package in any format gives the same definition. TOML has no null: leave the key out. A TOML date without quotes becomes a text.
- After an apply, the store has exactly what the file says. What is missing in the file is removed, if no record uses it. Applying the same file again changes nothing (`changed` is false).
- Each change gets the next `version` and stays in the history. It makes an event `package.changed` without the definition.
- The file is checked as a whole first. An unknown field type, a default that is not in the enum, a name used twice, a type with an unknown kind or a wrong `derive` rule is refused, with the place of the error. A syntax error names file, format, line and column.

### Bind

- `memi package bind <package> <pattern>` takes a scope, `*`, or a start such as `project:*`. The scope does not have to exist yet. Binding twice changes nothing. `memi package unbind` takes it back. Neither changes the version, and each makes an event `package.changed` with its own `action`.
- The rules of a scope are `core` and all packages bound to it. Nothing is inherited or overridden.
- If a field accepts `person` or `agent`, but no bound package defines `agent`, a value `agent:x` stays as an open issue until one does. `software` defines `agent`.

## Types and fields

A type belongs to a kind and adds fields with simple values. It has a `kind`, a `description`, a `behavior` and `fields`; the first three are required. The description explains the type, not an individual record.

| Part | Where it comes from | Examples |
| --- | --- | --- |
| Record properties | Already available on records; inspect with `memi get ID`. | `id`, `scope`, `kind`, `summary`, `text`, `topics`, `entities`, `source`, `importance`, links, `state`, `pinned`, `expires_at`, timestamps and `version` |
| Declared fields | The type defines them; supply them inside `fields`. | `commitment` declares `responsible`, `beneficiary`, `status` and `due`. Its `fields.status` (such as `done`) is not the record's `state` (such as `live`). |
| Optional type settings | Set on the type, not on a record. Unset keys do not appear in the catalog. | `limits`: warn or refuse above a character threshold for `summary` or declared string fields. `embed = false`: skip document embeddings for this type. `expire`: set a lifetime from the last edit when the resulting fields match. `forget`: optionally wait after expiry, require a lasting incoming link, or drop embeddings on forgetting. |

For example, `limits.summary = { warn_above = 120 }` under a type warns without cutting a written summary. `limits.fields.summary = { warn_above = 40, refuse_above = 80 }` requires a declared string field called `summary` and applies independently. The body is not limited. Length counts Unicode scalar values, not bytes. Automatic summaries fit the smaller configured threshold. Applying a limit preserves earlier written values; check them with `memi package check`.

| Field type | Value |
| --- | --- |
| `string`, `integer`, `number`, `boolean` | As in JSON. The text `"64"` does not become a number. |
| `enum` | One of `values` |
| `date` | `YYYY-MM-DD` |
| `datetime` | RFC 3339 |
| `entity` | A thing of one of the types in `accepts` |

A field may also have a `description`, `required` and a `default`. Defaults apply to new records, never to old ones. There are no expressions.

| Behavior | Means |
| --- | --- |
| `record` | Every write makes a new record, also with the same content |
| `event` | The same, for things that happened. A key stops a repeated write. |
| `current` | At most one live record for each scope, type and `identity`, such as one inventory per host |

For `current`, `identity` is an ordered list of required fields, at least one. A second record with the same identity is refused with `conflict` and the ID, version and fields of the first. With `on_match: patch` in the type, the new values change the first one instead. `expected_version` is always respected. Entities are compared by their normal form, so an alias finds the same record.

A `derive` rule such as `{"from": "person", "relation": "works_at", "to": "employer"}` makes a relation from two entity fields. `memi get` shows it in `derived_relations`, `memi graph` as an edge with `supported_by`: the records it comes from. When such a record changes or is forgotten, only its part goes away, never a link somebody wrote.

## Typed writes

The type `machine` comes from the package [`infrastructure`](../packages/infrastructure.toml), so the scope needs that one first:

```sh
memi package apply --in docs/packages/infrastructure.toml
memi package bind infrastructure 'fleet:*'
memi write --scope fleet:home --type machine --fields '{"host":"host:desk","ram_gb":64,"os":"NixOS"}' "Primary development machine."
```

The answer has the ID, as `id` under `memory`. Put it in place of `ID` to change a field:

```sh
memi write --id ID --expected-version 1 --fields '{"ram_gb":128}'
```

A write can also come from a file, here `write.json`:

```json
{"scope":"fleet:home","type":"machine","text":"Keeps the backups.","fields":{"host":"host:attic","ram_gb":8}}
```

```sh
memi write --in write.json
```

For several at once, the file holds `{"scope": ..., "writes": [...]}`.

The type decides the kind and the rules for the fields. With fields, the text may be left out.

### Wrong values

| Mistake | What happens |
| --- | --- |
| An unknown type, a field the type does not have (`statuz`), or a kind that does not fit | The write fails and names the value and the command that shows what exists |
| A wrong value in a known field, or a required field without a value | The record is stored as `incomplete`. `validation.issues` has the field, code, reason and the rejected value. |

A rejected value is never used as a fact, an identity, a mention or a relation. A valid value for the same ID later removes the issue.

### Changing fields

- `--fields` with `--id` changes only the fields you name. `null` empties one. A wrong value cannot replace a valid one.
- Every change makes a new version. History keeps the old values, issues, text and the version of the definition.
- A record is judged by the definition of today. If a package gets a new required field, old records become `incomplete` without a new version. `memi package check` lists them (`kind` `field`).
- `rendered_text` is made of the valid fields, by name, and the text. Search, briefings and embeddings use it, so an old value never stays in it.

### Evidence and batches

- `evidence` names live records in the same scope. If one is changed, forgotten or purged, the new record becomes `needs_review` or `unsupported` and is left out of briefings, [as with insights](records.md#support-of-an-insight). The source is not marked as consolidated. memi remembers the version of the source: `get`, `query` and `recall` show it as `captured_version`, and `derived_from` links keep it.
- `writes` stores several records in one scope, all or none. `as` gives one a label, and `$label` in the `evidence` of a later one means it. If one fails, the error has its position and nothing is saved, not even events, entities or keys. `memi exec` is different: each of its lines is saved for itself.

### Authority

`authority` is `local`. `external`, with an `authority_locator` that is one of the record's `references`, says that another system owns the fact. It is only a label: memi never asks that system. A reference alone does not make a record external.

### Replacing the owner of a key

`memi write --supersede <id> TEXT --type T --fields JSON` moves the key from the old record to the new one in one step. As always, the new one takes over topics, connections, importance, pin, metadata, source and mentions that you do not set; its kind comes from its type. Whatever would give a key two live owners (a restore, an edit, an import) is refused with `conflict`.

## Reading the rules

| Command | Shows |
| --- | --- |
| `memi catalog` | All packages with version, bindings and counts |
| `memi catalog --scope S` | The types and relations in effect in S, each with its package |
| `memi catalog --package P` | The definition of P as `apply` reads it, with `version`, `updated_at` and `bindings` |

With limited scopes, a scope you may not read fails with `permission_denied`, and you see only the bindings that can match a scope you may read. With `work:*`, a binding to `home:a` or `home:*` is hidden, and `*` stays. The rules of a scope you may read are always complete.

## Writing entities

Every write that sets entities checks them: `write`, `maintenance consolidate --entity`, `exec`, and the `entities` at the top of synced documents. It checks only what it sets. So you can still pin, change or supersede a record whose old entities break a newer rule.

A value goes through these steps:

1. It needs a type, else `entity_untyped`.
2. The type must be in effect in the scope, else `entity_type_unknown`.
3. The case of the key follows the type.
4. An alias becomes the main key.
5. Everything else must fit the pattern, else `entity_key_invalid`.

`MR:WebApp!61` is stored as `mr:webapp!61`; `path:src/Main.rs` (an `exact` type) stays. Two values with the same result are stored once.

### When a value is refused

The whole write fails with `invalid_argument`. This happens before memi looks for a repeated write, and nothing is stored. The message names the first problem:

```text
entity `project:Tea Shop` breaks `entity_key_invalid` of type `project` (vocabulary `core`); expected key pattern `^[a-z0-9][a-z0-9._-]*$`; closest valid form `project:teashop`
```

| Part of the error | Holds |
| --- | --- |
| `details.violations` | Every problem: `field`, `index`, `value`, `rule`, the type, the package, and a `suggestion` or the `examples` of the type |
| `recovery.suggestions` | The closest valid form of each value, if there is one |
| `recovery.package` | The `memi catalog --scope` command for this scope |

A suggestion comes from the rules and from things you may see:

- `Node1` without a type suggests a thing whose key or alias is the same without regard to case, such as `host:node1`. Several are listed as `candidates`.
- An unknown type suggests one that differs by at most two letters.
- A wrong key suggests itself in the right case and without spaces, if that fits. If the pattern has a fixed number of digits, such as `^[0-9]{4}$`, it suggests zeros in front. A choice such as `^([0-9]{3}|[0-9]{5})$` gives no suggestion.
- A thing that exists only in scopes you may not read is never suggested.

memi never applies a suggestion by itself. Look at it and write again. When a synced document breaks a rule, its record stays as it was, the message names the file and the rule, and the sync exits with 3.

## Entities

Each `type:key` is one thing in the store with an ID of its own, whichever scope mentions it. The first write that names it creates it. Give it a name and other keys like this:

```sh
memi write --scope project:demo --entity host:node1 'Backups run on node1'
memi entity set host:node1 --name 'Build host' --description 'Runs the nightly builds'
memi entity alias host:node1 host:node1.local
memi write --scope project:demo --entity host:node1.local 'node1 has 2 TB free'
memi query --scope project:demo --entity host:node1.local
memi entity show host:node1
```

- **Without your care** a thing has no name, description or aliases. It exists as long as a record, in any state, or a relation mentions it.
- **Curating** is for admins, like packages: `memi entity add|set|alias|unalias|remove` (`memory_entity`). It sets a name, a description, metadata (a JSON object) and aliases. `add` creates the thing if needed and checks its key. `remove` takes all that away, and deletes the thing if nothing mentions it.
- memi never takes names, aliases or descriptions from the text of records.
- Each change makes an event `entity.changed` with the ID and the action. Things that come and go with records make none.

### Aliases

An alias is another key of the same type, such as a short session ID. It follows the case of the type, but not its pattern. It cannot be a main key or an alias of another thing of the type. A write with an alias stores the main key. Adding or removing an alias also changes how old records are found, without a new version of them.

### Finding

- `memi entity list` has `--type`, `--match`, `--scope`, `--limit` and `--cursor`. `--match` looks for a part of the key, an alias or the name, without regard to case. `memi entity show` takes a key, an alias or an ID, and shows the rules of its type as `type_definition` if a package defines it.
- `list` is ordered by key.
- Both count `memories`, without forgotten ones, and `relations`, in the scopes you may read.
- You see a thing if it is curated, if a record that is not forgotten mentions it in a scope you may read, or if it is at the end of a relation you may see. Otherwise it is `not_found`.
- `--entity` in `query` and `recall` finds the main key and its aliases. An unknown value is compared with what is stored, without regard to case. There are no word stems: `service:cache` does not find `service:caches`.
- `--entity-type T`, once or more, finds records that mention any thing of type T.
- `recall` also reads each word of a question as a thing, with or without its type: `webapp#1286` finds `pr:webapp#1286`. `matched_by` then has `entity`.

## Relations

A relation connects two records, a record and a thing, or two things, in one direction. `memi link add <from> <to> --relation R` (`memory_link` with the action `add`) takes record IDs, entity keys, aliases or entity IDs.

| Option | Means |
| --- | --- |
| `--role ROLE` | One of the roles of R. In `software`, `worked_on` has `operator`, `worker` and `reviewer`: who reviewed something `worked_on` it as `reviewer`. |
| `--since`, `--until` | When it is true: a date or an RFC 3339 time, stored as you write it. `since` must not be after `until`. `graph` shows all; leads and warnings in search use only current ones. |
| `--evidence ID` | A record that supports it: not forgotten, and in a scope you may read |
| `--scope S` | The scope, if both ends are things |

### Which one to use

| Case | Use |
| --- | --- |
| Two records are about the same thing | The same entity in both. That is a mention, not a claim. |
| A record is a live exception to a general rule | `elaborates`, from the exception to the rule |
| Two records claim different things | `contradicts` |
| A record replaces another one completely | `write --supersede` |

The exception does not revoke the rule. `$rule` and `$exception` hold the IDs of the two records:

```sh
rule=$(memi write --scope demo 'The release procedure needs two reviewers.' | jq -r .memory.id)
exception=$(memi write --scope shared 'Weekend hotfixes need one approver.' | jq -r .memory.id)
memi link add "$exception" "$rule" --relation elaborates
memi --no-touch context --scope demo --scope shared --query 'release procedure'
```

Work history, with the [software package](../packages/software.toml) bound to `project:*`. `$event` holds the ID of a record, here a review:

```sh
event=$(memi write --scope project:webapp --kind event 'Release review' | jq -r .memory.id)
memi link add session:01abcdef-0000-4000-8000-000000000001 pr:webapp#1286 --relation worked_on --role worker --since 2026-12-01 --until 2026-12-03 --scope project:webapp
memi link add session:01abcdef-0000-4000-8000-000000000001 "$event" --relation worked_on --role reviewer --since 2026-12-04
memi get "$event"
memi graph session:01abcdef-0000-4000-8000-000000000001
```

### Rules

- **Scope.** A relation lives in the scope of its `from` record, else of its `to` record, else in the scope of the request.
- **Checks.** The relation, its ends and its role must be defined for that scope. Otherwise `details.violations[0].rule` is `relation_unknown`, `relation_end_not_allowed` or `relation_role_not_allowed`, and `recovery.package` has the command that shows the rules.
- **Things** at an end follow the rules of [Writing entities](#writing-entities) and are created if they are new.
- **Reserved.** Only memi writes `supersedes` and `derived_from`. `mentions` and `near_duplicate` are worked out and cannot be defined.
- **Twice.** The same ends, relation, role and scope are one relation. Adding it again with the same times and evidence changes nothing (`changed` is false). With others it fails with `conflict` and shows the stored `scope`, `since`, `until` and, if you may read it, `evidence`: remove it, then add it again. Relations between two things can exist once in each scope.
- **Removing.** `memi link remove <from> <to> --relation R [--role ROLE]` works also when no package defines R any more, as for old `split_from` links.

### What you see

`memi get` has relations between records in `links.outgoing` and `links.incoming`, and those with a thing in `relations.outgoing` and `relations.incoming`, with the `id`, `key` and `name` of the thing. `role`, `since`, `until` and `evidence` are there when set.

You see a relation if you may read its scope and the scopes of its records. Its evidence shows only if you may read that too. To write one, you must be allowed to use all of them. The events `link.added` and `link.removed` carry IDs, the scope and `{relation, role}`, never a key.

Purging a record deletes its relations, except the `derived_from` links of insights. It deletes things that nothing mentions any more, and the record is no longer the evidence of other relations.

## Graph

`memi graph <node>` (`memory_graph`, method `graph`) shows what is around a record or a thing. `<node>` is an ID, a `type:key` or an alias.

| Option | Means |
| --- | --- |
| `--depth 1..3` | How many steps; default 1 |
| `--relation R` | Only these relations, also `mentions` and `near_duplicate` |
| `--scope PATTERN` | Only records and relations of these scopes |
| `--include-forgotten` | Also forgotten records |

The result is `{nodes, edges, truncated}` with at most 100 nodes; `truncated` says that there were more. In each step, live records and things come first, so the limit cuts what is not current. Among them, relations come before `mentions` and `near_duplicate`, then the newest first.

| Part | Holds |
| --- | --- |
| A record | `kind` `memory`, `id`, `scope`, `memory_kind`, `state`, `summary` |
| A thing | `kind` `entity`, `id`, `key`, `name` |
| The thing you asked for, in addition | `aliases`, `description`, `metadata`, and the counts of `entity show` |
| An edge | `from`, `to`, `relation`, `scope`, and `role`, `since`, `until`, `evidence` and `similarity` when set |

The start comes first. What you may not see is left out. If you ask for a thing you may not see, it is `not_found`, like an unknown key; a record in a scope you may not read is `permission_denied`. The graph records no use.

### Neighbours in search results

Every result of `recall` and `query` has `neighbours`: `total`, `counts.out` and `counts.in` for each relation, and `first`, at most five of them. Those are ordered by direction (outgoing first), name and age, each with `relation`, `direction`, `role` and the other end.

Mentions, near-duplicates, forgotten records and what you may not read are not counted. A record without relations has `{"total":0,"counts":{"out":{},"in":{}},"first":[]}`. `memi graph` and `memi get` show the rest, also relations of the past. For leads and warnings in search, see [Relationship follow-ups](retrieval.md#relationship-follow-ups).

## Check

`memi package check` (`memory_catalog` with `check: true`) lists the entities and relations in the store that break the rules of their scope. With `--name`, it acts as if that package were bound too, so you can try a binding first:

```sh
memi package check --name software --scope 'project:*'
```

| Rule | The value |
| --- | --- |
| `entity_untyped` | Has no type |
| `entity_type_unknown` | Has a type that is not in effect here |
| `entity_key_invalid` | Does not fit the pattern |
| `entity_not_canonical` | Is right, but stored in another form, such as `mr:WebApp!61` |
| `relation_unknown`, `relation_end_not_allowed`, `relation_role_not_allowed` | See [Rules](#rules) |

The result has `check.total`, `check.counts` for each rule, and in `check.items` up to `--limit` items (100, at most 1000) with scope, value, rule and, if there is one, a `suggestion`. Forgotten records and scopes you may not read are left out.

## Narrowing

Adding is always allowed: a new type, relation, end, role or example, another description, a pattern that goes away. Taking away, or a new or changed pattern or case, works only if no stored data would newly break. Otherwise it fails with `invalid_state`, changes nothing, and lists the first 100 cases in `details.violations`, with the `total`. What `check` already listed does not stop it. A package change never rewrites stored data.
