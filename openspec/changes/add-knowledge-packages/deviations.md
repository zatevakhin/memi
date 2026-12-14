# Deviations

## DEV-1: Interim package read surface until `catalog` lands in change 2
- Ref: memory-vocabularies spec, A vocabulary is applied and shown, Agents can read the vocabulary in effect (REMOVED); tasks 1.1
- Planned: `memi catalog --package software` / `memi catalog --scope S` and `memory_catalog` with `check:true` replace vocabulary show, list and check.
- Implemented: change 2 owns the catalog command and its output. This branch keeps the three read operations under the package name: `memi package show|list|check` (control methods `package.show|list|check`) and one MCP read tool named `memory_catalog` with `action` show, list or check. Admin changes use the specified spelling: `memi package apply|bind|unbind` and admin `memory_package`. `show` reports `entities`, `relations`, `kinds` and `memory_types` for the scope in effect.
- Why: Cross-change policy: change 1 owns packages; change 2 owns the catalog and queries. A read surface is needed in between.
- Contradicts a requirement or design decision: yes
- Status: accepted
- Ruling: accepted. The proposal (Impact) assigns public command replacement and the catalog to simplify-knowledge-access, and both changes ship together; the interim `memi package show|list|check` and `memory_catalog` read surface is replaced by `catalog` there.

## DEV-2: Typed writes go through `remember` and `update` until `write` lands in change 2
- Ref: typed-memory spec (`memi write --in -`, `memory_write`); tasks 2.2, 2.3, 2.5
- Planned: One `write` command/tool takes `type`, `fields`, `id`, `expected_version`, `evidence` and `writes`.
- Implemented: The existing operations carry the same JSON: `remember` (CLI `memi remember [TEXT] --type T --fields JSON --evidence ID --authority --authority-locator --in FILE|-`, tool `memory_remember`) creates single records or an atomic `writes` envelope (response keeps the first item as `memory` and adds `items`); `update` (`--type`, `--fields`, `--evidence`, `--expected-version`, tool `memory_update`) patches. A `current` type with `on_match: patch` that matches on create patches the owner through the same code path as `update`. Scenarios that name `memi write`/`memory_write` run against these operations; change 2 completes the rename.
- Why: Cross-change policy: do not implement change 2's command cutover.
- Contradicts a requirement or design decision: yes
- Status: accepted
- Ruling: accepted. Same cross-change ownership as DEV-1: `write`/`memory_write` is change 2's command cutover. The typed behavior (type, fields, evidence, expected_version, writes batches, on_match patch) is implemented in the shared ops layer and exercised through `remember`/`update`; tasks.md 2.2 records that the `write` spelling completes with change 2.

## DEV-3: Validation status reflects stored issues, not the active definition at read time
- Ref: memory-vocabularies spec, New requirements do not invent facts; design decision 6; tasks 1.2
- Planned: Old records lacking a newly required field become `incomplete` without new versions; `package check` reports field diagnostics.
- Implemented: `validation` is computed from the issues stored at the last write. Adding a required field is allowed and creates no version, but older records still read `complete` until patched, and `package check` reports entity and relation diagnostics only. Missing-required issues are recomputed on every write.
- Why: Budget ended before a read-time check against the catalog was designed. Task 1.2 stays unticked.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: withdrawn as a deviation (no code change). This is not a departure from the plan for any ticked task but the unfinished part of task 1.2 (New requirements do not invent facts), which stays unticked; the plan is unchanged and the gap is recorded under 1.2 in tasks.md as remaining work for the next coder. Whole-change review: the gap was later closed (read-time validation against the active definition and `kind: field` items in `package check`, see DEV-13; tested by `tests/vocab.rs::new_requirements_do_not_invent_facts`) and task 1.2 is ticked; nothing remains open here.

## DEV-4: Core is built in code, using the package definition types
- Ref: memory-vocabularies spec, The core vocabulary applies to every scope; design decision 1
- Planned: Embed core as versioned data parsed by the same parser as local packages.
- Implemented: `vocab::core()` builds a `Definition` (the same struct, validator and catalog code as local packages) in Rust, now with the six kinds. It is not a JSON file.
- Why: The existing core was Rust code; moving it to a data file adds no behavior.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved. Core is now the embedded data file `src/core.json` in the package file format, parsed by `serde_json` into the same `Definition` as `memi package apply` reads (`vocab::core()`), then validated and cataloged like a local package; `core_definition_is_valid` asserts its six kinds, seven entity types and twelve relations.

## DEV-5: Identity enforcement outside the write path is the database index only
- Ref: typed-memory spec, Current identity is scoped and conflict-safe (reactivation, restore, import, expiry); tasks 2.3
- Planned: Every route to a live owner (restore, key completion, edit, import, reactivation, supersession) is refused with `conflict` and an explicit same-key replacement can transfer ownership.
- Implemented: Create, patch and key completion check for another live owner inside the store transaction and return `conflict` with the owner's ID, version and fields. A partial unique index (`memories_identity`, live records only) backs this up. Restore, reactivation, import and the explicit transfer are not yet routed through the check, so they would fail with a storage error instead of `conflict`. An expired owner releases its key lazily on the next lookup. Task 2.3 stays unticked.
- Why: Budget.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: withdrawn as a deviation (no code change). Routing restore, reactivation, import and explicit transfer through the identity check is the unfinished part of task 2.3, which stays unticked; recorded under 2.3 in tasks.md as remaining work. The implemented part (create, patch and key completion return `conflict`, backed by the `memories_identity` index) follows the plan. Whole-change review: restore, reactivation, import and transfer were later routed through the check (see DEV-11; tested by `tests/retention.rs::reactivation_cannot_claim_a_taken_key`, `an_explicit_same_key_replacement_transfers_ownership` and `tests/sync.rs::restore_does_not_reassign_an_identity`) and task 2.3 is ticked.

## DEV-6: Evidence and derived relations are stored but not yet exposed in reads
- Ref: typed-memory spec, Field mentions and derived relations follow their evidence, Evidence can be attached without consolidation; tasks 2.4
- Planned: `get`, `query`, `recall` and `graph` show evidence, support and derived relations with their supporting IDs.
- Implemented: Evidence is stored as `derived_from` relations with the captured source version, without marking the source consolidated. Valid entity fields add canonical mentions (explicit mentions are kept separately in `explicit_entities_json`). Derived relations are maintained atomically in `memory_projections`, one row per supporting memory. `get` shows evidence as incoming/outgoing links. Graph and retrieval do not read `memory_projections` yet; support and review states for typed records with evidence are not computed. Rendering (`rendered_text`) feeds FTS, snippet search and embedding inputs. Task 2.4 stays unticked.
- Why: Budget.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: withdrawn as a deviation (no code change). Exposing evidence support and `memory_projections` in get, query, recall and graph is the unfinished part of task 2.4, which stays unticked; recorded under 2.4 in tasks.md as remaining work. Whole-change review: the reads were later completed through `get`, `list`, `recall` and `graph` (see DEV-12; tested in `tests/graph.rs` and `tests/retrieval.rs`) and task 2.4 is ticked.

## DEV-7: Export format 4 carries packages and bindings only
- Ref: memory-sync spec, Export writes portable JSONL; tasks 3.1
- Planned: Format 4 / schema 4 carries typed fields, issues, evidence baselines, saved views and definition revisions, and import validates identities.
- Implemented: The header is version 4 / schema 4 and the vocabulary and binding records are named `package` and `binding` (with `package` in place of `vocabulary`; memory kinds, kinds, types and views of a package are exported inside the definition). Memory records do not yet carry `type`, `fields`, `issues`, rendering, authority or definition revision, so a typed record round-trips as untyped. Import does not apply the identity checks. Task 3.1 is not done.
- Why: Budget.
- Contradicts a requirement or design decision: yes
- Status: resolved
- Ruling: withdrawn as a deviation (no code change). Carrying typed fields, issues, rendering, authority, revisions and saved views in format 4, and identity checks on import, is task 3.1, which stays unticked; recorded under 3.1 in tasks.md. Until then a typed record exported from this branch round-trips as untyped, so this branch must not be released before 3.1. Whole-change review: task 3.1 was later completed (typed fields, validation, rendering inputs, authority, revisions and saved views in format 4, identity checks on import; see DEV-10; tested by `tests/sync.rs::typed_records_round_trip_through_export_and_import`) and is ticked.

## DEV-8: Starter-package scenarios are tested in `tests/typed.rs`
- Ref: tasks 1.4 (`tests/vocab.rs` and `tests/docs.rs`)
- Planned: Portable starter definitions, A person and an agent can participate and Reject ambiguous ownership in `tests/vocab.rs` and `tests/docs.rs`.
- Implemented: Reject ambiguous ownership is in `tests/vocab.rs` (`check_a_definition_before_use`); the starters scenarios are in the new `tests/typed.rs` (`starter_packages_apply_and_bind_together`), which applies `docs/packages/{software,personal,infrastructure,commitments}.json`. The documented software example is still exercised by `tests/docs.rs`. The starters carry no `views` (change 2).
- Why: The scenarios need typed writes, which live with the new typed tests.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. Test placement only; contradicts no requirement. tasks.md 1.4 and 2.1 now name `tests/typed.rs` (and `tests/records.rs` for Add meaning without a schema).

## DEV-9: Fresh-versus-migrated behaviour is checked for schema objects and one typed flow
- Ref: memory-server spec, Fresh and migrated behavior agree; tasks 1.3
- Planned: The same package, typed writes, corrections and evidence links on both stores agree in validation, identity conflicts, history, searches and graph reads.
- Implemented: `src/store/migrate.rs` compares the complete schema objects of a fresh store with stores upgraded from schemas 1, 2 and 3. `tests/server.rs` (`schema_3_upgrade_keeps_custom_vocabularies_and_untyped_records`) upgrades a schema 3 fixture with a customised vocabulary, a note with metadata resembling a type, a forgotten record and an insight, injects a failure in the last step, restarts, and then applies a package and writes a typed record on the migrated store. Conflict, history, search and graph parity for the same sequence on both stores is not asserted.
- Why: Budget.
- Contradicts a requirement or design decision: no
- Status: resolved
- Ruling: resolved. `tests/server.rs::fresh_and_migrated_typed_behaviour_agree` runs the same package, typed write with an invalid value, version-guarded correction, evidence link, identity conflict, history, keyword search and graph read on a fresh store and on a migrated schema 3 store and asserts identical observations.

## DEV-10: The memory type travels as `memory_type` in export format 4
- Ref: memory-sync spec, Export writes portable JSONL; tasks 3.1
- Planned: Memory records carry `type`, `fields`, `issues` and definition revisions.
- Implemented: Every export line already uses `type` as its record discriminator (`memory`, `version`, `relation`...), so a typed memory's own type is written as `memory_type` (null when untyped); the import reads it back into `type`. `fields`, `validation` (with its issues), `rendered_text`, `definition_revision`, `authority`, `authority_locator` and `explicit_entities` (the mentions that do not come from entity fields) keep their names. Version snapshots are full memory objects and keep `type`. `rendered_text`, the identity key, field mentions and projections are recomputed on import. `saved_view` records (`scope`, `name`, `definition`, `revision`, timestamps) are exported and imported; their management belongs to change 2.
- Why: A flattened `type` key cannot hold both the record kind and the memory type.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The memory-sync delta requires memory records to carry the type, fields, issues and definition revisions but fixes no key name, and every export line already uses `type` as its record discriminator; `docs/export-format.md` documents `memory_type`, and tasks.md 3.1 records it. Import now also resolves entity fields and `explicit_entities` under the rules of the scope (reviewer fix), so the file cannot carry mentions or field entities a write would refuse.

## DEV-11: Explicit same-key transfer is `supersede` with a typed replacement
- Ref: typed-memory spec, Reactivation cannot claim a taken key (an explicit same-key replacement can transfer ownership atomically); tasks 2.3
- Planned: Unspecified command; the spec only requires an atomic explicit replacement.
- Implemented: `supersede` (CLI `memi supersede ID TEXT --type T --fields JSON [--evidence ID]`, tool `memory_supersede`) accepts `type`, `fields` and `evidence`. The superseded record releases its key first and the typed replacement is written through the same code path as `remember`, in one transaction; a key held by any other live record still fails with `conflict` and nothing changes. Restore, reactivation, key completion, edit and import are refused with `conflict` when they would create a second live owner.
- Why: Supersession is the existing explicit replacement operation; change 2 owns any `write` spelling.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The typed-memory spec requires only that an explicit same-key replacement can transfer ownership atomically; `supersede` is the existing explicit replacement and the transfer runs in one store transaction (tasks.md 2.3 records it). Reviewer fix: a typed replacement now inherits the unset legacy fields (topics, connections, importance, pin, metadata, source, explicit mentions) like an untyped supersede, as `docs/records.md` promises for every supersede; `docs/packages.md` says so.

## DEV-12: Evidence support and derived relations are read through `get`, `list`, `recall` and `graph`
- Ref: typed-memory spec, Evidence can be attached without consolidation (`get`, `query` and `recall`); tasks 2.4
- Planned: `get`, `query` and `recall` expose evidence and support; `get` and `graph` label derived relations with supporting IDs.
- Implemented: `query` is change 2's command, so support is exposed by `get`, `list` (including `--needs-review`) and `recall`, and in briefings (affected records are left out and warned about). A typed record that cites evidence is judged like a derivative (same state, version and ancestry checks) without becoming an insight; a source edit that changes its text, summary, references or typed fields needs review. `get` shows `derived_relations` with supporting IDs; `graph` adds derived edges between entities with `supported_by`, limited to live records in selected, allowed scopes. The scenario that forgetting one claim removes only its support is tested in `tests/graph.rs` rather than `tests/retention.rs`.
- Why: Cross-change policy (see DEV-1, DEV-2); `query` completes in change 2.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. `query` is change 2's command (cross-change policy, as DEV-1 and DEV-2); the behavior is in the shared read layer and exercised through `get`, `list`, `recall` and `graph`. The test placement in `tests/graph.rs` is placement only. tasks.md 2.4 records the stand-ins.

## DEV-13: Field diagnostics are reported by `package check` but never refuse a change
- Ref: memory-vocabularies spec, New requirements do not invent facts, Check lists stored violations; tasks 1.2
- Planned: Validation uses the active definition; `package check` adds field diagnostics.
- Implemented: Validation is judged against the active definition when a typed memory is read (`get`, `list`, `recall`) and on every write; stored rejected inputs are kept as issues. `package check` reports `kind: field` items (`missing_required`, `invalid_value`, `unresolved_entity`, and `type_inactive` for a record whose type is no longer active) in addition to entity and relation items. The narrowing check that refuses a definition change does not count field items, so adding a required field is allowed.
- Why: Adding required fields must be allowed without rewriting records.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. The memory-vocabularies spec says adding required fields SHALL be allowed without rewriting records and validation SHALL use the active definition, and the removed check requirement asks to add field diagnostics; orphaning a type or field and in-use identity changes are still refused by the narrowing check. This follows the plan rather than departing from it; design decision 6 is unchanged.

## DEV-14: The formalization guide targets change 2's commands and is exercised through today's
- Ref: design.md Stage 2; typed-memory spec, Generic agent migration instructions, Promote a note without rewriting history; tasks 3.2
- Planned: The guide ships with the simplified interface (`memi catalog`, `memi query`, `memi write`); scenarios run in `tests/docs.rs` and `tests/records.rs`.
- Implemented: `docs/formalization.md` is written for `catalog`, `query` and `write` and ends with a table of stand-ins for this build (`package show`, `list`, `update --type` and `remember --in`). `tests/docs.rs::the_formalization_guide_works_on_two_unrelated_stores` follows the guide's steps on two unrelated disposable stores through the stand-ins (inventory over every cursor, version-guarded promotion with the original in history, a split with stable retry keys and a replay that creates nothing twice, and the report line). Promotion by ID is also covered in `tests/typed.rs` (DEV-8). The commands themselves (`--validation untyped` queries, `catalog --scopes`, `write`) can only be verified in change 2.
- Why: Cross-change policy (DEV-1, DEV-2): public command cutover is change 2's.
- Contradicts a requirement or design decision: no
- Status: accepted
- Ruling: accepted. design.md Stage 2 states the guide uses the proposed interface from change 2, so writing it for `catalog`, `query` and `write` follows the design; the stand-in table and `tests/docs.rs` exercise the same steps on two disposable stores in this build, and tasks.md 3.2 records that the commands themselves are verified in change 2.
