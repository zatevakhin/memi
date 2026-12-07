# Deviations

## DEV-1: Milestones differ from the suggested split
- Ref: tasks.md, milestones V1 to V7
- Planned: V1 store migration, vocabularies, bindings and check; V2 entities and enforcement; V3 typed relations; V4 reads (neighbour summary, graph read, vocab read, skill); V5 UI; docs.
- Implemented: the graph read moved into V3 with typed relations; export and import format 2 got their own milestone V4; V5 holds the remaining agent reads (neighbours, get text, skill, final toolsets); the vocabulary read is in V1; docs are a task in every milestone; V7 is a store-copy rehearsal any user can run, documented in `docs/vocabularies.md` and run by a test on a synthetic schema 1 store (DEV-26).
- Why: a thing-to-thing relation can be observed only through the graph read, so V3 could not be tested alone; export and import touch every new record type and are reviewable on their own; the vocabulary read is needed to review V1.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The suggested split was guidance, not a requirement; every milestone stays usable on its own and each scenario keeps one named test. tasks.md already describes the order; no further change.

## DEV-2: Diagrams are mermaid, not ASCII
- Ref: design.md (D1, D5, D21)
- Planned: ASCII sketches where useful.
- Implemented: mermaid blocks.
- Why: `openspec/config.yaml` requires diagrams as ```mermaid blocks.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The project rule in `openspec/config.yaml` takes precedence; nothing to change.

## DEV-3: No memory-cli delta and no change to the server instructions
- Ref: instructions, "Delta specs" (memory-cli and memory-mcp listed as likely modified); design D14
- Planned: memory-cli likely modified; agents read the vocabulary through MCP, CLI and the skill.
- Implemented: no memory-cli requirement changes (new commands are specified in the capabilities that own them, and no CLI-wide rule changes); the vocabulary resource is a template like `memi://scopes/{scope}/stats` rather than listed per scope, and the server instructions are unchanged. Agents reach the vocabulary through `memory_vocab`, the resource, `memi vocab show`, the skill and every violation error.
- Why: both MCP requirements were at the 500-character limit; adding a line to the instructions or a per-scope listing would exceed it, and the skill and errors already lead agents to the read.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved in review. memory-cli "Local paths and files are handled by the CLI" names only import and export files, while `memi vocab apply --in` is a new file the CLI reads, so a memory-cli delta was added (`specs/memory-cli/spec.md`, scenario "Vocabulary file is read by the CLI", task 2.2). The vocabulary resource was removed as a duplicate of the `memory_vocab` tool (design D14), so the resources requirement is no longer modified. Unchanged server instructions are accepted: the skill and every violation error point agents at `memory_vocab`/`memi vocab show`, which meets the owner's "agents can always read the vocabulary".

## DEV-4: Import accepts only the current export format; V7 checks a migrated copy
- Ref: design.md D18, D21, "Decisions" 5; specs/memory-sync "Import restores an export"; tasks.md 13.2 and V7 (18.1, 18.2); proposal.md "What Changes", "Non-goals" and "Impact"
- Planned: import reads export formats 1 and 2, with format 1 `link` records turned into relations, so that the owner's existing backups and exports from the old binary restore; scenario `memory-sync / Version 1 export imports`; the V7 rehearsal imports an export made by the old binary into a fresh store and runs `check`.
- Implemented: import accepts only the current format (version 2, schema 2) and refuses any other format, version or schema with `invalid_argument` before writing; the format 1 path and anything that exists only to restore old exports or backups are dropped. The scenario is replaced by `memory-sync / Older export format is refused`. The in-place store migration (decision 1, with its automatic `VACUUM INTO` backup) is kept, because it carries the live data. V7 runs `check` on a rehearsal copy of the store migrated to schema 2 by the new binary (18.1), or on an export made by the new binary after migration (18.2); memi never reads the live store.
- Why: owner decision: "we don't need useless compat stuff, or broken restore, there's nothing to restore, no one uses this, we're developing it now."
- Contradicts a requirement or design decision: no (the design and specs were changed to match the owner's decision)
- Status: accepted
- Ruling: owner decision, accepted.

## DEV-5: Two kept scenarios are edited, not quoted unchanged
- Ref: specs/memory-records "Scopes can be listed" (scenario "Forgotten-only scope is hidden") and "Reads accept scope patterns" (scenario "Patterns work over MCP"); tasks 0.1, 0.6
- Planned: MODIFIED blocks keep the main scenarios unchanged.
- Implemented: "Forgotten-only scope is hidden" runs `memi scopes --all` instead of `memi scopes`, because `kept` (superseded only) is now hidden by default; "Patterns work over MCP" calls `memory_list` with `{"scopes":["fleet:*"]}` instead of `{"scope":"fleet:*"}`, because `scope` is refused. Their WHEN/THEN intent and their existing tests stay; the tests change only in those inputs. The requirement text of "Reads accept scope patterns" is unchanged; the block is MODIFIED only for that scenario.
- Why: V0 fixes 1 and 6 change exactly the inputs these scenarios used.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Owner fixes 1 and 6 (no `scope` alias, live-only default) make the old inputs invalid, so a MODIFIED block is the correct place and each scenario keeps its intent and test. In review the same applied to two more kept scenarios, now MODIFIED: `memory-mcp / Recall rows carry scope and kind` (`memory_list` with `scopes`, plus the trailing `searched:` lines) and `memory-cli / Text rendering of a list` (followed by `searched: a`), because fix 3's text lines contradicted their "each line"/"one line" outcomes. tasks.md 0.1, 0.3 and 0.6 list them.

## DEV-6: Coverage items 7 to 9 are in V2 and V3, not in V0
- Ref: tasks 6.1, 7.1, 7.2, 10.1; specs/memory-graph "Recall recognises entities in the query", "Entity filters match keys and aliases", "Relations connect memories and things"
- Planned: milestone V0 "Fixes from real use" covers fixes 1 to 6; items 7 to 9 (entity recognition in the query, alias-aware filters, `worked_on` with role and validity) are coverage to confirm.
- Implemented: their scenarios are tested where their machinery is built: query recognition in new task 7.2 (V2), alias filters in 7.1 (V2, existing scenario "Short ID filter matches through an alias"), work history in 10.1 (V3). `memory-records / Supersede keeps legacy entities` is tested in 6.1 (V2), since legacy strings exist only after the migration. V0's task groups are numbered `0` and `0b` so that later task ids stay stable.
- Why: aliases, entity rows and typed relations with roles do not exist before V2 and V3; V0 has no schema change.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Items 7 to 9 were coverage to confirm, not V0 fixes; each has a scenario (`memory-graph / Query names an entity with or without its type`, `Query names an alias`, `Short ID filter matches through an alias`, `Work history is written and read back`) with a named test in tasks 7.1, 7.2 and 10.1, the earliest milestone where its machinery exists. Numbering V0 as `0`/`0b` keeps later task ids stable; design "V0" already says where they live.

## DEV-7: Superseding an insight keeps kind `insight`
- Ref: specs/memory-records "Supersede replaces a memory with a corrected one"; design V0.2; task 0.2; `src/ops/changes.rs` `supersede`
- Planned: supersede copies the kind the call does not set; `kind insight is reserved for consolidation`.
- Implemented: the inherited kind is copied as is, so superseding an insight without `--kind` creates an insight (without `derived_from` links); only an explicitly set `kind: insight` is refused. Before V0 the replacement fell back to `note`.
- Why: V0.2 says every unset field, kind included, is inherited and unchecked; refusing an inherited value would make every insight unsupersedable without `--kind`. `docs/records.md` still says "Only consolidation creates insights", which is now true only of explicit kinds.
- Contradicts a requirement or design decision: no (it follows V0.2; the reviewer may prefer a `note` fallback for insights)
- Status: accepted
- Ruling: accepted. The memory-records requirement copies kind "unchecked", and a `note` fallback would silently drop the kind that V0.2 keeps. Provenance is not lost: the replacement's `supersedes` link reaches the old insight, which keeps its `derived_from` links. Only an explicit `kind: insight` is refused, as in remember. `docs/records.md` now says so ("Only consolidation creates insights" is qualified), and design V0.2 notes it.

## DEV-8: Prompts and context resources that name a scope carry no `default_scopes_empty` warning
- Ref: specs/memory-records "Reads report the scopes they searched"; design V0.3; `src/mcp/workflows.rs`
- Planned: the warning applies when no scope was named.
- Implemented: the `consolidate`, `session_start` and `capture` prompts and the `memi://scopes/{scope}/context` resource read their scope through `default_scope` to keep it literal (design D3), which the server cannot tell from an unnamed default. When the prompt's `scope` argument or the resource URI names the scope, the workflow clears `warnings` before rendering; a prompt without a `scope` argument keeps the warning. `searched:` lines are always rendered.
- Why: a scope named in a prompt argument or URI is named, so the warning's "no scope was named" would be wrong.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. memory-records "Reads report the scopes they searched" warns only "when no scope was named"; a prompt `scope` argument or a resource URI names one, so clearing the warning there follows the requirement. `searched_scopes` and the `searched:` line are kept. The prompt without a `scope` argument keeps the warning. No spec or design change is needed.

## DEV-9: Kept UI scenarios change only in their request inputs
- Ref: specs/memory-ui "The scope picker scales with many scopes"; tasks 0.1, 0.6; `web/ui/e2e/scopes.spec.ts`, `memories.spec.ts`, `overview.spec.ts`, `detail.spec.ts`, `graph.spec.ts`; `web/ui/src/memories.test.ts`
- Planned: the kept e2e scenarios pass unchanged.
- Implemented: as in DEV-5, their inputs follow fixes 1 and 6: `list` requests and assertions use `scopes: [...]` instead of `scope`, and `memory-ui / Picker filters and groups scopes` reads the fixture's scope rows with `{ all: true }` (zero-live rows are now hidden by default) and also asserts that the picker requests `scopes` with `{ all: true }`. Their WHEN/THEN intent is unchanged.
- Why: the `scope` field is refused and `scopes` hides zero-live scopes by default.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Same ground as DEV-5. memory-ui "The scope picker scales with many scopes" requires the folded row to be "read with the `scopes` option `all`", so the new assertion tests the requirement. The diff of `web/ui` changes only the request inputs (`scopes: [...]`, `{all:true}` in Memories and Recall); the picker's folding code is unchanged. tasks 0.1 and 0.6 already list these scenarios.

## DEV-10: Entity index lowercased in V1, not stemmed, for writes, filters and recall
- Ref: tasks.md 1.1 and 7.1; design D4, D14, D21; `src/store/records.rs` `write_index`, `src/ops/read.rs` filter, `src/retrieval.rs` structured signal
- Planned: V1's migration re-normalizes `memory_terms` entity rows to lowercase; the filters stop stemming in V2 (7.1, `memory-graph / Filters no longer stem keys`).
- Implemented: from V1 on, `write_index` stores entity rows lowercased (`text::normalize_entity`), the `--entity` filter compares lowercased values, and recall's structured signal and `matched_by` compare lowercased query keywords with entity rows (topics keep stemming). V2's 7.1 still adds alias and key matching, `entity_type` and its named tests.
- Why: the 1 -> 2 step is the only place the stored rows are rewritten. If writes and filters kept stemming after it, migrated rows (lowercased) and new rows (stemmed) would disagree, and a filter on a migrated entity would stop matching.
- Contradicts a requirement or design decision: no (it applies D4's index rule one milestone earlier)
- Status: accepted
- Ruling: accepted. The change's memory-records delta says topics stay stemmed and entity filters match as memory-graph specifies, without stemming, and memory-graph's fallback is a case-insensitive match of the stored string, which is what V1 does. Rewriting the rows only in the 1 -> 2 step and stemming new writes would split migrated and new rows, so this is the only consistent order. Topics still stem (`inflected_filter_matches`; the migration test checks the topic rows are untouched). Review added `migrated_store_recalls_and_filters` (recall and `--entity` in any case on a migrated store). tasks.md 7.1 notes it.

## DEV-11: Export header carries schema 2 with format version 1 until V4
- Ref: tasks.md 1.1 and 13.1; design D18; `src/ops/transfer.rs`, `src/ops/transfer/import.rs`; `docs/export-format.md`
- Planned: export format 2 (`version` 2, `schema` 2) in V4; V1 routes export and import through `relations` with unchanged results.
- Implemented: the export records are unchanged (format `version` 1, `link` records), but the header's `schema` is the store schema (`SCHEMA`), now 2, and import accepts `version` 1 only with `schema` 2, as before (`schema == SCHEMA`). Test fixtures and `docs/export-format.md` that wrote `"schema":1` now write 2. No schema 1 import path is added.
- Why: the header has always stated the store schema; keeping 1 would need a compatibility exception, which the owner ruled out. V4 bumps the format version.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. It is an interim state between V1 and V4: records and format are unchanged, and the import check stays `schema == SCHEMA`, as before. D18's final header (version 2, schema 2) is reached in 13.1, and exports made by a V1 build are refused then, as decision 5 intends (only the current format). tasks.md 13.1 notes it.

## DEV-12: Narrowing compares check results before and after the change
- Ref: design D10; specs/memory-vocabularies "Narrowing is refused while stored data would break"; task 3.2; `src/ops/vocab.rs` `narrowing`
- Planned: a narrowing runs the check for the narrowed rule over every scope it affects and fails if any item breaks.
- Implemented: apply (with a difference) and unbind run the whole check over every scope with the current and with the changed rules, in the change's transaction, and refuse with `invalid_state` only for items that break after and did not break before (compared by memory, index, ends, role and value). Data already listed by `check` (for example a legacy `Node1`) therefore does not block an unrelated narrowing. Applying a definition that removes a type which another vocabulary's relation names as an end is refused with `invalid_argument`. `add-type` and `add-relation` only add, so they run no check.
- Why: one generic comparison covers every narrowing kind (type, relation, end, role, pattern, case rule, binding) without a per-kind rule, and old data never blocks a change it is not affected by (decision 4). The store is small (D22).
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted, with one fix. The comparison left out the rule, so an item listed as `entity_not_canonical` that a new pattern makes `entity_key_invalid` passed, though it breaks the narrowed rule (spec "Narrowing is refused while stored data would break"). `CheckItem::subject` now includes the rule (test `narrowing_refuses_a_listed_item_that_breaks_anew`). The `invalid_argument` for removing a type another vocabulary's relation names follows D6 (a named end must exist). design D10 now describes the comparison.

## DEV-13: Check suggests no entity for untyped strings, and `vocab show --scope` takes no policy check
- Ref: design D5 rule 1, D14, D15; tasks 2.3, 3.1
- Planned: the closest valid form of an untyped string lists visible entities whose key or alias matches.
- Implemented: in V1 an untyped string gets no suggestion: entities and aliases exist from V2 (task 5.1), which should add rule 1. Rules 2 to 4 are implemented. `vocab show --scope S` returns the rules for any literal scope without checking the policy, because vocabularies and bindings are store-level data readable by every session (D15) and the result does not depend on whether S exists.
- Why: no entity table is populated before V2.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: two parts. (1) Accepted: rule 1 (untyped suggestions) needs entity rows, which come with V2, where tasks 5.1 and 6.1 (`The closest valid form is suggested`, `An untyped key finds its entity`) cover it. (2) Resolved in code: "no policy check" contradicted memory-records "An access policy restricts scopes" (an operation that reads a scope outside the policy SHALL fail with `permission_denied` and disclose nothing; listings omit disallowed scopes), and an exact or prefix binding names a disallowed scope. Simplest rule that keeps the invariant: `vocab show --scope S` checks S against the policy, and `show`, `show --name` and `list` return only bindings that can match an allowed scope (`ScopePolicy::may_match`, `Catalog::visible`). The rules in effect for an allowed scope are unchanged, because every binding that matches it is kept; unrestricted sessions see everything. Test `restricted_reads_hide_disallowed_bindings`; design D15 and `docs/vocabularies.md` say so.

## DEV-14: Entity backfill runs from a `meta` marker, in the migration and on open (dropped)
- Ref: design D21 ("core entities" in the 1 -> 2 transaction); task 5.1; `src/store/migrate.rs` `to_2`, `backfill_entities`; `src/store/entities.rs` `backfill`
- Planned: the 1 -> 2 migration step resolves the stored entity strings under core and creates the entities.
- Implemented: one idempotent function, `entities::backfill`, re-resolves every stored entity string (memories in any state) under the store's current vocabularies, bindings and aliases, and sets the `meta` row `entities.indexed`. `to_2` calls it inside the migration transaction (at schema 1 no vocabulary exists, so it is core only), and logs `entities_created` and `strings_unresolved` with the other counts. `Store::open` calls it once more, in its own immediate transaction, for a store at schema 2 without the marker: a store migrated or created by a V1 build. Fresh stores are created with the marker. Tests: `schema_1_store_is_migrated_with_a_backup` (entity part), `schema_2_store_without_entities_is_backfilled_once` (V1-era store with a bound vocabulary, backfilled once, nothing on the next start), unit `large_store_migrates_and_stays_searchable` (10 000 entities).
- Why: stores migrated by the V1 binary are already at schema 2, so a backfill only in `to_2` would never run on them (V1 handoff). A marker is the simplest idempotent test; no schema bump is needed. No real store is at schema 2 yet, so the open-time path only serves V1-era test and rehearsal stores.
- Contradicts a requirement or design decision: no
- Changed: the open-time backfill is dropped. `Store::open` no longer calls `migrate::backfill_entities` (removed), and the `meta` marker `entities.indexed` (`entities::INDEXED`, `entities::backfill`) is gone: fresh stores no longer get it, and `to_2` calls `entities::reindex` directly inside the migration transaction, with the same counts logged. A schema 2 store without entities (only from in-between V1-V4 builds) is no longer backfilled; a leftover `entities.indexed` row in such a store is ignored. Test `schema_2_store_without_entities_is_backfilled_once` is removed; `schema_1_store_is_migrated_with_a_backup`, `store_copy_rehearsal_documented_example` and unit `large_store_migrates_and_stays_searchable` keep the migration's entity creation covered. design D21 updated.
- Status: resolved
- Ruling: owner decision: dropped. (Earlier ruling, superseded: accepted; D21 asks for core entities in the `1 -> 2` transaction, which `to_2` does, and the open-time run only added a case D21 did not foresee.)

## DEV-15: Re-resolution re-indexes the whole store, and the writer cache is a stamped thread-local resolver
- Ref: design D13 (re-resolution on apply, bind and alias changes), D22 (rules cached in the writer, "scan the affected scopes"); task 5.1; `src/store/entities.rs` `reindex`, `with_resolver`
- Planned: re-resolution scans the affected scopes; the rules per scope are cached in the writer and cleared by every vocabulary or binding change inside the writer thread.
- Implemented: `apply`, `add-type`, `bind`, `unbind`, `entity alias|unalias|remove` re-resolve every stored entity string of the store (one scan, in the change's transaction), rebuilding `memory_entities` and removing uncurated entities left unreferenced; stored strings and versions are untouched. The resolver (catalog, compiled rules per scope, aliases) is cached per thread, checked against a cheap stamp (store ID, `vocab_changes` count and last rowid, binding and alias counts, a `meta` counter `aliases.version` bumped by alias changes) and also cleared explicitly by every change. Reads (`check`, filters, recall) load their own resolver.
- Why: one scan is simpler than computing affected scopes per change kind and is fine at the store's size (D22); the stamp keeps reader threads and the writer correct without new plumbing through `Store::write`.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. No spec requirement names the scan's extent; D22's "affected scopes" is a cost statement, and a whole-store pass is a superset with the same result. Measured: 10 000 memories with three strings each re-index in about 0.4 s in a debug build, inside the writer transaction of every caller (`vocab apply|add-type|bind|unbind`, `entity alias|unalias|remove`); review added the bounded unit test `whole_store_reindex_of_10k_memories_is_bounded`. The thread-local cache is correct for the writer and every reader thread: each use compares a stamp read in the caller's own snapshot (store ID, `vocab_changes` count and last rowid, binding and alias counts, `aliases.version`), every change that alters resolution moves the stamp, `reindex` never fills the cache from uncommitted state, and filters, recall and `check` load their own resolver. design D22 now describes both. Review fixed a related bug: `entity remove` of an aliased, unreferenced entity reported `deleted: false` because the re-resolution had already pruned it (test `removing_an_aliased_unreferenced_entity_deletes_it`).

## DEV-16: Fixtures with free entity strings moved with task 5.1, and writes fold canonical duplicates
- Ref: task 6.1 ("fixtures that used free entity strings move to `type:key`"); design D4; `tests/mcp.rs` `get_text_shows_the_whole_memory`, `tests/sync.rs` `fields_from_frontmatter`, `tests/vocab.rs` `check_tries_a_binding_first`, `narrowing_refuses_a_listed_item_that_breaks_anew`
- Planned: enforcement and its fixture moves come in task 6.1.
- Implemented: the enforcement code (remember, update, supersede, consolidate, sources sync) went in with the entity index, so the four existing tests changed in this run: `harbour` became `place:harbour`, frontmatter `database` became `project:database`, and the two V1 check tests now build their non-canonical strings as legacy data in a schema 1 store (`legacy_server`), since a write can no longer store them. A write that names two strings with one canonical form (`person:Alex`, `person:alex`) stores it once.
- Why: the strings can no longer be written, and the intent of each test is unchanged. Storing a canonical key twice would only duplicate the entity row reference.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Task 6.1 itself moves fixtures with free strings to `type:key`; the four tests keep their intent (the two check tests still see non-canonical strings, now as legacy schema 1 data, which is the only way such strings exist under enforcement). Folding two strings with one canonical form stores what D4 calls the canonical string, contradicts no requirement, and avoids a duplicate mention. design D4 now says so.

## DEV-17: `worked_on` also ends at a memory in the software vocabulary
- Ref: design D11 software seed table; `docs/vocabularies/software.json`; task 10.1 (`memory-graph / Work history is written and read back`)
- Planned: `worked_on` from `session, agent, person` to `entity`.
- Implemented: `to` is `entity, memory`, in D11's table and in `docs/vocabularies/software.json`. The work-history test applies the documented file as shipped.
- Why: the owner's work-history scenario (item 9) and memory-mcp "Get text shows relations to things" link a session to an event memory with `worked_on`; with `to: [entity]` that write fails with `relation_end_not_allowed`.
- Contradicts a requirement or design decision: no (it makes D11 agree with the scenarios)
- Status: accepted
- Ruling: accepted. The owner's work-history scenario (`memory-graph / Work history is written and read back`) links a session to an event memory with `worked_on`, so `to: [entity]` contradicted a requirement and `entity, memory` is the only reading that satisfies it. Roles stay the closed list `operator, worker, reviewer`. D11 and `docs/vocabularies/software.json` already agree, and the test applies the shipped file.

## DEV-18: `get` omits `relations` when a memory has none; graph and link field names
- Ref: design D14 (`get`, graph read), memory-mcp "Every CLI operation is an MCP tool"; `src/ops/read.rs` `MemoryWithLinks`, `src/ops/graph.rs` `GraphRequest`
- Planned: `MemoryWithLinks` gains `relations: {outgoing, incoming}`; request fields named like the CLI's long options.
- Implemented: `relations` is serialized only when it holds a relation (as `near_duplicates` is), so `get` output of memories without relations to things is unchanged. Each item is `{from, to, relation, role?, since?, until?, evidence?, created_at, entity: {id, key, name?}}`. `memi graph --relation R... --scope P...` map to the fields `relations` and `scopes`, as `list --scope` maps to `scopes`. The start node is the first item of `nodes`.
- Why: additions only, no change to existing response shapes or fixtures; plural names follow the existing precedent for repeatable options.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. `links` keeps its exact shape (owner decision), and omitting an empty `relations` follows the `near_duplicates` precedent; no spec requires `relations` when empty (the "present when empty" rule is for `neighbours`). Plural request fields match `list`'s `scopes` and memory-mcp's mapping of repeatable options. design D14 now names the graph request fields and says `relations` is omitted when empty.

## DEV-19: Relation write details: entity IDs as ends, add-only options, conflict on a hidden relation
- Ref: design D3, D12, D15; specs memory-graph "Relations connect memories and things", "Relations honour the scope policy"; `src/ops/relation.rs`
- Planned: an end is a memory ID or an entity string; identity `(from, to, relation, role)`; a relation in a disallowed scope is never disclosed.
- Implemented: (1) an end may also be a visible entity's ID (a UUID that is no memory); an unknown or invisible UUID fails `not_found` like an unknown memory. (2) `link remove` refuses `--since`, `--until` and `--evidence` with `invalid_argument`, and still refuses `derived_from` and `supersedes` as before. `--scope` is ignored when an end is a memory (D3). (3) Adding a relation between two entities that already exists in another scope fails with `conflict`; `details` hold the stored scope, `since`, `until` and visible `evidence` only when the stored relation's scope is allowed, otherwise they are empty. Removing a relation whose scope is not allowed returns `changed` false, as if it did not exist.
- Why: (1)(2) follow from the graph returning entity IDs and from validity and evidence belonging to an add. (3) Identity excludes the scope (D12), so a second row cannot be inserted; a restricted session that adds the same entity-to-entity relation as a hidden one learns only that it exists, never its scope or values.
- Contradicts a requirement or design decision: yes (point 3: the `conflict` itself discloses that a relation with those ends, relation and role exists in some scope the session may not read; D15 says a read never discloses anything about a disallowed scope)
- Status: resolved
- Ruling: (1) and (2) accepted: an entity ID is an entity end (spec "a memory ID or an entity at each end"), the graph returns entity IDs, and validity and evidence belong to an add; D12 now says so. (3) resolved, keeps the existing invariant: a relation's identity is now `(from, to, relation, role, scope)` (UNIQUE in `relations` includes `scope_id`, in `schema.sql` and `schema_v2.sql`). A relation with a memory end always has the memory's scope (D3), so only thing-to-thing relations can differ, and `link add`/`link remove` look up the relation only in the request's scope, which the policy has already allowed. A restricted session therefore gets the same results (`changed`, `conflict` with full details, `remove`) whether or not an equal relation exists in a hidden scope, and never touches it; the ambiguous `changed: false` on removing a hidden relation is gone, since hidden relations are never matched. Graph edges of typed relations carry `scope` (part of the identity) and are deduplicated with it, so an unrestricted session sees both. Owner behaviour is unchanged (relations between memories and things, roles, validity, evidence, reserved names). Amended: memory-graph "Relations connect memories and things" ("one per ends, relation, role and scope"), design D1, D12, D14, `docs/vocabularies.md`. Tests: `hidden_relation_does_not_change_a_write`, `equal_relations_in_two_scopes_are_two_edges` (tests/graph.rs). Schema 2 stores created by V1-V3 builds (test and rehearsal stores only; no real store is at schema 2) keep the old constraint.

## DEV-20: Export holds an `entity` record for every referenced entity, curated or not, with its ID
- Ref: design D18; memory-sync "Export writes portable JSONL"; tasks.md 13.1; `src/ops/transfer.rs` `entity_records`
- Planned: `entity` records for the curated entities referenced by the exported data, and every curated entity when no scope is given.
- Implemented: as planned, plus one record (`curated: false`, no name or aliases) for every uncurated entity the exported memories mention or the exported relations name. Every entity record carries its public `id`, and import creates a missing entity with that ID (refused with `entity_id_conflict` when the ID belongs to another entity). Import re-resolves stored memories after vocabulary, binding and alias records without pruning unreferenced uncurated entities (`entities::reindex_with(tx, false)`), so an entity record survives until its memories arrive in a later batch.
- Why: `get` and `graph` return entity IDs; without them an imported store gives different `get` and `graph` results from the exported one (task: identical `get`, `graph` and `vocab show` after a round trip).
- Contradicts a requirement or design decision: no (additive: the spec lists one record per curated entity and does not forbid others)
- Status: accepted
- Ruling: accepted. Additive to the spec's curated entity records, and needed for identical `get` and `graph` after a round trip. Review found that the non-pruning reindex left uncurated entities that nothing references after the import ended (entity records of refused memories, or whose memories never came), against D13. Fixed: the final batch carries `last` (CLI and inline import), and the server then runs `entities::prune_all`. Test `import_leaves_no_unreferenced_entities` also checks an ID kept across batches. D18 updated.

## DEV-21: Record shapes and order of format 2
- Ref: design D18; `src/ops/transfer.rs` `write_export`; `docs/export-format.md`
- Planned: records in order `vocabulary`, `binding`, `scope`, `entity`, `memory`, `version`, `relation`, `vectors`; a `vocabulary` record is the definition plus version.
- Implemented: `vocabulary` is `{definition, version, created_at, updated_at}` (the definition is nested because `Definition` refuses unknown fields); `binding` is `{vocabulary, pattern, created_at}`; `entity` is `{id, key, curated, name, aliases, description, metadata, created_at, updated_at}`; `relation` is `{from, to, relation, role?, since?, until?, evidence?, scope, created_at}`. Each memory is still followed by its own `version` and `vectors` records, as in format 1, and `relation` records come last, after every memory. Bindings are exported when they can match an allowed scope and, with `--scope`, match that scope; `evidence` is kept only when the evidence memory is in the export. Imported types and relations get `added_in` 1 (not exported, not shown anywhere). The export result counts `vocabularies`, `bindings`, `entities` and `relations` instead of `links`.
- Why: relations must follow every memory so their ends and evidence exist when a batch is applied; moving vectors after relations would need a second pass over the memories for no gain.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Relations still follow every memory, which is what D18's order is for. The per-memory `version`/`vectors`, the nested `definition`, `evidence` only when exported (D15 omits hidden evidence likewise), `added_in` 1 (internal, read only by `vocab apply`) and the renamed export counts contradict no requirement. D18 and the proposal's Impact updated.

## DEV-22: Import refusal rules, restricted sessions and cross-batch refusals
- Ref: design D8, D18; memory-sync "Import restores an export"; tasks.md 13.2; `src/ops/transfer/import.rs`, `src/cli.rs` import
- Planned: refused records listed in `rejected: [{record, id, rule, value, suggestion}]`, exit 3; same vocabulary rules as the write paths.
- Implemented: memory entities and relation ends, names and roles use the write paths' rules and names (`entity_untyped`, `relation_unknown`, ...). Other refusals have their own rules: `relation_reserved` (vocabulary defining, or relation record named, a reserved name; records named `supersedes`/`derived_from` are accepted between memories, as memi writes them, and refused with `relation_end_not_allowed` at an entity end), `end_rejected`, `end_not_found`, `evidence_rejected`, `evidence_not_found`, `scope_mismatch` (record scope differs from its memory's, D3), `alias_conflict`, `alias_invalid`, `entity_id_conflict`, `vocabulary_core`, `vocabulary_invalid` (value: the validation message), `vocabulary_not_found` (binding) and `permission_denied` (a restricted session's new vocabulary, binding or curated entity). A relation's `id` is its `from` end. Malformed records (JSON, IDs, timestamps, fields, validity order) still fail the batch with `invalid_argument`, as before. `ImportRequest` gains `rejected_memories` (the CLI and inline import pass the IDs refused by earlier batches), so relations in later batches get `end_rejected` and the refused memory's versions and vectors are dropped. `--on-conflict replace` also overwrites an existing relation's values. Import emits `vocabulary.changed` (action `import`/`bind`) and `entity.changed` (action `import`, ID only) events, and still no `link.*` events. Evidence must exist in the store (any state) and be allowed; a forgotten evidence memory is accepted, unlike `link add`.
- Why: the rules the write paths have no name for still need one in `rejected`; a refused memory in one batch must refuse its relations in the next; evidence state is not a vocabulary rule, and an export with `--include-forgotten` may legitimately cite a memory forgotten after the link.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted, with fixes. The extra rule names, `permission_denied` for restricted sessions, batch failure on malformed records (not a vocabulary violation, as before) and forgotten evidence contradict no requirement. Review fixed two D15 leaks. A restricted session could learn whether a hidden entity or binding exists (existing ones were skipped silently, absent ones refused). It could also curate an entity by sending `curated: false` with aliases. Now a binding or curated record (name, description, metadata or aliases) is refused unless it exists and is visible to the session. Test: `restricted_import_discloses_nothing_hidden`. `rejected_memories` and the new `last` are protocol request fields; both are now in the proposal's Impact, and D18 is updated.

## DEV-23: Browser fixture writes typed entities and defines its custom relations
- Ref: tasks.md 13.2 (e2e checks); `tests/ui_browser_fixture.rs`
- Planned: update the browser fixture's JSONL to format 2.
- Implemented: header version 2, `relation` records instead of `link` records, a `fixture` vocabulary (`monitors`, `runs_on`, `split_from`, memory to memory) bound to `*`, and its entity words written as core-typed entities (`person:alex`, `host:node1`, otherwise `project:<word>`), since import now refuses untyped entities and undefined relations.
- Why: without them import refuses most fixture memories and exits 3, and 21 e2e tests fail.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. This changes a test fixture only, and it follows from import refusing untyped entities and undefined relations (D8). tasks.md 13.2 already records it.

## DEV-24: `memi mcp` reads its profile from `MEMI_MCP_PROFILE`
- Ref: specs/memory-mcp "Sessions use profiles" (MODIFIED in this change); tasks.md 15.4; `src/cli.rs` `Cmd::Mcp`, `src/config.rs` `mcp_profile`; `docs/mcp.md`
- Planned: nothing; a session's profile is chosen by the URL path or by `memi mcp --profile` (default `default`).
- Implemented: `memi mcp` takes its profile from `--profile`, then the environment variable `MEMI_MCP_PROFILE` (read like the other `MEMI_*` variables in `src/config.rs`; an empty value counts as unset, like `MEMI_DB` and `MEMI_SOCKET`), then `default`. HTTP still selects by `/mcp/<name>`. The requirement is MODIFIED in the change's memory-mcp delta with every main scenario kept and one added, `Bridge profile from the environment` (test `bridge_profile_from_the_environment`). No per-agent profile machinery.
- Why: owner: "we can have any configuration and any set of tools for any agent. don't overengineer this. profile selection should be through env var or cli arg."
- Contradicts a requirement or design decision: no (the requirement is modified to match the owner's decision)
- Status: accepted
- Ruling: accepted (reviewer). It applies the owner's decision; the memory-mcp delta MODIFIES "Sessions use profiles" with every main scenario kept and the new one added, `docs/mcp.md` documents it, and `bridge_profile_from_the_environment` and `bridge_profile` pass. No other requirement or design decision names how `memi mcp` selects its profile.

## DEV-25: UI thing nodes, the thing-centred Graph and the detail's Things: implementation choices
- Ref: tasks.md 17.1; design D20; specs/memory-ui "Graph shows two hops within a cap", "Graph nodes show kind, state and availability", "Graph centres on a thing", "Detail lists a memory's things"; `web/ui/src/graph.ts`, `Graph.tsx`, `MemoryDetail.tsx`, `tests/ui_browser_fixture.rs`
- Planned: thing nodes and `mentions` edges in the memory-centred Graph, a thing-centred Graph and the detail's things; extend the browser fixture with entity and relation data; existing tests pass.
- Implemented: (1) Thing nodes are `<a class="graph-thing">` circles, not `.graph-node`, so the memory-node rules (kind fill, `data-kind`, scope/kind/state in the accessible name) and their tests stay as they are; a thing's node ID is its key and it links to `#graph/<type:key>` (only `%`, `/`, `?`, `#` and spaces escaped). Edges from every drawn record to drawn things (`mentions`, relations) are drawn; things are only added for the centre. The legend's `thing` swatch is a circle (`border-radius: 50%`), the one rounded glyph, since it stands for the circle node. (2) A thing centre is any `#graph/<centre>` that is not a memory ID; its unknown-thing line is `Could not load thing <key>: <server message>` (the message says `not found`). Its hops come from the returned edges; its key, name, aliases, description and counts are a `Thing` section at the top of the legend column. (3) The detail's `Things` section lists `mentions` (the stored entities) and relation groups (`relation`, `relation (incoming)`, as Links) with role and validity; the `Entities` row of the context rows is removed, since Things lists them. (4) Fixture: the two counted centres (`GRAPH_CAPPED`, `GRAPH_SMALL`) are given no entities so their node and edge counts stay memory-only; two `fleet:node5` probes carry the new data; the fixture vocabulary gains `pr`, `session` and `worked_on`; `entity set person:alex --name Alex` runs after the import. `detail_navigates_lineage_and_near_duplicates` now reads relation headings inside the Links section only.
- Why: (1) keeps the kept Graph scenarios and their tests unchanged in intent; (2)(3) are the smallest readings of the ADDED requirements; (4) random fixture entities would otherwise change the kept count scenarios.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted (reviewer). (1) Thing nodes are focusable links with the focus ring, circles labelled by name or key, as the MODIFIED "Graph nodes show kind, state and availability" asks; the circle legend swatch stands for that required shape. (2) The thing route and the plain-text not-found line meet the ADDED "Graph centres on a thing" and its "Unknown thing" scenario. (3) Removing the `Entities` context row contradicts no requirement: main memory-ui "Memory detail presents record context" lists scope, kind, state, pinned, importance, version, summary, text, source, metadata, links and near-duplicates, not entities, and the ADDED "Detail lists a memory's things" now lists them as links; only the archived add-memi-ui design sketch showed them as plain text, and that change is closed. design.md D20 records the move; `docs/ui.md` already does. (4) The fixture choices keep the kept count scenarios meaningful and add the data the new scenarios name. Scope policy: every thing shown comes from the memory's own `entities`, from `get`'s `relations` (server-filtered, D15) or from the `graph` read (visible nodes and edges only), so the UI discloses nothing the server does not.

## DEV-26: V7 is a universal store-copy rehearsal, not a check on the owner's data
- Ref: tasks.md group 18 (18.1, 18.2); design.md D21 (title, diagram, "Rehearsal"), "Decisions" 5; DEV-1, DEV-4
- Planned: 18.1 start the new server on a copy of the owner's store, apply the software and the owner's workspace vocabulary, bind, and record `check` for the owner; 18.2 alternatively import an export made by the new binary and check it. D21 was titled "Migration of the owner's store".
- Implemented: 18.1 is a documented rehearsal any user runs on a copy of their own store (`docs/vocabularies.md`, "Rehearsal on a copy"): `sqlite3 .backup` into a `mktemp -d` directory, every command through `env -i PATH="$PATH" MEMI_HOME="$rehearsal" memi ...` so no `MEMI_*` variable of the user's shell (`MEMI_DB`, `MEMI_SOCKET`, `MEMI_CONFIG`, ports, token) applies and no TCP listener opens, then the backup file, the migration counts in `state/server.log`, apply and bind of `software.json` and the user's own files, and `vocab check` saved to `check.json`. 18.2 is the test `store_copy_rehearsal_documented_example` (tests/server.rs), which runs that block as written on a synthetic schema 1 store from a shell with decoy `MEMI_HOME`, `MEMI_DB`, `MEMI_SOCKET`, `MEMI_CONFIG`, `MEMI_MCP_PORT`, `MEMI_UI_PORT`, `MEMI_MCP_TOKEN`, `MEMI_SCOPE` and `MEMI_START_SERVER`, and asserts the backup, the counts, the check items and that the source store and every decoy are untouched. The export path (old 18.2) is dropped. D21 is now "Migration of a user's store"; decision 5's V7 sentence, DEV-1's V7 sentence and tasks.md follow. The "Decided (owner)" attributions and decision 6's workspace-vocabulary text are kept.
- Why: owner: "main thing is don't make it specific to my workspace, make it universal."
- Contradicts a requirement or design decision: no (the design and tasks were changed to match the owner's decision)
- Status: accepted
- Ruling: owner decision, accepted. Reviewer: the doc block holds only placeholders and the user's own paths (`/path/to/memi.db`, `workspace.json`, `work:*`); `env -i` drops every `MEMI_*` override of `src/paths.rs` (`MEMI_DB`, `MEMI_CONFIG`, `MEMI_SOCKET` win over `MEMI_HOME`), and the test's decoys prove it. The reviewer added to the doc which binary runs the rehearsal (the new one, first on `PATH`) and how to get it without restarting the live server (install it, since the running server keeps the old binary until it restarts, or build it to a path); tasks.md 18.1 and D21 say so.

## DEV-27: `sqlite3` in the devShell and the package's check inputs
- Ref: tasks.md 18.1, 18.2; `flake.nix`
- Planned: copy the store in the test with `sqlite3 .backup` if `sqlite3` is in the devShell, otherwise with rusqlite's backup API.
- Implemented: `pkgs.sqlite` (the `sqlite3` shell) is added to the devShell `packages` and to the package's `nativeCheckInputs`, and the test runs the documented `sqlite3 "$store" ".backup ..."` itself, not rusqlite's backup API. The `sqlite3` on `PATH` before this change came from the host system, not from the devShell.
- Why: the test must perform exactly the documented steps, and the documented copy must be `sqlite3 .backup` (consistent while the user's server runs); a rusqlite copy would leave the documented command untested. `nativeCheckInputs` keeps the package's `cargo test` working in the Nix sandbox (not run here: no `nix build` in this task).
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted (reviewer). The test must run the documented command, and `pkgs.sqlite` provides `sqlite3` in both places. One `nix build --no-link -L .#default` was run: in the sandbox's check phase `store_copy_rehearsal_documented_example` passed, so `sqlite3` works there. The build still failed, on `failed_migration_leaves_the_store_unchanged` (tests/server.rs, from V1): it relies on the `MEMI_TEST_FAULT` hook but was not gated by `test-hooks`, which the package's `cargo test` does not enable, so `serve` never exited. The reviewer gated it with `#[cfg(feature = "test-hooks")]` like every other fault test; `cargo test --release` without features (as the check phase runs it) then passes locally, 0 failed. The sandbox build itself was not rerun after that fix. A later round reran `nix build --no-link -L .#default` once on this tree: the check phase passed with 0 failed in every test binary (server 23 passed), and the output path is valid and equals `nix eval .#default.outPath` of the tree.

## DEV-28: Neighbour summaries look up neighbour nodes in chunks of 500
- Ref: design.md D14 ("Neighbour summary", cost per page), D22 ("Neighbour summaries"); `src/ops/graph.rs` `neighbours`, `neighbour_nodes`
- Planned: a fixed number of queries per page: one grouped count query over the two relation indexes, one windowed query for the first five, one batched lookup of the neighbour nodes.
- Implemented (unchanged code, design text corrected): one relation query per direction reads every relation of the page's memories; counts and the first five are computed from those rows; the distinct neighbour memories and entities are looked up in chunks of 500 IDs, so a page costs `2 + ceil(M/500) + ceil(T/500)` queries (at most 4 while the page has fewer than 500 neighbour memories and 500 neighbour things; a hub with thousands of neighbours adds a few). D14 and D22 now say so. The doc comment of `neighbours` still says "a fixed number of queries per page"; it was not changed (no code change in this item).
- Why: SQLite limits bound parameters per statement; chunking keeps the lookup within it for hubs. The query count grows with a hub's distinct neighbours, never per memory.
- Contradicts a requirement or design decision: yes (D14/D22 promised a fixed number of queries per page; the design text is amended to the implemented bound)
- Status: accepted
- Ruling: accepted (reviewer). Correcting D14/D22 to the real query count was the V7 objective (a review leftover), and no requirement fixes the number of queries (memory-graph and memory-retrieval specs name none); the amended D14/D22 are the design decision now, and the code follows them. The reviewer fixed the stale doc comment of `neighbours` (`src/ops/graph.rs`), which now states one relation query per direction and node lookups in batches of 500.

## DEV-29: The memory-centred Graph can draw two circles for one thing
- Ref: design.md D20; specs/memory-ui "Graph shows two hops within a cap", "Graph nodes show kind, state and availability"; `web/ui/src/graph.ts` `thingsOf`, `graphModel`
- Planned: the memory-centred Graph draws the centre's things as circles, one per thing.
- Implemented: unchanged. A thing node's ID is the string the UI has: the memory's stored entity string for `mentions`, the relation's `entity.key` (canonical) for relations. A legacy memory whose stored string is a non-canonical spelling (`person:Alex`) and that also has a relation to the canonical key (`person:alex`) draws two circles. Not fixed here because the fix is not small and local: `get` returns the stored strings, not their canonical keys, so the UI cannot map `person:Alex` to `person:alex` itself (lowercasing would merge distinct keys of `exact` types such as `path:src/Main.rs` and `path:src/main.rs`).
- Options: (a) `get` returns the canonical key (or entity ID) of each stored entity string, e.g. an `entity_keys` list beside `entities`, and `thingsOf`/`graphModel` key thing nodes on it (server and UI change, additive response field); (b) the memory-centred Graph reads the centre's things through the `graph` read (depth 1), whose `mentions` edges already end at canonical entity nodes (one more read per centre); (c) accept it: it only affects legacy non-canonical strings, which `vocab check` lists with their canonical form, and goes away when they are fixed with `memi update --entity`.
- Why: no canonical mapping is available to the UI without a server change.
- Contradicts a requirement or design decision: no (no requirement names spelling variants; it is a visible defect for legacy data)
- Status: accepted
- Ruling: owner decision (c), accepted. Known limitation, no code change: only a legacy non-canonical stored string that also has a relation to its canonical thing draws a second circle; `vocab check` lists such strings with their canonical form, and fixing them with `memi update --entity` removes the duplicate. Reviewer: `docs/ui.md` (Graph, "Size") and D20 describe the centre's things as its mentioned entities and the other ends of its relations, which stays accurate, so neither is changed. (Earlier analysis: `thingsOf` in `web/ui/src/graph.ts` keys stored strings and relation keys as given, and the UI cannot canonicalise a stored string without the server.)

## DEV-30: `vocab check` gives untyped strings no entity suggestion
- Ref: specs/memory-vocabularies "Check lists stored violations" ("with scope, value, rule and closest valid form"); design.md D5 rule 1; `src/ops/vocab.rs` check; test `store_copy_rehearsal_documented_example`
- Planned: the closest valid form of an untyped `x` is the visible entity whose key or alias equals `x` ignoring case (D5 rule 1); `check` lists the closest valid form.
- Implemented: found during V7, not changed. Writes apply rule 1 (`an_untyped_key_finds_its_entity`), but `check` resolves with the rules and aliases only, so `Node1` is listed as `entity_untyped` with no `suggestion` even when `host:node1` exists. The rehearsal test asserts the current behaviour (`Node1`, `entity_untyped`, no suggestion); the rehearsal doc says "where one exists".
- Why: fixing `check` is outside V7's items ("no extras"); recorded for the reviewer.
- Contradicts a requirement or design decision: yes (D5 rule 1 is not applied by `check`, whose requirement asks for the closest valid form)
- Status: resolved
- Ruling: resolved (reviewer). `check` (`src/ops/vocab.rs`) now applies D5 rule 1 through the write path's own `untyped_matches` (`src/store/entities.rs`, made `pub(crate)`): an `entity_untyped` item whose value matches exactly one entity visible under the session's policy gets it as `suggestion` (one lookup per distinct value). Narrowing checks (`collect` in `narrowing`) are unchanged. The rehearsal test now asserts `Node1` -> `host:node1`.

## DEV-31: The graph read queries per frontier node, not once per hop
- Ref: design.md D22 ("Graph: one batched query per hop and direction"); D14 "Graph read"; `src/ops/graph.rs` `Walk::edges`, `read`
- Planned: one batched query per hop and direction, at most 3 hops, capped at 100 nodes.
- Implemented (unchanged code, design text corrected): for each node of a hop's frontier, one relation query over both directions, one `mentions` query and, for a memory, one near-duplicate query; the other ends are looked up by ID, memory lookups cached for the read. The 100-node cap bounds the frontier, and the unit test `graph_of_a_10k_hub_is_bounded_and_deterministic` bounds a 10 000-neighbour hub.
- Why: found in the whole-change review: D22's sentence did not describe the code. Batching per hop would be a code change with no requirement behind it.
- Contradicts a requirement or design decision: yes (D22's cost sentence; no requirement in the specs names the graph read's query count)
- Status: accepted
- Ruling: accepted (whole-change reviewer). As in DEV-28, only the design's cost statement was wrong; memory-graph and memory-retrieval name no query count, the read stays capped at 100 nodes and 3 hops, and it records no usage. D22 now states the per-node queries.

## DEV-32: Archive also writes the new specs' Purpose and the README entry
- Ref: archive step (orchestrator instruction); `openspec/specs/memory-graph/spec.md`, `openspec/specs/memory-vocabularies/spec.md` `## Purpose`; `README.md` "Specification"
- Planned: archive the change with `openspec archive add-memi-vocabularies`, then `openspec validate --all --strict` passes.
- Implemented: `openspec archive` left the placeholder Purpose (`TBD - created by archiving change ...`) in the two new capabilities, which fails `--strict`; each now has a Purpose taken from the proposal's Capabilities list. `README.md` now names 12 capabilities (adds `memory-vocabularies`, `memory-graph`) and lists `2026-12-07-add-memi-vocabularies/` with the earlier archives, as the add-memi-graph-view archive did.
- Why: strict validation requires a written Purpose; the README's capability count and archive list would otherwise be wrong after the archive.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted (reviewer). Both Purposes restate the proposal's Capabilities entries and add no behaviour; `openspec validate --all --strict` passes 12 of 12. The README change follows the add-memi-graph-view archive. No requirement or decision is contradicted, and tasks.md has no archive task to update.
