# Proposal: enforced vocabularies, entities as nodes and typed relations

## Why

memi is becoming the owner's global memory: many scopes, many agents, every area of life. Real use
(a few hundred memories in a few dozen scopes; exact counts will be re-measured on a copy of the
store) showed three problems.

1. **Names drift and nothing enforces a format.** Entities are free strings. Agents wrote the same
   thing as `webapp!61` and `WebApp !61`, `node1` and `Node1`, a short and a full agent session ID.
   A workspace convention normalized everything to `type:key` and lints it, but only by convention:
   any agent can still write anything, and different agents write to different parts of memory.
   memi itself checks only the count and length of entity strings, and its filters stem the whole
  string, so `service:caches` and `service:cache` collide while a short agent session ID never
  matches the full one.
2. **There are no relations between things.** Entity strings hide sessions, pull and merge requests,
   hosts, people, repositories, releases, paths and code symbols, and the texts are full of relation
   words: fixes, decided in, dispatched, delegated, stacked on, reverts, blocked by, root cause.
   memi can only link memory to memory, the relation is any snake_case token, links are visible only
   through `get`, and there is no way to say that a merge request is stacked on another, that a
   device is owned by a person, or that a session worked on a pull request.
3. **Relation words do not fit.** memi's `supersedes` means "this record replaces that one". A
   decision that amends an older one, which stays partly valid, has no word, and agents invent their
   own.

The owner wants a good set of relations that does not sprawl at random but can be extended on
purpose, enforced on every write rather than written down as advice, and a way to see how things
relate.

The same use found six defects in today's reads and writes, each reproduced on the live store:
`list` keeps only the last of several scopes; `supersede` drops kind, importance, topics and
entities; a read without a scope silently returns nothing when the default scope is empty; recall
scores sit near 0.9 whether or not the top hit is relevant; keyword mode ranks literal text such as
`--version` and `0.1.0` poorly; and `scopes` lists scopes holding only superseded records. They are
fixed first, in milestone V0, because the later milestones extend the same operations.

## What Changes

- **V0: fixes from real use (no schema change).**
  - `list` takes `scopes` (repeatable `--scope`), a union as in recall; the `scope` field is
    refused, with no alias.
  - `supersede` copies every field the call does not set (kind, importance, topics, entities,
    source, connections, metadata, pinned), never `expires_at`; the summary follows the new text
    unless given; inherited values are not checked by the vocabularies.
  - `list`, `recall` and `context` return `searched_scopes` and `warnings`, with a
    `default_scopes_empty` warning when unnamed default scopes hold no live memory; text output
    shows both.
  - Recall relevance is divided by the most the signals that ran can reach, not by the best
    candidate, with the semantic part scaled by similarity; every result carries `parts`.
  - Keyword recall ranks first the memories holding the query's literal tokens (`--version`,
    `0.1.0`, `webapp#1286`, `a@b`, `x/y`), without changing the FTS tokenizer.
  - `scopes` lists only scopes with a live memory unless `all` (`--all`) is set; the UI picker's
    folded row uses `all`.
  - Docs: the `memi exec --in` batch format with a batch-remember example; `update --entity` and
    `--topic` replace the whole list.
- **Vocabularies as data.** A vocabulary is a named, versioned set of entity types (name, key
  pattern, case rule, description, examples) and relation types (name, allowed source and target
  ends, description, optional inverse label, optional closed list of roles). memi ships one built-in
  vocabulary, `core`, that applies to every scope. Every other vocabulary is data, created and
  changed only through admin operations: `memi vocab apply|add-type|add-relation|bind|unbind` and
  the admin tool `memory_vocab_admin`.
- **Bindings to scope patterns.** A vocabulary is bound to scope patterns with the access policy's
  syntax (`project:*`, `fleet*`, an exact scope). A write in a scope is checked against the union of
  `core` and every vocabulary bound to it. Type and relation names are unique across the store, so a
  union never conflicts. A binding needs no existing scope.
- **Enforcement on every write path.** `remember`, `update`, `supersede`, `consolidate`, `link add`,
  `import` and `sources sync`, over the CLI, the control protocol and MCP alike, refuse an entity of
  an unknown type, a key that breaks its type's pattern, an unknown relation, a relation between ends
  it does not allow, and a role it does not list, with `invalid_argument`. The error names the rule
  and, where one exists, the closest valid form (`mr:WebApp !61` gives `mr:webapp!61`).
  Writes validate what they set; stored data that predates a rule is kept and reported.
- **Check.** `memi vocab check` (tool `memory_vocab`, action `check`) lists every stored entity
  string and relation that breaks the vocabularies in effect, with the closest valid form, within
  the access policy. It can also check a vocabulary against scopes it is not yet bound to.
  Narrowing a vocabulary (removing a type, relation, end, role or binding, or changing a pattern or
  case rule) is refused while `check` would find violations of the narrowed rule.
- **Entities are nodes.** Every entity string on a memory is a canonical `type:key`. Writing a key
  that matches its type's pattern creates the entity with no extra call; writing an alias stores the
  canonical key; case is normalized by the type's case rule. An entity has a public ID, its canonical
  key, and optional display name, aliases, description and metadata, which are set only through the
  admin tool `memory_entity` (`memi entity list|show|add|set|alias|unalias|remove`). Agents see an
  entity's attributes through the graph read.
- **Typed relations between any nodes.** `memi link add|remove` and `memory_link` accept a memory ID
  or a `type:key` at either end, and optional `since`, `until`, `evidence` (a memory ID) and `role`.
  Memory-to-memory links are relations too: one store, one rule set. `supersedes` and
  `derived_from` stay reserved for supersede and consolidate.
- **Entity filters match things.** The entity filters of `recall` and `list` match an entity's
  canonical key and all its aliases, folding case by the type's rule; they no longer stem. A new
  `entity_type` filter (`--entity-type`) matches memories mentioning any entity of a type. Recall
  also recognises entity keys and aliases written in the query, with or without the `type:`
  prefix, through its entity signal.
- **Reading the graph.** `recall` and `list` results carry `neighbours`: counts per relation and the
  first five neighbours. `memi graph <node>` and the Agent tool `memory_graph` return a capped
  neighbourhood of a memory or entity, with `--depth` 1 to 3 and `--relation` filters. `get` returns
  a memory's relations to things beside its links. `memi vocab show` (Agent tool `memory_vocab`)
  returns the vocabulary in effect for a scope, and the served skill tells agents to read it.
- **The existing scope policy on everything derived from memories.** No new access rule: neighbour
  counts, graph reads, relation evidence, entity counts and error suggestions are computed only
  over allowed scopes, so an entity seen only in disallowed scopes is not disclosed. Vocabularies,
  bindings and curated entity attributes are store-level data, changed only by an unrestricted
  admin session.
- **Store schema 2.** A one-way migration at server start (approved by the owner), in one
  transaction, after an automatic `VACUUM INTO` backup copy of the database file, rehearsed on a
  copy of the store first. It keeps the live data. It adds the vocabulary, binding, entity, alias and relation
  tables, moves every link into the relation table, re-normalizes entity filter terms without
  stemming, and creates entity nodes for stored strings that already resolve under `core`.
- **Export format 2.** Exports gain `vocabulary`, `binding`, `entity` and `relation` records;
  `link` records are replaced by `relation` records. Import accepts only the current format
  (version 2, schema 2) and refuses older exports: memi is still being developed, nobody relies on
  old exports, and there is nothing to restore from them (owner decision).
- **Web UI.** The memory-centred Graph (now in the main memory-ui spec) also draws the centre's
  things, as circles, and its typed relations; a thing can be the centre (`#graph/<type:key>`), read through the new `graph` read. The detail view
  lists a memory's things.
- **Events.** New kinds `vocabulary.changed` and `entity.changed`; `link.added`/`link.removed` cover
  every relation. Events carry IDs, names of relations and vocabularies, and counts, never entity
  keys, names or aliases.

## Non-goals

- Privacy, visibility or authentication: no new access control. The existing scope policy keeps
  its guarantees and is applied to every new read.
- A schema or query language, per-type property schemas, cardinality constraints, inference or
  reasoning.
- Automatic extraction of entities or relations from text, by a model or by patterns. Agents write
  them.
- Rewriting stored data: no automatic renaming of stored entity strings or relations, no merge of
  entities, no bulk fix command. `check` reports; the owner or agents fix with `update` and `link`.
- Several validity periods of one relation between the same ends with the same role.
- Prefix or fuzzy resolution of keys (a short agent session ID resolves only as a declared alias).
- Importing exports of older memi versions, or any other compatibility path that exists only to
  restore old exports or backups (owner decision). The in-place store migration stays, because it
  keeps the live data.
- Migrating other people's data, or shipping domain vocabularies in memi's code.
- A JSON batch format for `remember`: `memi exec --in` already batches commands and is documented
  in V0.
- Rewriting the full-text index or its tokenizer.

## Capabilities

### New Capabilities

- `memory-vocabularies`: vocabularies, the built-in `core`, bindings, enforcement rules, the closest
  valid form, `check`, versioning and narrowing, and the vocabulary read and admin operations.
- `memory-graph`: entities as nodes (canonical keys, aliases, curated attributes, creation on
  write), typed relations with validity, evidence and roles, the neighbour summary, the `graph`
  read, entity reads, and the scope policy on all of them.

### Modified Capabilities

- `memory-records`: remember validation, entity filters, update, supersede, links, consolidate and
  `get` follow the vocabularies and return relations to things; read-only mode covers vocabulary
  and entity changes. V0: `list` takes `scopes`; supersede inherits unset fields; `scopes` hides
  scopes without live memories unless `all`; reads report `searched_scopes` and `warnings`.
- `memory-retrieval`: recall's entity filters and result shape (`neighbours`). V0: `parts` on
  every result, relevance on an absolute scale, literal tokens in keyword ranking.
- `memory-mcp`: new tools and their toolsets (default count 17 to 19), the split of the `vocab`
  group, the skill, get text. V0: recall and list text blocks end with `searched:` and `warning:`
  lines; `memory_list` takes `scopes`.
- `memory-cli`: the CLI reads vocabulary files (`vocab apply --in`) itself. V0: `--text` of
  `recall`, `list` and `context` ends with `searched:` and `warning:` lines.
- `memory-sync`: frontmatter entities are checked, export format 2, import of format 2 only with
  per-record refusal.
- `memory-server`: the schema 2 migration with its backup copy.
- `memory-events`: new event kinds; relation events.
- `memory-retention`: purge of relations, evidence and entities only seen in purged memories.
- `memory-ui`: the read allowlist gains `graph`; the Graph requirements archived from
  `add-memi-graph-view` are MODIFIED so that the memory-centred Graph draws things (hops, node
  shapes, edge styles); a thing centre and the detail view's things are ADDED. V0: the scope
  picker's folded row reads `scopes` with `all`.

## Impact

- **V0 interfaces (no schema change):**
  - `list` (CLI, protocol, `memory_list`): `scope` replaced by `scopes`; a `scope` field fails with
    `invalid_argument`. Repeated `--scope` is now a union.
  - `list`, `recall`, `context` results: new `searched_scopes` and `warnings`; their text rendering
    (`--text`, MCP text blocks, prompts that embed list rows) ends with a `searched:` line and
    `warning:` lines.
  - `recall` results: new `parts`; `score` values change scale (relevance no longer normalized by
    the best candidate).
  - `supersede`: unset fields are inherited instead of defaulted; `expires_at` is cleared.
  - `scopes` (CLI, protocol, `memory_scopes`): new `all` input (`--all`); scopes without a live
    memory are hidden by default. The UI picker requests `all`. MCP `memi://scopes` and the
    per-scope context resources in `resources/list` follow the default.
  - Keyword recall order: candidates holding the query's literal tokens rank first.
  - `--help` of `memi exec` and `memi update`, `docs/records.md`: batch format and list replacement;
    the `memi` skill and `docs/records.md` describe the new `scopes` default.
- **Store schema:** version 1 to 2, one-way. New tables: `vocabularies`, `vocab_changes`,
  `vocab_types`, `vocab_relations`, `vocab_bindings`, `entities`, `entity_aliases`,
  `memory_entities`, `relations`. Table `links` is dropped after its rows move to `relations`.
  `memory_terms` entity rows are re-normalized. A store at schema 2 is refused by older binaries
  with `schema_too_new`. Before migrating, the server writes `memi.db.schema1-<UTC time>.bak`
  beside the store.
- **CLI:**
  - new commands: `memi vocab show|list|check`, `memi vocab apply|add-type|add-relation|bind|unbind`,
    `memi entity list|show`, `memi entity add|set|alias|unalias|remove`, `memi graph`;
  - `memi link add|remove`: ends may be `type:key`; new `--since`, `--until`, `--evidence`, `--role`
    and `--scope` options;
  - `memi recall` and `memi list`: new `--entity-type`; `--entity` matches keys and aliases;
  - `--entity` on remember, update, supersede and consolidate is validated and canonicalized; the
    returned memory carries canonical strings;
  - `memi import`: result gains `rejected`; exit 3 when any record was refused;
  - `memi sources sync`: entity violations are per-file error diagnostics;
  - `memi vocab apply --in FILE`: the CLI reads the file, like import files;
  - `memi exec` batches may hold the new commands;
  - `--text` output of `get` gains relation lines; recall and list rows are unchanged.
- **MCP tools:** new Agent tools `memory_vocab` and `memory_graph` (default profile 17 to 19
  tools); new Admin tools `memory_vocab_admin` and `memory_entity`. `memory_link`
  gains `since`, `until`, `evidence`, `role` and `scope` inputs; `memory_recall` and `memory_list`
  gain `entity_type`; their results gain `neighbours`; `memory_get` results gain `relations`;
  `memory_import` results gain `rejected`. Errors gain `details.violations` and
  `recovery.suggestions`.
- **MCP resources and skill:** no new resource. The `memi` skill explains `type:key` entities,
  `memory_vocab`, relations and the graph. Server instructions are unchanged.
- **Control protocol:** new methods `vocab.show`, `vocab.list`, `vocab.check`, `vocab.apply`,
  `vocab.add_type`, `vocab.add_relation`, `vocab.bind`, `vocab.unbind`, `entity.list`,
  `entity.show`, `entity.add`, `entity.set`, `entity.alias`, `entity.unalias`, `entity.remove` and
  `graph`; new fields on `link.add`/`link.remove`, `recall`, `list`, `get` and `import` (`import`
  requests gain `rejected_memories`, the memory IDs refused by earlier batches, and `last`, set
  on the final batch so unreferenced uncurated entities are removed; results gain `rejected` and
  `vocabularies_differ`; `export` results count `vocabularies`, `bindings`, `entities` and
  `relations` instead of `links`). The protocol
  version is unchanged; old clients keep working except where they write entities or relations
  that break the vocabularies.
- **Export format:** version 2 with `vocabulary`, `binding`, `entity` and `relation` records and no
  `link` records; the header's `schema` is 2. Import accepts only version 2 with schema 2; older
  exports are refused with `invalid_argument` before writing.
- **Events:** new kinds `vocabulary.changed` and `entity.changed`; `link.added`/`link.removed` may
  name entity IDs.
- **Web UI:** the listener's allowlist gains `graph`; Graph and detail changes as above.
  `add-memi-graph-view` is archived, so the UI milestone is not blocked.
- **Dependencies:** the `regex` crate for key patterns (linear-time matching).
- **External interfaces:** the embedding endpoint and MCP version are unchanged; no request to the
  embedding endpoint is added.
- No component is carried over from another code base.
