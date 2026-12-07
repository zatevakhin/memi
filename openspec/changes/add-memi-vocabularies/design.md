# Design: enforced vocabularies, entities as nodes and typed relations

## Context

Today (schema 1):
- `memories.entities_json` holds free strings. `Fields::validate` (`src/model.rs:189-217`) checks
  only "at most 32, each at most 128 characters". `memory_terms` indexes each entity with
  `normalize_term` (`src/text.rs:304-314`), which lowercases and Snowball-stems the whole string,
  so `service:caches` and `service:cache` collide. Filters (`src/ops/read.rs:352-357`) and recall's
  structured signal (`src/retrieval.rs:431-441`) use that index with exact equality.
- `links(from_id, to_id, relation, created_at)` joins memory public IDs only. `validate_relation`
  (`src/ops/changes.rs:487-505`) accepts any snake_case token; `link add` refuses `supersedes` and
  `derived_from`; import does not. Links show only in `get`.
- `SCHEMA = 1` (`src/store.rs:12`). `Store::open` creates the schema at `user_version` 0 and refuses
  newer stores; there is no migration step yet. Import requires export `version` 1 and
  `schema == SCHEMA` (`src/ops/transfer/import.rs:46-58`).
- There is no per-scope configuration. The `meta` table holds runtime state only.

The owner wants one name format that is enforced, a relation set that grows on purpose, and things
with relations between them, without memi learning any domain concept in code.

The design borrows from a typed graph database we studied:
- typed nodes and edges, with the allowed source and target types on the edge type;
- a `type:key` node identity checked by a per-type pattern;
- `since`, `until` and an enum qualifier (`role`) as edge properties;
- an idempotent "ensure entity" (here: creation on write);
- additive evolution, where a tightening is refused unless existing data complies;
- evidence, supersession and contradiction as first-class relations.

It avoids that database's schema language, query language, per-type property schemas, cardinality,
inference, and one edge type per source-target pair (`NoteAboutPerson`, `NoteAboutProject`, ...):
one relation lists all its allowed ends instead.

## Goals and non-goals

Goals: enforcement on every write path; growth only by explicit, versioned admin operations;
memory, memory-to-thing and thing-to-thing relations; compact reads for agents and the UI; no change
to what a session may learn about scopes it is not allowed. Non-goals are in the proposal.

## V0. Fixes from real use

Six defects, each reproduced on the live store, are fixed first, with no schema change. They
touch the same reads and writes that V1 to V5 extend, so the later milestones build on the fixed
behaviour.

1. **`list` keeps only the last scope.** `ListRequest` (`src/ops/read.rs:284`) has
   `scope: Option<String>`, so the CLI's repeated `--scope` overwrites. It takes `scopes: [string]`
   like recall, through the same `ScopeSelection`. No alias for `scope`: the field is refused with
   `invalid_argument` naming `scopes` (owner: no compatibility layers).
2. **`supersede` drops fields.** Supersede builds the replacement only from the call's `Fields`
   (`src/ops/changes.rs`, `kind` falls back to `note`). It now starts from the old memory: kind,
   importance, topics, entities, source, connections, metadata and pinned that the call does not set
   are copied. `expires_at` is not copied: an expiry belongs to the old text, and a correction that
   should expire says so. The summary is derived from the new text unless given. Inherited values
   are not set by the call, so enforcement (D8, decision 4) does not check them, like any stored
   value a write does not set. So superseding an insight without a kind yields an insight; only an
   explicit `kind: insight` is refused, and the replacement reaches the old insight's
   `derived_from` sources through its `supersedes` link (DEV-7).
3. **A read without a scope returns nothing silently.** `list`, `recall` and `context` results gain
   `searched_scopes` (sorted names after defaults, patterns and the policy) and `warnings`. When no
   scope was named and none of the searched scopes holds a live memory, a `default_scopes_empty`
   warning names them; the read still succeeds. The shared text rendering (`src/render.rs`, used by
   `--text`, MCP text blocks and prompts) ends with `searched: <names joined by ", ">` and one
   `warning: <code>: <message>` line per warning, after the memory rows, so the row format of
   memory-cli and memory-mcp is kept and both requirements are MODIFIED only for those lines.
4. **Recall scores do not separate relevant from unrelated hits.** `relevance` is
   `signals.rrf() / best_rrf` (`src/retrieval.rs:463-469`): the best candidate always gets 1.0, so
   the top score is about 0.70 plus importance, activation and pinning whatever the query, and a
   topic or entity overlap alone reaches it. Minimal change: divide by the most the signals that ran
   can reach (`(1 + 1 + 0.5) / 61` in hybrid mode, without the semantic term in keyword mode), and
   scale the semantic term by the hit's cosine similarity (at least 0). Weights and RRF constants
   stay. Each result gains `parts` (keyword, semantic, structured, importance, activation, pinned),
   summing to `score`, without `--explain`; in semantic mode `score` stays the similarity.
   Ordering within one query changes only where it should: a low-similarity semantic hit loses to
   a keyword hit, and since relevance no longer reaches 1.0 for every query, importance, activation
   and pinning weigh relatively more between weak matches. The existing ranking tests must still
   pass. This removes one cause of "the top hit changes with `--limit`" (the best candidate, and so
   the relevance scale, depended on the candidate pool) but not the other: the pool ceiling is
   `max(4 * limit, 40)`, so a larger limit can add a deeper rank of a second signal to a candidate.
   A ceiling independent of `limit` is a follow-up, not part of V0.
5. **Keyword mode ranks literal text poorly.** `porter unicode61` splits on every non-alphanumeric
   character, so `--version` is the token `version`, `0.1.0` is `0`, `1`, `0`, and `#`, `!`, `@`
   and `/` split keys like `webapp#1286`; bm25 then favours memories repeating `version`. Changing
   `tokenchars` would need an FTS rebuild and break stemming of ordinary words, so the fix is a
   literal-token count: whitespace-separated query tokens, stripped of surrounding punctuation as
   in the query reading of memory-graph, that hold a letter or digit and an inner `.`, `#`, `!`,
   `@`, `/` or `:`, or a leading `-`, are matched as ASCII-case-folded substrings of the summary and
   text of the keyword candidates, which are ordered by that count, then bm25. The FTS query still
   ORs the split parts, so a memory holding the literal is a candidate; only the order of the
   candidates changes. No FTS rebuild, so nothing moves into V1's migration.
6. **Scopes holding only superseded records show.** `scopes` lists only scopes with a live memory;
   `all` (`--all`, MCP input `all`) adds scopes whose memories are all superseded, invalidated,
   expired or inactive, never forgotten-only ones. This replaces the forgotten-only rule of
   memory-records. The UI picker's folded "without live memories" row reads `scopes` with `all`.
   `stats` keeps its per-scope rows: they count states, so a superseded-only row carries data, and
   the Overview scope table, built from `stats`, keeps folding them as the picker does. MCP
   `resources/list` and `memi://scopes` call `scopes` without `all` (`src/mcp/workflows.rs`), so
   they list context resources only for scopes with a live memory. The skill's sentence on
   `memory_scopes` and `docs/records.md` follow.

The coverage items are specified where their machinery lives: recall recognising entity keys and
aliases in the query (memory-graph "Recall recognises entities in the query") and alias-aware
entity filters need the entity and alias tables, so they are in V2 (task 7.1, 7.2); work history
with roles and validity is a relation write, so it is in V3 (task 10.1). The query reading strips
surrounding punctuation and resolves whole tokens, so the tokenizer's split of `#` does not matter.

V0 also documents `memi exec --in` (one CLI command per line, shell-quoted, without `memi`; blank
lines and `#` comments skipped; NDJSON results) and that `update --entity` and `--topic` replace
the whole list.

## D1. Data model

```mermaid
erDiagram
  vocabularies ||--o{ vocab_types : defines
  vocabularies ||--o{ vocab_relations : defines
  vocabularies ||--o{ vocab_bindings : "bound to"
  vocabularies ||--o{ vocab_changes : "history"
  entities ||--o{ entity_aliases : has
  memories ||--o{ memory_entities : mentions
  entities ||--o{ memory_entities : "mentioned by"
  relations }o--|| scopes : "lives in"
```

New tables (schema 2):

| Table | Columns | Notes |
|---|---|---|
| `vocabularies` | `name` PK, `description`, `version`, `created_at`, `updated_at` | `core` is not stored (D6) |
| `vocab_types` | `name` PK, `vocabulary`, `pattern` (nullable), `case_rule` (`lower`\|`exact`), `description`, `examples_json`, `added_in` | type names unique store-wide |
| `vocab_relations` | `name` PK, `vocabulary`, `from_json`, `to_json`, `roles_json`, `inverse`, `description`, `added_in` | relation names unique store-wide |
| `vocab_bindings` | `vocabulary`, `pattern`, `created_at`; PK both | patterns use `validate_scope_pattern` |
| `vocab_changes` | `vocabulary`, `seq`, `version`, `action`, `detail_json`, `at` | the version history |
| `entities` | `id` PK, `public_id` UNIQUE (UUIDv7), `type`, `key`, `name`, `description`, `metadata_json`, `curated`, `created_at`, `updated_at`; UNIQUE(`type`,`key`) | global identity (D13) |
| `entity_aliases` | `entity_id`, `type`, `alias`; UNIQUE(`type`,`alias`) | an alias never equals a canonical key of its type |
| `memory_entities` | `memory_id`, `entity_id`; PK both; index on `entity_id` | derived index of resolved entity strings |
| `relations` | `id` PK, `from_kind`, `from_id`, `to_kind`, `to_id`, `relation`, `role` (default `''`), `scope_id`, `since`, `until`, `evidence_id`, `created_at`; UNIQUE(`from_kind`,`from_id`,`to_kind`,`to_id`,`relation`,`role`,`scope_id`) | replaces `links` (D2) |

Ends are public IDs (memory UUIDs, entity UUIDs) without foreign keys, as `links` has today, so that
an insight's `derived_from` stays readable after a source is purged.

**`Memory.entities` stays `[string]`** (settled in review), holding canonical `type:key` strings. Storing
entity IDs instead would change the Memory object, the version snapshots, the export, the import
and every client that reads `entities`, and would make history snapshots unreadable once an entity
is removed. Canonical strings keep the response shape, keep the FTS index meaningful, and the node
is found through `memory_entities`.

## D2. Links become relations

Options:
- **A. Keep `links` for memory-to-memory and add a table for relations touching things.** Two read
  paths, two rule sets, and a relation like `depends_on` would live in two places.
- **B. One `relations` table (settled in review).** Memory-to-memory links are relations with
  `from_kind = to_kind = 'memory'`. Every read, check and purge rule is written once.

With B, the migration copies each `links` row into `relations` with `role` `''`, `created_at`
kept, and `scope_id` the scope of the `from` memory, else of the `to` memory. A row whose ends are
both unknown is unreachable today (no read starts from it); it is dropped and counted in the
migration log. Then `links` is dropped. `get` keeps returning memory-to-memory relations as
`links.outgoing`/`links.incoming` with the same fields, plus `role`, `since`, `until` and
`evidence` when set; relations to things are returned in a new `relations` field (D14). The
graph-view UI keeps reading `links` unchanged.

## D3. A relation's scope

Every relation has a scope, used for the vocabulary check (D8) and for the policy (D15):
- the scope of its `from` memory, if `from` is a memory;
- else the scope of its `to` memory, if `to` is a memory;
- else the request's `scope`, defaulting like any write (`--scope`, `MEMI_SCOPE`, ...), literal.

A thing-to-thing relation in a scope with no memories creates the scope row lazily, like a first
write; `scopes` still lists only scopes holding a memory that is not forgotten.

## D4. Canonical keys and case rules

An entity string is `<type>:<key>`, split at the first `:`. Rules applied to every entity string:
- the type part is lowercased, then must name a type in effect for the scope (D7);
- the key is non-empty, has no control characters and no leading or trailing whitespace, and the
  whole string stays within the existing 128-character limit;
- the type's case rule: `lower` lowercases the key (Unicode `to_lowercase`), `exact` keeps it;
- if the type has a pattern, the cased key must match it. Patterns are anchored (`^...$` is
  required when defined), at most 256 characters, compiled with the `regex` crate (linear time, no
  backtracking) and a size limit;
- if the cased key is an alias of the type (D13), the canonical key of its entity replaces it.

The result is the canonical string stored in `entities` and returned. No stemming: the stemmer stays
for topics and FTS only. `memory_terms` entity rows store the lowercased value (not stemmed), so a
filter on a legacy string still folds case (D14). A write that names two strings with one canonical
form (`person:Alex`, `person:alex`) stores that form once (DEV-16).

Case normalization and alias replacement are applied silently, because they never change what the
string names. Anything else (removing spaces, guessing a type) is only suggested (D5).

## D5. Resolution on write and the closest valid form

```mermaid
flowchart LR
  A[entity string] --> B{has type:}
  B -- no --> X1[entity_untyped]
  B -- yes --> C{type in effect for scope}
  C -- no --> X2[entity_type_unknown]
  C -- yes --> D[apply case rule]
  D --> E{alias of type}
  E -- yes --> OK[canonical key]
  E -- no --> F{matches pattern}
  F -- yes --> OK
  F -- no --> X3[entity_key_invalid]
  OK --> G[ensure entity, index memory_entities]
```

A violation fails the whole write with `invalid_argument`. The message names the first violation,
its rule, its type or relation and vocabulary, and the closest valid form when there is one:

```text
entity `mr:WebApp !61` breaks `entity_key_invalid` of type `mr` (vocabulary `software`):
closest valid form `mr:webapp!61`
```

`details.violations` lists every violation as `{field, index, value, rule, type|relation,
vocabulary, pattern, suggestion}`; `recovery` holds `{"suggestions": {"<value>": "<form>"},
"vocabulary": "memi vocab show --scope <scope>"}`. Values echoed are the caller's own input.

The closest valid form is computed deterministically, and only from data the session may see:
1. untyped `x`: the visible entities whose canonical key or alias equals `x` ignoring case; one
   match is suggested, several are listed;
2. unknown type: the types in effect within edit distance 2 (`merge_request` gives none,
   `mrs:x` gives `mr:x` if `x` passes);
3. invalid key: the key with the case rule applied and all whitespace removed, if it then matches
   the pattern or an alias (`mr:WebApp !61` gives `mr:webapp!61`);
4. otherwise no suggestion; `details` carries the type's pattern and examples.

Rule codes: `entity_untyped`, `entity_type_unknown`, `entity_key_invalid`, `relation_unknown`,
`relation_end_not_allowed`, `relation_role_not_allowed`, `relation_reserved`,
`relation_validity_invalid` (bad timestamp or `since` after `until`), `relation_evidence_invalid`.

## D6. Vocabularies and the built-in core

A vocabulary definition is the JSON that `memi vocab apply` takes and `memi vocab show --name`
returns:

```json
{"name": "software", "description": "Software work",
 "types": [{"name": "mr", "pattern": "^[a-z0-9][a-z0-9._-]*![0-9]+$", "case": "lower",
            "description": "Merge request <repo>!<n>", "examples": ["webapp!61"]}],
 "relations": [{"name": "stacked_on", "from": ["pr", "mr", "branch"], "to": ["pr", "mr", "branch"],
                "description": "Source is stacked on target", "inverse": "stacked_under"}]}
```

- Names: vocabulary and type names `^[a-z][a-z0-9_]{0,31}$`; relation and role names follow
  `validate_relation`. Descriptions are required, at most 500 characters. At most 5 examples per
  type; each must pass the type's rules.
- Ends: each of `from` and `to` is a non-empty list of `memory`, `entity` (any type) or type names.
  A named type must exist in `core` or a stored vocabulary when the relation is defined.
- `roles`: optional closed list; when empty, a relation write may not carry a role (D12).
- `inverse`: optional display label for the incoming direction, used by text renderings and the UI.
- Type and relation names are unique across the store, including `core`. A union of vocabularies
  therefore never has two definitions of one name, and no precedence rule is needed. Reserved
  relation names: `supersedes`, `derived_from`, `mentions`, `near_duplicate`.

**Core is in code.** It applies to every scope, cannot be changed, bound or unbound, and is not
stored or exported. A later change to core is a memi change with its own migration check. Core
holds generic, domain-free types and relations:

| Type | Pattern | Case |
|---|---|---|
| person | `^[a-z0-9][a-z0-9._-]*$` | lower |
| org | `^[a-z0-9][a-z0-9._-]*$` | lower |
| place | `^[a-z0-9][a-z0-9._/-]*$` (allows `de/berlin`) | lower |
| host | `^[a-z0-9][a-z0-9._-]*$` | lower |
| device | `^[a-z0-9][a-z0-9._-]*$` | lower |
| project | `^[a-z0-9][a-z0-9._-]*$` | lower |
| event | `^[0-9]{4}-[0-9]{2}-[0-9]{2}(-[a-z0-9][a-z0-9._-]*)?$` (date, optional slug) | lower |

The workspace lint's rule for person (`^[a-z][a-z0-9._-]*$`) is narrower than core's. Core is
generic, and no vocabulary can redefine or narrow a type it does not own (names are unique, D6), so
core keeps the wider slug: every key the lint accepts also passes core. `place`, `project` and
`event` are not in the workspace format; their patterns are the generic slug, a slug with `/` for
nested places (`de/berlin`), and a date with an optional slug so that events have stable keys
(`2026-12-06-memi-rollout`). Decided (owner), decision 6.

| Relation | From | To | Notes |
|---|---|---|---|
| about | memory | entity | the memory is about the thing (stronger than a mention) |
| part_of | entity | entity | |
| related | memory, entity | memory, entity | |
| contradicts | memory | memory | |
| elaborates | memory | memory | |
| depends_on | memory, entity | memory, entity | covers "blocked by", "waits for" |
| owned_by | entity | person, org | |
| member_of | entity | org, project | |
| happened_at | memory, event | place | |
| located_at | entity | place, host | |
| supersedes | memory | memory | reserved: written by supersede and import only |
| derived_from | memory | memory | reserved: written by consolidate and import only |

Core relations use the `entity` wildcard where a user vocabulary may need other types, because a
vocabulary cannot add ends to a relation it does not own.

## D7. Bindings

`memi vocab bind <vocabulary> <pattern>` binds a vocabulary to a scope pattern (`*`, `prefix*`,
or an exact scope), validated with `validate_scope_pattern` and matched with `scope_matches`
(`src/model.rs:30-44`). The rules in effect for scope `s` are core plus every vocabulary with a
binding whose pattern matches `s`. A binding needs no scope row: it is matched against the scope
named by each write. Because names are unique (D6), the union is a plain set union.

Example: `software` on `project:*` and `work:acme*`, an infrastructure vocabulary on `fleet*`,
`workspace` on `project:*`. A write to `global` may use core only.

Binding only adds rules, so it is always allowed; unbinding is a narrowing (D10).

## D8. Enforcement matrix

Writes validate what they set. Stored values that a write does not set are not re-checked, so an
old memory whose entities predate the rules can still be pinned, invalidated or linked.

| Path | Code | Checked | On violation |
|---|---|---|---|
| remember | `prepare_memory` `src/ops/records.rs` | `entities` | `invalid_argument`, nothing stored |
| exact-duplicate fold | same | canonical entities are compared for `differences` | as remember |
| update | `src/ops/changes.rs` | `entities` when given (full replace) | `invalid_argument`, unchanged |
| supersede | `changes.rs` | `entities` when given; inherited ones are not set by the call (V0) | `invalid_argument`, nothing changed |
| consolidate | `records.rs` | the insight's `entities` | `invalid_argument`, nothing written |
| link add | `changes.rs` | relation, ends, role, `since`/`until`, evidence | `invalid_argument` |
| link remove | `changes.rs` | nothing: removal never needs a vocabulary | |
| import | `src/ops/transfer/import.rs` | each memory's entities, each relation record | record refused, listed in `rejected`; rest imported; exit 3 |
| sources sync | `src/ops/sources.rs` | frontmatter `entities` | file skipped with an error diagnostic; its memory unchanged; exit 3 |
| exec | `src/cli.rs` | through the paths above | as above |
| forced change of a managed memory | as update | as update | as update |
| invalidate, restore, forget, used, pin-only update | | nothing | |

Validation runs before the idempotency and duplicate lookups, as input validation does today.
Every writer of `entities_json` already calls `write_index` (`src/store/records.rs:150-164`); that
function also rewrites the memory's `memory_entities` rows and removes entities left unreferenced
(D13), so no path can skip the index.

Import refuses per record rather than per file because a file is applied in batches of 1000 and
the result already counts per record. A memory with a refused entity is refused whole (its
versions and vectors too); a relation whose end was refused is refused with rule `end_rejected`.
A refused record can be fixed in the file and imported again. Decided (owner), decision 5: import
has no other mode (no "store as-is"), and it reads only the current export format (D18).

## D9. Check, and enforce-only

`memi vocab check [--scope <pattern>] [--name <vocabulary>]` (Agent tool `memory_vocab`, action
`check`) lists:
- each stored entity string of a memory that is not forgotten and does not resolve under the rules
  in effect for its scope, or that resolves but is not stored in canonical form (rule
  `entity_not_canonical`, e.g. `mr:WebApp!61` stored before migration);
- each relation whose name, ends or role break the rules of its scope.

Each item has the memory or relation ends, the scope, the value, the rule and the closest valid
form. The result has `total`, counts per rule, and at most `limit` items (default 100, at most
1000). With `--name V`, check evaluates as if `V` were also bound to every scope selected by
`--scope`: the way to try a binding before making it. Only allowed scopes are read.

**Enforce-only, no warn phase (decided by the owner).** Binding only widens, so it never creates errors.
Enforcement starts at the migration for every scope at once (core is in effect everywhere), and old
data is never rejected because writes validate only what they set. A warn phase would protect only
against agents' new writes failing between the server upgrade and the owner applying vocabularies.
That window is closed by the rollout order (D21): try everything on a copy, then upgrade and apply
the vocabulary files in one script. The failure an agent sees in that window is an
`invalid_argument` naming the rule and `memi vocab show`, which it can act on. Decided (owner),
decision 4: old data is never rejected, only listed by `check`.

## D10. Versioning and narrowing

A vocabulary has an integer `version`, 1 at creation, incremented by every change of its definition
(apply with a difference, add-type, add-relation). Bindings are recorded in `vocab_changes` without
changing the version. `vocab_changes` keeps each change with its action and detail, and
`memi vocab show --name V` returns `version` and `updated_at`.

Additive changes always apply: a new type, a new relation, a new end, a new role, a new example, a
changed description or inverse label, a pattern removed (pattern becomes "any key").

Narrowing changes apply only if no stored data would break: removing a type, relation, end or role,
adding or changing a pattern, changing a case rule, and unbinding. The operation runs the check for
the narrowed rule over every scope it affects, in the same transaction; if any item breaks, it
fails with `invalid_state`, writes nothing, and returns the first 100 items in
`details.violations` and the total. Existing data is never rewritten. The check runs over the
whole store with the rules before and after the change; an item breaks when it is listed after
and was not listed before with the same rule, so data `check` already lists blocks only a change
that makes it break another rule (DEV-12). Removing a type that another vocabulary's relation names
as an end fails with `invalid_argument` (D6: a named end must exist).

`memi vocab apply` is declarative: the stored definition becomes the file's, so a type missing from
the file is a removal. Applying an identical definition is a no-op (`changed` false, same version).
`add-type` and `add-relation` with an identical existing definition are no-ops; with a different
one they fail with `conflict`.

Vocabulary and entity changes act on the whole store, and a narrowing check may need to report data
in any scope. They therefore need a session whose policy is not restricted (the existing
`ScopePolicy::restricted`); otherwise they fail with `permission_denied` and disclose nothing. This
adds no permission concept: it is the existing scope invariant applied to store-wide data (settled
in review).

## D11. Where the seed vocabularies live

memi stays generic: its code has only `core`. Decided (owner), decision 6:
- `docs/vocabularies/software.json`: the software vocabulary below, as a documented example. A docs
  test applies it to a test server, so the example cannot rot.
- The workspace vocabulary (assignment, decision and the decision relations) lives in the owner's
  workspace, applied with `memi vocab apply --in <file>`; memi's repository does not hold it.

Software seed (data):

| Type | Pattern | Case |
|---|---|---|
| repo, agent, service, skill, profile | `^[a-z0-9][a-z0-9._-]*$` | lower |
| pr, issue | `^[a-z0-9][a-z0-9._-]*#[0-9]+$` | lower |
| mr | `^[a-z0-9][a-z0-9._-]*![0-9]+$` | lower |
| branch, path, code, env, spec, endpoint | none | exact |
| commit | `^([a-z0-9._-]+@)?[0-9a-f]{7,40}$` | lower |
| release | `^[a-z0-9][a-z0-9._-]*@[0-9][0-9a-z.+-]*$` | lower |
| session (an agent session ID) | `^01[0-9a-f]{6}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$` | lower |
| model | `^[a-z0-9._-]+/.+$` (lowercase provider; id kept as written) | exact |
| ci | `^[a-z0-9._/-]*[0-9]+$` | lower |

| Relation | From | To | Roles |
|---|---|---|---|
| worked_on | session, agent, person | entity, memory | operator, worker, reviewer |
| dispatched | session, agent, person | session, agent | |
| delegated_to | session, agent, person | session, agent, person | |
| stacked_on | pr, mr, branch | pr, mr, branch | |
| reverts | commit, pr, mr | commit, pr, mr | |
| merged_as | pr, mr | commit | |
| fixes | commit, pr, mr | issue, memory | |
| closes | commit, pr, mr | issue | |
| caused_by | memory, issue | memory, entity | |
| explains | memory | memory, entity | |
| pins | entity | release, commit, model | |
| runs_on | service, agent, model, env | host, device | |

The owner's list also had `reviewed`; with roles it is `worked_on` with role `reviewer`, so the
separate `reviewed` relation is removed (decided by the owner, decision 3). Observed relation
words map as: "fixes" to `fixes`;
"dispatched", "worker", "delegate" to `dispatched`, `delegated_to` or `worked_on` with a role;
"owner session", "operator" to `worked_on` role `operator`; "because", "root cause" to
`caused_by`; "blocked", "waits for" to `depends_on`; "reverted" to `reverts`; "stacked on" to
`stacked_on`; "supersedes" between memories to `supersedes`, between decisions to `overrides`;
"decided in" to `about` from the memory to the `decision:` entity.

Workspace seed (owner's data, kept in the owner's workspace): types `assignment`
(`^[a-z0-9][a-z0-9._-]*$`, lower) and `decision` (`^[0-9]{4}$`); relations from `decision` to
`decision`, relations only (they do not change the target's state), with these definitions,
adopted by the owner (decision 7):
- `amends`: changes part of the target; the rest of the target stays in force.
- `narrows`: limits where or when the target applies; inside that limit it stays in force.
- `extends`: adds rules or reach to the target without changing what it says.
- `overrides`: replaces the target in its area from now on; the target remains on record but no
  longer applies there.
- `ends`: ends the target without a replacement.

## D12. Relations

- **Ends.** `link add <from> <to> --relation R`: an end is a memory ID (UUID), a visible entity's
  ID (DEV-19; an unknown or invisible UUID is `not_found`) or an entity string, resolved by D4 in
  the relation's scope (an entity end may be created by the write, like a memory
  entity). The ends' kinds and types must be listed in R's `from` and `to`.
- **Validity.** Optional `since` and `until`, each an RFC 3339 timestamp or a `YYYY-MM-DD` date,
  stored as given; `since` must not be after `until`. Reads return them; no read filters by them
  (follow-up).
- **Evidence.** Optional `evidence`: the ID of a memory that is not forgotten, in an allowed scope.
- **Role (decided by the owner over separate relation names, decision 3).** Optional `role`, one
  of R's declared roles; `worked_on` lists `operator`, `worker` and `reviewer`.
  Separate names (`operated`, `worked_as_worker`, `reviewed`) multiply relations, which is the
  sprawl the owner fears, and make "everything a session worked on" a union of names. A closed role
  list per relation keeps one relation, is checked like a name, and is cheap: one column in the
  identity.
- **Identity.** `(from, to, relation, role, scope)`. A relation with a memory end always has that
  memory's scope (D3), so the scope only distinguishes relations between two things; it keeps a
  write's result independent of relations in scopes the session may not read (D15, DEV-19). Adding an existing relation with the same validity
  and evidence is a no-op (`changed` false); with different values it fails with `conflict`,
  `details` holding the stored values. To change one, remove and add. Several periods of one
  relation are a non-goal.
- **Reserved.** `supersedes` and `derived_from` are core relations that only supersede, consolidate
  and import write. `mentions` (a memory's entities) and `near_duplicate` are derived edges shown by
  reads; no vocabulary may define those four names. Near-duplicates stay in their own table: they
  are computed, symmetric and carry a similarity.
- **Removal** (`link remove`) takes the same ends, relation, role and scope, and needs no
  vocabulary, so a legacy relation can always be removed; `since`, `until` and `evidence` are
  refused there (DEV-19).

## D13. Entities: global identity, curated attributes

Options:
- **A. Scoped entities** (one row per scope and key). The same person in `home` and `work` is two
  nodes, and the graph cannot connect scopes, which is the point of a global memory.
- **B. Global entities whose name and aliases any agent may set.** An alias changes how every
  agent's writes resolve, in every scope, so one agent's mistake silently re-points other agents'
  entities: the same sprawl the vocabularies prevent for types.
- **C. Global identity; name, aliases, description and metadata set only by the admin toolset
  (decided by the owner).** Agents create entities by writing keys; only an admin sets names and
  aliases (and descriptions and metadata).

This is not visibility work. The only policy rule is the existing one: an uncurated entity is
derived from memory content, so reads show it only through memories and relations the session may
see.

With C:
- One row per canonical `type:key` in the store, with a public UUIDv7 `id`.
- A write creates the entity when it first resolves a new key (no extra call). That entity is
  **uncurated**: no name, description, metadata or aliases. It exists only while a memory (in any
  state) or a relation references it; the write that removes its last reference deletes it.
- `memi entity add|set|alias|unalias|remove` (Admin tool `memory_entity`) curate an entity:
  display name, description, metadata (a JSON object of at most 16 KiB) and aliases. A curated
  entity is store-level data, like a vocabulary, and stays until `entity remove`, which clears its
  curated attributes and aliases (and deletes it if unreferenced). `entity add` validates the key
  against its type in any vocabulary.
- Aliases are keys of the same type, cased by its rule, not checked against its pattern (that is
  their purpose: a short session ID). An alias may not equal a canonical key or another alias of
  its type. Adding or removing an alias re-resolves the stored strings equal to it, which updates
  `memory_entities` only: memories are not rewritten and get no new version.
- Names, aliases and descriptions are never derived from memory text.
- **Visibility.** An entity is visible to a session when it is curated, or a memory that is not
  forgotten in an allowed scope mentions it, or a relation visible to the session (D15) has it as
  an end. An invisible entity behaves exactly like one that does not exist (`not_found` from
  `entity show` and `graph`), and a write that names it creates nothing new but returns the same
  result either way. Suggestions (D5) search visible entities only.

Decided (owner), decision 2.

## D14. Reads

**Vocabulary read (Agent).** `memi vocab show [--scope S]` (literal scope, default the default
scope) returns the rules in effect for S: `{scope, vocabularies: [{name, version, bindings}],
types: [...], relations: [...]}`, core included, each item naming its vocabulary.
`memi vocab show --name V` returns V's definition (the `apply` format) with `version`,
`updated_at` and `bindings`. `memi vocab list` lists vocabularies with version, description,
bindings and counts. Agents read it through the tool `memory_vocab`; there is no separate MCP
resource, because a resource would duplicate the tool (settled in review). The skill tells agents
to call `memory_vocab` before writing entities or relations in a scope they have not used. The
server instructions are not changed: every violation error already points at `memi vocab show`.

**Entity reads (Admin, like `embeddings status`).** The `entity` group is one Admin tool,
`memory_entity`, holding its reads and its changes, as `memory_embeddings` holds `status` and
`reindex`. Agents do not need a search: a key follows from its type's pattern and case rule,
aliases resolve on write, errors suggest visible entities, and `memory_graph` returns a node's
name, aliases, description and counts. `memi entity list [--type T] [--match TEXT] [--scope PATTERN] [--limit N]
[--cursor C]`: visible entities, `--match` a case-insensitive substring of the key, an alias or the
name; each with `id`, `key`, `type`, `name`, `aliases`, `memories` (count of memories that are not
forgotten in allowed scopes, or in `--scope`) and `relations` (visible relations). Ordered by key.
`memi entity show <key|alias|id>`: the entity with description, metadata, the counts and its type's
definition.

**Neighbour summary.** Each `recall` result and `list` item gains:

```json
"neighbours": {"total": 4,
  "counts": {"out": {"about": 1, "supersedes": 1}, "in": {"derived_from": 2}},
  "first": [{"relation": "about", "direction": "out", "role": null,
             "node": {"kind": "entity", "id": "0193...", "key": "person:alex", "name": "Alex"}},
            {"relation": "supersedes", "direction": "out",
             "node": {"kind": "memory", "id": "0193...", "scope": "s", "memory_kind": "fact",
                      "state": "superseded", "summary": "..."}}]}
```

It counts visible relations, both directions, excluding forgotten memory ends; not mentions (they
are in `entities`) and not near-duplicates. `first` holds at most five, outgoing before incoming,
then by relation name, then newest. It is always present (`{"total":0,"counts":{"out":{},"in":{}},
"first":[]}`) so the shape is stable. Cost per page (at most 100 memories): one query per
direction reads the page's relations (counts and the first five are computed from those rows),
then the distinct neighbour memories and entities are looked up in batches of 500 IDs each, so
`2 + ceil(M/500) + ceil(T/500)` queries for M neighbour memories and T neighbour things: at most 4
while a page has fewer than 500 of each, a few more when a hub on the page has thousands of
neighbours (DEV-28). `list` items become a flattened `ListItem {memory, neighbours}`, so `Memory`, the
export and import types do not change and the text renderer keeps reading the memory fields. The
text rows of recall and list are unchanged (the `memory-mcp` row format stays pinned); text-only
clients use `memory_graph` or `get`.

**Graph read (Agent).** `memi graph <node> [--depth 1..3] [--relation R]... [--scope PATTERN]...
[--include-forgotten]`, protocol method `graph`, tool `memory_graph` (request fields `node`,
`depth`, `relations`, `scopes`, `include_forgotten`: repeatable options are plural, as `list`'s
`scopes`, DEV-18):
- `node`: a memory ID, an entity ID, a canonical key or an alias; an entity start node also carries
  `aliases`, `description`, `metadata` and the `memories` and `relations` counts of `entity show`;
- breadth-first from the node, at most 100 nodes (a constant, like the UI's 40), `truncated` true
  when more were reachable; within a hop, typed relations come before `mentions` and
  `near_duplicate` edges, then newest first;
- edges: relations, `mentions` (memory to entity) and `near_duplicate` (with `similarity`);
  `--relation` keeps only the named relations (derived names included);
- `--scope` patterns restrict memory nodes and relation scopes; the default is every allowed scope.
  Forgotten memories only with `--include-forgotten`;
- result `{nodes, edges, truncated}`, nodes shaped as in `first` above, edges `{from, to, relation,
  role, since, until, evidence, similarity, scope}` with unset fields omitted (`scope` on typed
  relations, part of their identity, D12); ties within a hop are broken by the edge, so the cap is
  deterministic;
- records no usage.

**`get`.** `MemoryWithLinks` gains `relations: {outgoing, incoming}` for relations with a thing at
the other end, each with the entity's `id`, `key` and `name`; like `near_duplicates`, it is
omitted when empty (DEV-18). The text rendering adds one line per
relation (relation, role, direction, other end as ID or key, `since`, `until`, `evidence`).

**Entity filters.** `--entity v` (recall and list): if `v` resolves (D4, using every type in the
store, since reads are not bound to a scope) to an entity, it matches memories whose stored entity
strings equal its canonical key or an alias, by the type's case rule; otherwise it matches stored
strings equal to `v` ignoring case. No stemming. Several values stay any-of. Recall's structured
signal and `matched_by` compare lowercased query keywords with the lowercased entity rows, also
without stemming (`src/retrieval.rs:371`, `:486` use `normalize_term` for both fields today).

**`entity_type` filter (chosen over a `type:` prefix syntax).** `--entity-type T` (any-of)
matches memories mentioning a resolved entity of type T. A prefix syntax (`pr:` or `pr:*`) would
be ambiguous for `exact` types whose keys may contain `*` or end with `:` (settled in review).

## D15. The scope policy on everything derived from memories

The guarantee kept: a read never discloses anything about a scope the session may not read, and a
pattern's result is the same whether or not disallowed scopes match (archived DEV-10/11).

| Derived data | Rule |
|---|---|
| relation visibility | the relation's scope is allowed and every memory end that still exists is in an allowed scope (a purged `derived_from` source stays shown, as today) |
| evidence | returned only when the evidence memory's scope is allowed; otherwise omitted |
| entity visibility | D13: curated, or mentioned in an allowed scope, or an end of a visible relation |
| neighbour counts, `first` | visible relations only |
| `graph` | visible nodes and edges only; an invisible start node is `not_found` |
| entity `memories`/`relations` counts | allowed scopes only (intersected with `--scope`) |
| `vocab check` | allowed scopes only |
| suggestions in errors | visible entities only |
| vocabularies, bindings, curated attributes | store-level admin data, readable by every session; a restricted session sees only the bindings that can match an allowed scope, and `vocab show --scope` of a disallowed scope fails with `permission_denied` (DEV-13) |
| admin changes | need an unrestricted policy (D10) |

Bindings reveal patterns, not scopes: a binding to `home:*` says nothing about which scopes exist.
A binding names a scope or prefix, though, so a restricted session sees only bindings that can
match one of its allowed scopes (memory-records: "Listings SHALL omit disallowed scopes").
Tests repeat the DEV-10 style: run each read with and without data in a disallowed scope and expect
identical results.

## D16. Events

Every change appends events in its transaction; events never carry entity keys, names, aliases,
descriptions, metadata or vocabulary definitions:
- `link.added`/`link.removed` cover every relation: `ids` are the ends' IDs (memory or entity
  UUIDs), scope the relation's scope, `data` `{relation, role}`.
- `vocabulary.changed`: no scope, `data` `{vocabulary, version, action}` (`apply`, `add_type`,
  `add_relation`, `bind`, `unbind`, `import`).
- `entity.changed`: no scope, the entity's ID, `data` `{action}` (`add`, `set`, `alias`, `unalias`,
  `remove`). Creation and deletion of uncurated entities emit no event: they follow memory events
  that already exist, and an event would disclose a key's existence across scopes.
- `memory.created` and the other memory events stay as they are; they still carry no entities.

## D17. Purge

Purging a memory, in its transaction:
- deletes relations with the memory at either end, except incoming `derived_from` (kept dangling as
  today, `src/ops/retention.rs:174-177`);
- clears `evidence` on relations that cite it (settled in review: a dangling evidence ID would point
  at nothing readable);
- deletes its `memory_entities` rows and every uncurated entity left unreferenced, so a key that
  appeared only in purged memories is gone from every read.

Curated names and aliases are admin data, never taken from memory text, so purged text cannot come
back through them. `--vacuum` already rewrites the file.

## D18. Export and import

Export format 2, header `{"format":"memi-export","version":2,"schema":2}`, records in order:
`vocabulary` (definition plus version, all stored vocabularies, never core), `binding`, `scope`,
`entity` (every entity referenced by the exported data, curated or not, with its ID; every curated
entity when no scope is given; DEV-20), then each `memory` followed by its `version` and `vectors`
records, and `relation` records last, after every memory (DEV-21). `relation` records name ends as
`{"memory": "<id>"}` or `{"entity": "<type:key>"}` so files move between stores, and carry `role`,
`since`, `until`, `evidence` (only when the evidence memory is exported too), `created_at` and the
scope. There are no `link` records.

Import accepts only the current format: version 2 with schema 2. Anything else, including a
version 1 export of an older memi, is refused with `invalid_argument` before writing, as today's
check does for unknown versions (`src/ops/transfer/import.rs:46-58`, bumped to 2). Decided (owner),
decision 5: memi is still being developed and nobody relies on old exports, so there is no
compatibility path that exists only to restore old exports or backups. Live data is carried over
by the in-place store migration (D21), not by export and import.

On import: a vocabulary that does not exist is created with its version; an identical one is
skipped; a different one is left unchanged and listed in `vocabularies_differ`. Bindings are added.
An entity record creates a missing curated entity with its aliases (aliases that would conflict are
listed in `rejected`); an existing entity is left unchanged. Memories and relations are then
validated against the store's vocabularies (D8). The result gains `rejected: [{record, id, rule,
value, suggestion}]`; the CLI exits 3 when it is not empty. Rules the write paths have no name for
are named for import (DEV-22). A request carries `rejected_memories`, the memories refused by
earlier batches, so their relations are refused with `end_rejected`, and `last` on the final
batch: entity records keep unreferenced uncurated entities across batches, since their memories may
come later, and the last batch removes those still unreferenced (D13). A restricted session gets
`permission_denied` for a vocabulary that does not exist, and for a binding or curated entity record
(one with a name, description, metadata or aliases) unless that binding or entity exists and is
visible to it, so hidden ones answer as absent ones do (D15).

## D19. MCP surface

| Tool | CLI | Toolset | readOnly | idempotent | destructive |
|---|---|---|---|---|---|
| `memory_vocab` (`show`, `list`, `check`) | `memi vocab show\|list\|check` | agent | yes | yes | no |
| `memory_vocab_admin` (`apply`, `add_type`, `add_relation`, `bind`, `unbind`) | `memi vocab apply\|add-type\|add-relation\|bind\|unbind` | admin | no | yes | no |
| `memory_entity` (`list`, `show`, `add`, `set`, `alias`, `unalias`, `remove`) | `memi entity ...` | admin | no | yes | yes |
| `memory_graph` | `memi graph` | agent | yes | yes | no |

The `vocab` group mixes the agent read the owner asked for with admin changes, and a tool has one
toolset, so it is two tools; the parity rule says so. The `entity` group is one Admin tool, like
`embeddings` (D14). The default profile grows from 17 to 19 Agent tools: the vocabulary read and
the graph read, the two reads the owner asked for (settled in review: fewest tools that meet the
asks).

Test updates: `tests/mcp.rs` counts 17 (lines 145, 187, 214, 238, 256, 270, 720, 1233, 1236) become
19 and `profile_hides_a_tool`'s 16 (line 415) becomes 18; the `tool_description` match
(`src/mcp.rs:604-657`) gains four entries; `tests/protocol.rs` gains parity fixtures for every new
method; the UI allowlist (`src/ui.rs:139-149`) gains `graph` only.

## D20. Web UI

`add-memi-graph-view` is archived: its Graph requirements are in the main memory-ui spec. The
memory-ui delta MODIFIES the main requirements whose rules change and ADDS only what is new:
- MODIFIED "Graph shows two hops within a cap": the memory-centred Graph also draws the centre's
  mentioned entities and its relations to things as thing nodes at hop 1, after the memory hop-1
  nodes and within the 40-node cap; things are not expanded at hop 2, so the three-`get` rule
  holds (`get` now returns `relations`);
- MODIFIED "Graph nodes show kind, state and availability": the main text says every node is a
  square; memory nodes stay squares in kind colours, thing nodes are circles labelled with the
  key or name;
- MODIFIED "Graph edges name their relation": typed relations to things and `mentions` use the
  thin dash-dot style of "any other relation", labelled with their name (dotted stays reserved for
  near-duplicates);
- ADDED "Graph centres on a thing": a thing can be the centre (`#graph/<type:key>`), read with
  one `POST /api/graph` (depth 2, no-touch), whose start node gives the key, name, aliases,
  description and counts shown beside the graph; drawn with the same rings, cap, edge styles and
  legend. It is ADDED rather than a change of "Graph centres on one memory", which stays true for
  memory centres;
- ADDED "Detail lists a memory's things": the detail view lists a memory's things (entities and
  relations to things) as links that open the thing-centred Graph. It is ADDED because "Memory
  detail presents record context" is not contradicted and has no room under the 500-character
  limit. The detail's `Entities` context row moves into this list (DEV-25).

Every MODIFIED block quotes the current main text, changes only what is named above, and keeps
all its scenarios. V6 is not blocked.

## D21. Migration of a user's store

```mermaid
sequenceDiagram
  participant U as User
  participant S as memi serve (new)
  U->>U: sqlite3 .backup of the store into a temporary MEMI_HOME (rehearsal copy)
  U->>S: env -i ... server start on the copy: migrate, apply vocabularies, bind, check
  U->>U: stop the old server
  U->>S: start on the live store
  S->>S: VACUUM INTO memi.db.schema1-<time>.bak
  S->>S: one IMMEDIATE transaction: tables, links to relations, terms, core entities, user_version 2
  U->>S: memi vocab apply ...; memi vocab bind ...; memi vocab check
```

- Fresh stores are created at schema 2.
- A schema 1 store is first copied with `VACUUM INTO` beside the store as
  `memi.db.schema1-<UTC time>.bak` (a consistent copy; the server exits with `store_unavailable`
  if the copy fails, the store untouched). Then one transaction migrates it; any error rolls back,
  the server exits, the store file is unchanged.
- Migration steps: create the new tables; copy links into relations (D2); rewrite `memory_terms`
  entity rows to the lowercased value; resolve entity strings under core only and create those
  entities and `memory_entities` rows (strings needing other vocabularies resolve when those are
  applied and bound: applying, binding and aliasing re-resolve the stored strings, D22); set
  `user_version` 2. The log reports counts: relations moved, dropped, entities created, strings
  left unresolved.
- The entity step is one idempotent backfill keyed on the `meta` row `entities.indexed`: it runs
  in the `1 -> 2` transaction, and once on open for a schema 2 store without the marker (one made
  by a build without entities), in its own transaction. Fresh stores carry the marker (DEV-14).
- Backfill rules: stored strings are never rewritten; case variants of one key resolve to one
  entity; stem collisions disappear because the index no longer stems; strings that do not resolve
  stay as they are and are listed by `check`.
- **One-way door.** An older memi refuses a schema 2 store with `schema_too_new`, and cannot import
  a format 2 export; the new memi cannot import a format 1 export (D18). Rollback is: stop the
  server, put the `.bak` file back, run the old binary; writes made after the migration are lost
  unless re-entered. Decided (owner), decision 1: the migration is approved; it runs automatically
  at server start, after the automatic `VACUUM INTO` backup, rehearsed on a copy first.
- **Rehearsal.** Any user can rehearse before restarting on the new binary; it is documented in
  `docs/vocabularies.md` ("Rehearsal on a copy") and is not specific to one workspace (owner
  decision, DEV-26). It runs the new binary, first on `PATH` (installed while the running server
  keeps the old binary until it restarts, or built to a path). It copies the store with `sqlite3 .backup` (consistent while the server runs,
  read-only on the store) into a `mktemp -d` directory and runs every `memi` command as
  `env -i PATH="$PATH" MEMI_HOME="$rehearsal" memi ...`, so no `MEMI_*` variable of the user's
  shell (`MEMI_DB`, `MEMI_SOCKET`, `MEMI_CONFIG`, ports, token) can point it at the live store,
  socket, configuration or ports, and with no configuration file it opens no TCP listener. The
  user confirms the backup file and the migration counts in `$rehearsal/state/server.log`, applies
  and binds the software vocabulary and their own, and reads `total` and the items of
  `memi vocab check`. It does not go through export and import: the live data moves by migration
  only. Test `store_copy_rehearsal_documented_example` runs the documented block on a synthetic
  schema 1 store with decoy `MEMI_*` variables set and asserts the decoys are untouched.
- `Store::open` gains a versioned step list (`1 -> 2`), so later bumps add a step.

## D22. Performance

- Indexes: the `relations` unique key serves outgoing lookups; `relations_to(to_kind, to_id,
  relation)`; `relations_evidence(evidence_id) WHERE evidence_id IS NOT NULL`;
  `relations_scope(scope_id)`; `memory_entities(entity_id, memory_id)`; `entities(type, key)`
  unique; `entity_aliases(type, alias)` unique; `entities(public_id)` unique.
- The rules in effect per scope are computed once and cached per thread (the writer's included),
  with compiled patterns and aliases. The cache is checked against a stamp of the vocabulary,
  binding and alias tables (and an `aliases.version` counter) on each use, and every vocabulary,
  binding or alias change also clears it inside the writer thread (DEV-15).
- Neighbour summaries: two relation queries per page plus one lookup per 500 distinct neighbour
  memories and one per 500 distinct neighbour things (D14, DEV-28); the count grows only with a
  hub's neighbours, never per memory. Graph: for each node of a hop's frontier, one relation
  query over both directions, one `mentions` query and, for a memory, one near-duplicate query;
  other ends are looked up by ID (memory lookups cached for the read); at most 3 hops, capped at
  100 nodes, so the frontier never exceeds 100 nodes (DEV-31).
- `check` scans the affected scopes' entity terms and relations once. Re-resolution (apply,
  add-type, bind, unbind, alias, unalias, entity remove) re-indexes every stored entity string of
  the store in the change's writer transaction, a superset of the affected scopes: about 0.4 s for
  10 000 memories with three strings each in a debug build (unit test
  `whole_store_reindex_of_10k_memories_is_bounded`), fine at the store's size (DEV-15). A perf
  test in `tests/perf.rs` covers 10 000 memories.

## Research risks and answers

| Risk | Answer |
|---|---|
| One-way schema migration | D21: backup copy, one transaction, owner approval, copy rehearsal first |
| Backfill: non-matching strings, case variants, stem collisions | D21: never rewritten, case variants resolve together, no stemming, leftovers in `check` |
| Update of an old non-conforming memory | D8: writes validate only what they set |
| Import and sync on violations | D8: import refuses per record (`rejected`, exit 3); sync skips the file with a diagnostic |
| Global entities vs scope policy | D13, D15: existence and counts only from allowed scopes; curated data is admin-only |
| Purge of evidence and relations; purged text via aliases or names | D17 |
| Unified vs separate relation storage; existing links | D2: unified, rows moved |
| Response shapes; `entities: [string]` | D1, D14: kept; additions only (`neighbours`, `relations`, `rejected`) |
| Export version | D18: format 2; import reads format 2 only (owner decision) |
| Parity and default counts | D19 |
| Performance | D22 |
| Events with entity text | D16: never |
| Agents' writes failing at rollout | D9, D21: rehearse on a copy, apply right after upgrade, actionable errors |

## Follow-ups

- Reads filtered by validity (`--at <time>`), several periods per relation.
- A `vocab fix` that rewrites stored strings to their closest valid form, scope by scope.
- Entity merge (two keys found to be one thing).
- A JSON batch format for `remember`; V0 documents `memi exec --in` instead.
- A recall candidate ceiling independent of `limit`, so a larger limit never changes the top hits
  (V0.4 removes only the relevance-scale cause).

## Decisions

The owner decided every item; the specs and tasks follow these decisions.

1. **Schema migration.** Decided (owner): approved. The one-way move to schema 2 runs
   automatically at server start, after an automatic `VACUUM INTO` backup, rehearsed on a copy of
   the store first (D21).
2. **Global or scoped entities.** Decided (owner): global; agents create entities by writing keys;
   only an admin sets names and aliases, and descriptions and metadata (D13).
3. **Qualifier or relation names.** Decided (owner): a closed `roles` list per relation;
   `worked_on` gets `operator`, `worker` and `reviewer`, and the separate `reviewed` relation is
   removed (D11, D12).
4. **Enforce-only or a warn phase.** Decided (owner): enforce-only; old data is never rejected,
   only listed by `check` (D9).
5. **Import of violating records.** Decided (owner): refuse the record, import the rest, list it in
   `rejected`, exit 3 (D8, D18). Import accepts only the current export format (version 2,
   schema 2); format 1 import and anything that exists only to restore old exports or backups are
   dropped. The in-place store migration of decision 1 stays, because it keeps the live data. The
   rollout verification (tasks V7) is the documented store-copy rehearsal any user runs, and its
   test on a synthetic schema 1 store (D21, DEV-4, DEV-26).
6. **Seed vocabularies.** Decided (owner): core in code with the D6 patterns (`person` as wide as
   the other slugs, `place` allowing `/`, `event` a date with an optional slug); the software
   vocabulary as a documented example in memi's docs; the workspace vocabulary only in the owner's
   workspace (D11).
7. **Decision relations.** Decided (owner): adopt the D11 definitions of `amends`, `narrows`,
   `extends`, `overrides` and `ends`, as relations only (they do not change the target's state).
8. **`add-memi-graph-view`.** Decided (owner): archived; its Graph requirements are in the main
   memory-ui spec, the memory-ui delta modifies them where their rules change (D20), and V6 is not
   blocked.

## Settled in review

- Links and relations share one `relations` table; `get` keeps its `links` shape (D2).
- `Memory.entities` stays a list of canonical strings (D1).
- Two new Agent tools, `memory_vocab` and `memory_graph` (default 17 to 19); `memory_entity` is one
  Admin tool like `memory_embeddings`; no vocabulary resource (D14, D19).
- An `entity_type` filter, no `type:` prefix syntax (D14).
- Vocabulary and entity changes need an unrestricted policy, the existing `restricted()` rule (D10).
- `neighbours` is always present, with the first five (D14); recall and list text rows unchanged.
- Purge clears evidence that cites the purged memory (D17).
- `add-memi-graph-view` is archived before milestone V6 (D20); done, so V6 is not blocked.
- V0: `list` takes `scopes` only; a `scope` field is refused, with no alias (owner: no
  compatibility layers).
- V0: supersede copies every field the call does not set except `expires_at`, which is cleared;
  the summary follows the new text unless given; inherited fields are not checked by the
  vocabularies.
- V0: a read whose default scopes hold no live memory succeeds with a `default_scopes_empty`
  warning rather than failing; `searched_scopes` is always returned.
- V0: relevance is divided by the most the signals that ran can reach, not by the best candidate;
  `parts` is on every result.
- V0: literal tokens are a re-ranking count inside the keyword signal; the FTS tokenizer and table
  are unchanged, so V1's migration gains nothing.
- V0: `scopes` hides scopes without a live memory unless `all` is set; the UI's folded row uses
  `all`; `stats` per-scope rows are unchanged.
