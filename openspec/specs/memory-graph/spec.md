# memory-graph Specification

## Purpose
Defines memi's graph: entities as nodes (canonical keys, aliases, curated attributes, creation on
write), typed relations between memories and things with validity, evidence and roles, the
neighbour summary on results, the `graph` read, the entity reads, and the scope policy on all of
them.

## Requirements

### Requirement: Entities are nodes with a global identity

Each canonical `type:key` SHALL be one entity in the store, with a public UUIDv7 `id`, its `key` and `type`, and optional `name`, `aliases`, `description` and `metadata`. The same key written in different scopes SHALL be the same entity. Entity names, aliases and descriptions SHALL never be derived from memory text.

#### Scenario: One entity across scopes
- **WHEN** `person:alex` is written on a memory in `home:a` and on one in `work:a`, and `memi entity show person:alex` runs with no policy
- **THEN** one entity is returned, with one `id` and `memories` 2

### Requirement: Writing an entity creates or resolves it

A write whose entity resolves to a new canonical key SHALL create that entity, with no extra call. An alias SHALL be replaced by its entity's canonical key. An uncurated entity SHALL exist only while a memory or relation references it, and SHALL be deleted by the write or purge that removes its last reference.

#### Scenario: First write creates the entity
- **WHEN** `memi write --entity person:ana "x"` runs in a store with no `person:ana`, then `memi entity show person:ana`
- **THEN** both exit 0, and the entity has `memories` 1 and no name or aliases

#### Scenario: Alias resolves to the canonical key
- **WHEN** entity `session:<full-id>` has alias `session:01abcdef`, and `memi write --entity session:01abcdef "x"` runs
- **THEN** the memory's `entities` is `["session:<full-id>"]`

#### Scenario: Unreferenced entity is removed
- **WHEN** the only memory mentioning `person:ana` is updated with `--entity person:bo`, and `memi entity show person:ana` runs
- **THEN** memi exits 3 with error code `not_found`

### Requirement: Curated entity attributes are admin-only

`memi entity add|set|alias|unalias|remove` and the admin tool `memory_entity` SHALL be the only way to set an entity's name, description, metadata and aliases, in a session whose policy allows every scope. An alias SHALL be a key of the same type and SHALL not equal a canonical key or alias of that type. Removal SHALL clear the curated attributes and aliases.

#### Scenario: Conflicting alias is refused
- **WHEN** entities `host:node1` and `host:node2` exist and `memi entity alias host:node2 host:node1` runs
- **THEN** memi exits 1 with error code `invalid_argument` naming `host:node1`

### Requirement: Entities are found with entity list and show

`memi entity list` and the admin tool `memory_entity` with action `list` SHALL return visible entities ordered by key, filtered by `type`, `match` (a case-insensitive substring of key, alias or name) and scope patterns, paged by cursor. Each SHALL have `id`, `key`, `type`, `name`, `aliases`, and counts of memories and relations in allowed scopes. `show` SHALL return one entity by key, alias or ID.

#### Scenario: Match finds an entity by alias
- **WHEN** `host:node1` has name `Node1 laptop` and alias `host:node1.local`, and `memory_entity` is called in an `admin` session with `{"action":"list","match":"LOCAL"}`
- **THEN** the result lists `host:node1` with its name and alias, and equals `memi entity list --match LOCAL`

#### Scenario: Entity counts honour the policy
- **WHEN** the policy allows `work:*`, and `person:alex` is mentioned in `work:a` and `home:a`, and `memi entity show person:alex` runs
- **THEN** it reports `memories` 1

### Requirement: Entity visibility follows the scope policy

An entity SHALL be visible when it is curated, mentioned by a memory that is not forgotten in an allowed scope, or an end of a visible relation. An invisible entity SHALL behave as one that does not exist in every read, and a write naming it SHALL return the same result whether or not it exists.

#### Scenario: Entity from a disallowed scope stays hidden
- **WHEN** the policy allows `work:*`, `person:ana` is mentioned only in `home:a`, and `memi entity show person:ana` and `memi entity list --match ana` run once with and once without that memory
- **THEN** both runs give `not_found` for show and an empty list

### Requirement: Entity filters match keys and aliases

The entity filters of `list` and `recall` SHALL match memories whose stored entities equal the filter's canonical key or any of its aliases, by the type's case rule, or, when the value resolves to no entity, stored values equal to it ignoring case, without stemming. `entity_type` (`--entity-type`) SHALL match memories mentioning any entity of the given types.

#### Scenario: Short ID filter matches through an alias
- **WHEN** `session:<full-id>` has alias `session:01abcdef`, one memory mentions the full key, and `memi recall --entity session:01abcdef "x"` runs
- **THEN** that memory is returned with `entity` in `matched_by`

#### Scenario: Filters no longer stem keys
- **WHEN** memories mention `service:caches` and `service:cache`, and `memi query --entity service:cache` runs
- **THEN** only the second memory is listed

#### Scenario: Entity type filter
- **WHEN** memories mention `pr:demo#1`, `mr:demo!2` and `person:alex`, and `memi query --entity-type pr --entity-type mr` runs
- **THEN** the first two memories are listed, and not the third

### Requirement: Relations connect memories and things

`memi link add|remove <from> <to> --relation R` and `memory_link` SHALL take a memory ID or an entity at each end, and optional `role`, `since`, `until` (RFC 3339 time or date, `since` not after `until`), `evidence` (a memory ID) and `scope` (for two entity ends). A relation is one per ends, relation, role and scope; adding it again with other values SHALL fail with `conflict`.

#### Scenario: Thing-to-thing relation with validity and evidence
- **WHEN** `memi link add mr:demo!2 mr:demo!1 --relation stacked_on --since 2026-12-01 --evidence <m> --scope project:a` runs, then `memi graph mr:demo!2`
- **THEN** both exit 0, and the graph has a `stacked_on` edge from `mr:demo!2` to `mr:demo!1` with that `since` and evidence `<m>`

#### Scenario: Role qualifies a relation
- **WHEN** `memi link add session:<id> pr:demo#1 --relation worked_on --role operator` and the same with `--role reviewer` run
- **THEN** both exit 0 with `changed` true, and `memi graph session:<id>` has two `worked_on` edges with those roles

#### Scenario: Changed values conflict
- **WHEN** a `stacked_on` relation exists with `since` `2026-12-01`, and it is added again with `--since 2026-12-02`
- **THEN** memi exits 3 with error code `conflict`, `details` hold the stored `since`, and the relation is unchanged

#### Scenario: Memory gets its relations to things
- **WHEN** memory `<m>` has an `about` relation to `person:alex` and a `related` link to memory `<n>`, and `memi get <m>` runs
- **THEN** `links.outgoing` lists `<n>` as before, and `relations.outgoing` lists `about` with the entity's `id` and key

#### Scenario: Work history is written and read back
- **WHEN** `software` is bound to `project:*`, event memory `<m>` is in `project:webapp`, and `memi link add session:<id> pr:webapp#1286 --relation worked_on --role worker --since 2026-12-01 --until 2026-12-03 --scope project:webapp`, `memi link add session:<id> <m> --relation worked_on --role reviewer --since 2026-12-04` and the first again with `--role operator` run, then `memi get <m>` and `memi graph session:<id>`
- **THEN** all exit 0, `relations.incoming` of `<m>` has `worked_on` with role `reviewer`, `since` `2026-12-04` and the session's key, and the graph has three `worked_on` edges with their roles, `since` and `until`

### Requirement: Recall recognises entities in the query

Recall SHALL read each whitespace-separated query token, stripped of surrounding `,;?()"'` and a trailing `.`, as an entity: a `type:key` resolves as a key or alias, and a token without a type matches every visible entity whose key or alias without its type equals it, by the type's case rule. Memories mentioning a recognised entity SHALL be found by the entity signal, without filtering, whatever the full-text tokenizer splits.

#### Scenario: Query names an entity with or without its type
- **WHEN** `software` is bound to `project:*`, an event in `project:webapp` mentions `pr:webapp#1286` and `session:<id>`, five other memories there say "session", "worked" or "webapp" without that PR, and `memi recall --scope project:webapp "which session worked on webapp#1286"` and the same with `pr:webapp#1286` run
- **THEN** in both results the event is in the top 3 with `entity` in `matched_by`

#### Scenario: Query names an alias
- **WHEN** `session:<full-id>` has alias `session:01abcdef`, a memory mentions the full key and no other word of the query, and `memi recall "what did 01abcdef do"` runs
- **THEN** that memory is returned with `entity` in `matched_by`

### Requirement: Relations honour the scope policy

A relation SHALL belong to the scope of its `from` memory, else its `to` memory, else the request's literal scope. It SHALL be visible only when its scope and the scope of every memory end that still exists are allowed. Evidence SHALL be returned only when the evidence memory's scope is allowed. Writing a relation SHALL need every scope involved to be allowed.

#### Scenario: Hidden relation and evidence
- **WHEN** the policy allows `work:*`, a relation in `work:a` has evidence in `home:a`, a relation in `home:a` joins the same entities, and `memi graph <entity>` runs once with and once without the `home:a` data
- **THEN** both results show the `work:a` relation without evidence and nothing from `home:a`

### Requirement: Recall and list results carry neighbours

Each `recall` result and `list` item SHALL have `neighbours`: `total`, `counts.out` and `counts.in` per relation, and `first`, at most five visible neighbours (outgoing first, then by relation, then newest), each with relation, direction, role and the node. Mentions, near-duplicates and forgotten memories SHALL not count. `neighbours` SHALL be present when empty.

#### Scenario: Neighbour summary on recall and list
- **WHEN** memory `<m>` supersedes one memory, has an `about` relation to `person:alex` and is a source of two insights, and `memi recall` and `memi query` return it
- **THEN** both show `total` 4, `counts.out` `supersedes` 1 and `about` 1, `counts.in` `derived_from` 2, and four entries in `first` with outgoing first

#### Scenario: Neighbours honour the policy
- **WHEN** the policy allows `work:*`, memory `<w>` in `work:a` has a `related` link to `<h>` in `home:a`, and `memi query --scope work:a` runs once with and once without that link
- **THEN** `<w>` has `neighbours.total` 0 both times, and the results are equal

### Requirement: The graph read returns a capped neighbourhood

`memi graph <node>` and the Agent tool `memory_graph` SHALL return the visible nodes and edges around a memory or entity (ID, key or alias): `depth` 1 to 3 (default 1), `relation` filters, scope patterns, and forgotten memories only with `include_forgotten`. Edges SHALL include relations, `mentions` and `near_duplicate`. An entity start node SHALL carry its name, aliases, description and counts. It SHALL return at most 100 nodes, with `truncated` when more were reachable, and record no usage.

#### Scenario: Depth and relation filter
- **WHEN** `mr:demo!3` is stacked on `mr:demo!2`, which is stacked on `mr:demo!1`, a memory mentions `mr:demo!1`, and `memi graph mr:demo!3 --depth 2 --relation stacked_on` runs
- **THEN** the nodes are the three merge requests, the edges are the two `stacked_on` relations, and no `mentions` edge is returned

#### Scenario: Graph start node carries the entity
- **WHEN** `host:node1` has name `Node1 laptop` and alias `host:node1.local`, is mentioned by one memory, and `memory_graph` is called in a `default` session with `{"node":"host:node1.local"}`
- **THEN** the start node is `host:node1` with that name, alias and `memories` 1, and the result equals `memi graph host:node1.local`

#### Scenario: Graph is capped
- **WHEN** `person:alex` is mentioned by 150 memories and `memi graph person:alex` runs
- **THEN** the result has 100 nodes and `truncated` true

#### Scenario: Graph records no usage
- **WHEN** `memory_graph` is called on a memory with depth 2
- **THEN** the access, use and recall counts of every memory returned are unchanged after the usage flush interval

#### Scenario: Graph of an invisible node
- **WHEN** the policy allows `work:*`, `person:ana` is mentioned only in `home:a`, and `memi graph person:ana` and `memi graph <id of a memory in home:a>` run
- **THEN** the first exits 3 with `not_found` like an unknown key, the second fails with the same error as `memi get` with that ID, and neither returns a node

### Requirement: Related leads are distinct from direct answers

`memi recall --related` and `memory_recall` with `related:true` SHALL add a `leads` preview per hit, identifying memory IDs, scopes and either a direct relation with direction or a shared canonical entity. These leads SHALL NOT change direct ranks, scores, limits, usage or stored links. No leads SHALL be computed for leads. The normal neighbour summary SHALL remain unchanged.

#### Scenario: An entity bridges different wording
- **WHEN** a match for "service manual" and a separate maintenance event both mention `host:node1` via a key or alias and both scopes are selected
- **THEN** a related recall limited to the manual as its only direct hit identifies the event by ID via `host:node1`, without claiming a typed relationship or recording a recall for the event

#### Scenario: Many paths do not flood the answer
- **WHEN** a hit has a direct `depends_on` edge and two shared entities with the same memory, plus six other related memories
- **THEN** at most five distinct leads appear, explicit edges before shared mentions, newest then ID within a tier, the dependency appears once and `leads_truncated` is true

#### Scenario: No automatic expansion
- **WHEN** `memory_recall` omits `related` and its result shares a project with other records
- **THEN** no `leads` preview is added and the usual result IDs and neighbour summaries are unchanged

### Requirement: Explicit qualifications travel with the rule

Recall and task context SHALL warn about an active incoming `elaborates` link or either direction of `contradicts` on a returned memory, even without `related`. Structured and text warnings SHALL identify the two IDs and relation. Task context SHALL include the qualifying summary and citation when it fits after direct matches, otherwise retain the warning and report truncation. Neither link SHALL change lifecycle state or decide which claim is true.

#### Scenario: An exception is not full supersession
- **WHEN** a general release rule has a live weekend exception attached by `memi link add <exception> <rule> --relation elaborates` and the task matches only the rule
- **THEN** `memory_context` with room for both cites both once, explains the qualification and both remain live

#### Scenario: Contradiction survives a tight budget
- **WHEN** an active `contradicts` link connects two facts, only one fits in the task briefing and the link is outside the first five neighbours
- **THEN** the warning identifies the conflict in both CLI and MCP output, `truncated` is true and neither fact is automatically invalidated

### Requirement: Relationship suggestions respect current visibility

Leads and qualifications SHALL use only live, allowed records in the searched scopes, eligible under the request filters and support rules. They SHALL exclude future and ended links, respect evidence visibility, never suggest the original hit itself and never include a restricted endpoint in counts, text or overflow indicators.

#### Scenario: Hidden or expired evidence cannot influence a suggestion
- **WHEN** the only connections are via an excluded scope, a forgotten memory, an unsupported insight and an expired link
- **THEN** the lead and qualification output matches a run without those connections

### Requirement: The graph read has current neighbours first

Within each hop, `graph` SHALL return live memories and entities before memories in any other state, and among each typed relations before mentions before near-duplicates, then newest first. The limit of 100 nodes SHALL therefore cut what is not current first, and the same nodes every time. Hops SHALL stay in breadth-first order.

#### Scenario: Graph has live neighbours first
- **WHEN** `person:alex` is mentioned by 60 live memories and by 90 newer ones that are invalidated, one of which also has an `about` relation to it, and `memi graph person:alex` runs twice
- **THEN** all 60 live memories come before the first invalidated one, which is the one with the relation, `truncated` is true, and both results are equal
