# Tasks

The owner decided every item of design.md "Decisions" and approved the schema change (decision 1).
The specs and these tasks follow those decisions. Import reads only the current export format
(decision 5, DEV-4). `add-memi-graph-view` is archived, so milestone V6 is not blocked (design
D20).

**Conventions:**
- Each milestone is usable on its own and is reviewed before the next starts.
- Scenario labels are `<capability> / <scenario title>`, from the delta specs. Each new scenario has
  one primary test, named after the scenario in snake_case, in the file the task gives. Scenarios
  kept inside MODIFIED requirements keep their existing tests, which must still pass.
- Tests run against their own `memi serve`, started by `TestServer` (`tests/support/server.rs`) in a
  temporary `MEMI_HOME` with ephemeral ports, with the fake embedding server
  (`tests/support/fake_embedder.rs`) where embeddings are needed. They never touch a real memi
  home, server, socket, port or store, and never the owner's store.
- Schema 1 fixtures are built from a frozen copy of today's schema, `tests/support/schema_v1.sql`,
  never from a real store.
- New test files: `tests/vocab.rs` (memory-vocabularies) and `tests/graph.rs` (memory-graph).
- Run commands inside the Nix devShell (`nix develop -c <command>`), each bounded with
  `timeout -k 10 <secs>`. Do not run `nix build` or `nix flake check`.
- Until V5, the expected default-profile tool count in `tests/mcp.rs` follows the tools added so far
  (18 after V1, 19 after V3), and `profile_hides_a_tool` one less.
- When ticking a task, record under it the commands run and their pass and fail counts.

# Milestone V0: Fixes from real use

Usable on its own: the six defects found on the live store are fixed on schema 1, with no schema
change (design "V0. Fixes from real use"). Fixtures use placeholder scopes only.

## 0. Fixes

- [x] 0.1 `list` takes `scopes` (`ListRequest` in `src/ops/read.rs`, CLI repeatable `--scope`,
  `memory_list`), resolved through `ScopeSelection` like recall; a `scope` field is refused naming
  `scopes`, with no alias (design V0.1). Tests in `tests/records.rs`:
  - `memory-records / List takes the union of several scopes`
  - `memory-records / Single scope field is refused`

  Verify: the modified `memory-records / Patterns work over MCP` and the existing
  `memory-records / Unconsolidated memories, oldest first`,
  `memory-records / Cursor pages through results`, `memory-records / Prefix pattern in recall`,
  `memory-records / Pattern combined with a literal scope`, `memory-records / Pattern in list and stats`,
  `memory-records / Pattern in context and similar` and `memory-records / Pattern that matches nothing`
  pass; update `memory-mcp / Parity check` fixtures if they send `scope` to `memory_list`.

  Run: `nix develop -c cargo test --features test-hooks --test records` 66 passed, 0 failed;
  `--test mcp` (incl. `patterns_work_over_mcp`, `parity_check`) 52 passed, 0 failed. Tests:
  `list_takes_the_union_of_several_scopes`, `single_scope_field_is_refused`. Parity fixtures send no
  `scope` to `memory_list`; unchanged.

- [x] 0.2 Supersede inherits every field the call does not set except `expires_at`, and derives the
  summary from the new text unless given (`src/ops/changes.rs`, design V0.2). Test in
  `tests/records.rs`:
  - `memory-records / Replacement inherits unset fields`

  Verify: the existing `memory-records / Fact is corrected` and
  `memory-records / Superseded memory cannot be superseded again` pass.
  `memory-records / Supersede keeps legacy entities` is tested in V2 (task 6.1).

  Run: `--test records` 66 passed, 0 failed (`replacement_inherits_unset_fields`,
  `fact_is_corrected`, `superseded_memory_cannot_be_superseded_again`). See DEV-7.

- [x] 0.3 `searched_scopes` and `warnings` on `list`, `recall` and `context` results, the
  `default_scopes_empty` warning, and their lines in the text rendering (`src/render.rs`)
  (design V0.3). Tests in `tests/records.rs`:
  - `memory-records / Searched scopes are reported`
  - `memory-records / Empty default scopes warn`

  Verify: the modified `memory-mcp / Recall rows carry scope and kind` and
  `memory-cli / Text rendering of a list` (now ending with the `searched:` line), and the existing
  `memory-cli / Text rendering of a recall` and `memory-mcp / Prompts show the same rows` pass;
  update the text paragraph of `docs/mcp.md`.

  Run: `--test records` 66 passed (`searched_scopes_are_reported`, `empty_default_scopes_warn`);
  `--test cli` 41 passed; `--test mcp` 52 passed; all 0 failed. See DEV-8.

- [x] 0.4 Recall relevance divided by the most the signals that ran can reach, the semantic term
  scaled by similarity, and `parts` on every result (`src/retrieval.rs`, design V0.4). Tests in
  `tests/retrieval.rs`:
  - `memory-retrieval / Every result carries its score parts`
  - `memory-retrieval / Unrelated query scores clearly lower` (fake embedder)

  Verify: the existing `memory-retrieval / Importance breaks a relevance tie`,
  `memory-retrieval / Irrelevant important memory is not recalled`, `memory-retrieval / Result shape`
  and `memory-retrieval / Limit out of range` pass; update `docs/retrieval.md`.

  Run: `--test retrieval` 48 passed, 0 failed (`every_result_carries_its_score_parts`,
  `unrelated_query_scores_clearly_lower`).

- [x] 0.5 Literal tokens in the keyword signal: a count of literal query tokens found in the
  candidates' summary and text, ordering keyword candidates before bm25; no change to the FTS table
  or tokenizer (design V0.5). Test in `tests/retrieval.rs`:
  - `memory-retrieval / Literal tokens rank first`

  Verify: the existing `memory-retrieval / Inflections match` and
  `memory-retrieval / Operator words are plain text` pass.

  Run: `--test retrieval` 48 passed, 0 failed (`literal_tokens_rank_first`; it fails with the
  literal count disabled).

- [x] 0.6 `scopes` lists only scopes with a live memory unless `all` (`--all`, `memory_scopes`
  input `all`); the UI picker reads its folded row with `all` (`web/ui`) (design V0.6). Test in
  `tests/records.rs`:
  - `memory-records / Scope without live memories is hidden`

  Verify: the modified `memory-records / Forgotten-only scope is hidden` (now with `--all`), the
  existing `memory-records / Prefix filter`, `memory-ui / UI honors the existing scope policy`, the
  MCP resource tests in `tests/mcp.rs`, and in `web/ui/e2e` `memory-ui / Picker filters and groups
  scopes`, `memory-ui / Group selection sends a pattern` and `memory-ui / Overview groups scopes by
  prefix` pass; update the `memory_scopes` sentence of `skills/memi/SKILL.md` and the `scopes`
  paragraph of `docs/records.md`.

  Run: `--test records` 66 passed (`scope_without_live_memories_is_hidden`,
  `forgotten_only_scope_is_hidden`, `prefix_filter`); `--test mcp` 52 passed;
  `--test ui_api`/`ui_listener` passed; `npm --prefix web/ui run test` 119 passed;
  `npm --prefix web/ui run test:e2e` 35 passed, 0 failed. See DEV-9.

## 0b. Docs and checks (V0)

- [x] 0.7 Document the `memi exec --in` batch format (one CLI command per line, shell-quoted,
  without `memi`; blank lines and `#` comments skipped; NDJSON results) in `memi exec --help` and
  `docs/records.md`, with one batch-remember example; add a docs test in `tests/docs.rs` that runs
  the example against a test server. State in `memi update --help` and `docs/records.md` that
  `--entity` and `--topic` replace the whole list.

  Run: `nix develop -c cargo test --features test-hooks --test docs` 10 passed, 0 failed
  (`batch_remember_documented_example` runs the example and checks `memi exec --help`).
- [x] 0.8 Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --features test-hooks`, the UI vitest and Playwright suites and
  `openspec validate add-memi-vocabularies --strict`. Review V0.

  Run (all inside `nix develop -c`, bounded): `cargo fmt --check` ok; `cargo clippy --all-targets
  -- -D warnings` ok, and with `--features test-hooks` ok; `cargo test --features test-hooks` 406
  passed, 0 failed, 5 ignored; `cargo test --no-default-features --target-dir
  target/no-default-features --test ui_build` 3 passed; `--test ui_build_support` 6 passed;
  `npm --prefix web/ui run test` 119 passed; `npm --prefix web/ui run test:e2e` 35 passed;
  `openspec validate add-memi-vocabularies --strict` valid. Review of V0 is the reviewer's.

# Milestone V1: Schema 2, vocabularies, bindings and check

Usable on its own: the store is at schema 2, the owner can define, bind, show and check
vocabularies. Writes are not yet checked against them.

## 1. Store migration

- [x] 1.1 Add a versioned step list to `Store::open` (`src/store.rs`) and the schema 2 tables and
  indexes to `src/store/schema.sql` (design D1, D21, D22). Before the `1 -> 2` step, write the
  `VACUUM INTO` backup; in one transaction move `links` rows into `relations` (D2), re-normalize
  `memory_terms` entity rows to lowercase, set `user_version` 2; log the counts. Route every link
  read and write (`src/ops/read.rs`, `src/ops/changes.rs`, `src/ops/retention.rs`, consolidate,
  supersede, import, export) through `relations` with unchanged results. Freeze
  `tests/support/schema_v1.sql`. Tests in `tests/server.rs`:
  - `memory-server / Schema 1 store is migrated with a backup` (the entity part is asserted from
    V2 on; in V1 assert the backup, memories and link)
  - `memory-server / Failed migration leaves the store unchanged` (fault injected through the
    `test-hooks` feature)

  Test in `tests/records.rs`:
  - `memory-records / Link keeps its shape after the migration`

  Verify: the new tests and the existing `memory-server / Newer store is refused`,
  `memory-records / Link appears on both ends`, `memory-records / Reserved relation is refused`,
  `memory-sync / Export round-trips through import` and all of `tests/retention.rs` pass.

  Run: `nix develop -c cargo test --features test-hooks --test server --test records --test
  retention --test sync --lib`: server 21, records 67, retention 10, sync 22, lib 23 passed, 0
  failed. Tests: `schema_1_store_is_migrated_with_a_backup` (also starts twice: no second backup,
  data unchanged), `failed_migration_leaves_the_store_unchanged` (`MEMI_TEST_FAULT=
  fail_migration:2`: exit 2, same bytes, schema 1, backup kept; a later start migrates),
  `fresh_store_starts_at_schema_2`, `link_keeps_its_shape_after_the_migration`, unit
  `migrated_schema_equals_fresh_schema`; existing `newer_store_is_refused`,
  `link_appears_on_both_ends`, `reserved_relation_is_refused`,
  `export_round_trips_through_import` pass. See DEV-10, DEV-11.

## 2. Vocabularies and bindings

- [x] 2.1 Vocabulary model, validation and the built-in core (design D6): names, anchored
  patterns compiled with the `regex` crate (new dependency), case rules, examples, ends, roles,
  inverse labels, store-wide unique names, reserved relation names. Core as a constant in code.
  Tests in `tests/vocab.rs`:
  - `memory-vocabularies / A duplicate name across vocabularies is refused`
  - `memory-vocabularies / An example that breaks its type is refused`
  - `memory-vocabularies / Core cannot be changed`

  Run: `--test vocab` 14 passed, 0 failed (`a_duplicate_name_across_vocabularies_is_refused`,
  `an_example_that_breaks_its_type_is_refused`, `core_cannot_be_changed`); `--lib` 26 passed
  (`vocab::tests` resolver, core and pattern units). Model in `src/vocab.rs`; `regex` added.

- [x] 2.2 Admin operations `vocab.apply`, `vocab.add_type`, `vocab.add_relation`, `vocab.bind`,
  `vocab.unbind` (catalog, CLI `memi vocab ...` with `--in` read by the CLI, Admin tool
  `memory_vocab_admin`, tool description, protocol parity fixtures), versions and history, no-ops
  and `conflict`, the unrestricted-policy rule, read-only mode, `vocabulary.changed` events
  (design D7, D10, D16, D19). Tests in `tests/vocab.rs`:
  - `memory-vocabularies / A vocabulary is applied and shown`
  - `memory-vocabularies / Additive change bumps the version`
  - `memory-vocabularies / Restricted session cannot change vocabularies`

  Test in `tests/mcp.rs`:
  - `memory-vocabularies / Agents cannot extend a vocabulary`

  Test in `tests/cli.rs`:
  - `memory-cli / Vocabulary file is read by the CLI`

  Verify: the tests, `memory-mcp / Parity check`, `memory-mcp / Tools describe themselves`,
  `memory-cli / Sync from another directory` and `memory-cli / Export file is written by the CLI`
  pass.

  Run: `--test vocab` 14 passed (`a_vocabulary_is_applied_and_shown` incl. the
  `vocabulary.changed` event, `additive_change_bumps_the_version` incl. `conflict`,
  `restricted_session_cannot_change_vocabularies`, plus
  `vocabulary_changes_in_read_only_mode_are_refused`); `--test mcp` 54 passed
  (`agents_cannot_extend_a_vocabulary`, `parity_check`, `tools_describe_themselves`); `--test cli`
  42 passed (`vocabulary_file_is_read_by_the_cli`, `sync_from_another_directory`,
  `export_file_is_written_by_the_cli`); `--test protocol` 8 passed (parity fixtures for all eight
  `vocab.*` methods). All 0 failed. Default counts 17 -> 18 in `tests/mcp.rs` and
  `tests/lifecycle.rs:222` (`restart_keeps_options`, not listed in D19); `memory_vocab` added to
  the read-only list of `read_only_tools_for_plan_modes`.

- [x] 2.3 Reads `vocab.show`, `vocab.list` (Agent tool `memory_vocab`, CLI `memi vocab show|list`)
  (design D14). Split the `vocab` group into two tools in the parity test. Tests in
  `tests/vocab.rs`:
  - `memory-vocabularies / Show returns the union for a scope`
  - `memory-vocabularies / List shows bindings and versions`

  Test in `tests/mcp.rs`:
  - `memory-mcp / Split groups map to two tools`

  Run: `--test vocab` (`show_returns_the_union_for_a_scope`, `list_shows_bindings_and_versions`)
  and `--test mcp` (`split_groups_map_to_two_tools`) pass, 0 failed. The split needs no parity
  test code: `parity_check` derives tools from the catalog, so `memory_vocab` and
  `memory_vocab_admin` are two tools.

## 3. Check and narrowing

- [x] 3.1 The resolver (design D4, D5) as a pure function over the rules in effect, used by `check`
  now and by writes in V2; `vocab.check` (action `check` of `memory_vocab`) with `--name`,
  `--scope`, `limit`, the policy filter (design D9, D15). Tests in `tests/vocab.rs`:
  - `memory-vocabularies / Check lists legacy strings`
  - `memory-vocabularies / Check tries a binding first`
  - `memory-vocabularies / Check reads only allowed scopes`

  Run: `--test vocab` (`check_lists_legacy_strings`, `check_tries_a_binding_first`,
  `check_reads_only_allowed_scopes`) pass, 0 failed. Resolver `Rules::resolve` and
  `check_relation` in `src/vocab.rs`; `collect` in `src/ops/vocab.rs`. The untyped suggestion
  (D5 rule 1) needs entities and comes with V2.

- [x] 3.2 Narrowing checks for apply and unbind, in the change's transaction, with `invalid_state`
  and `details.violations` (design D10). Tests in `tests/vocab.rs`:
  - `memory-vocabularies / Unbind refused while in use`
  - `memory-vocabularies / Unused type can be removed`

  Run: `--test vocab` (`unbind_refused_while_in_use`, `unused_type_can_be_removed`, which also
  refuses removing a type in use) pass, 0 failed. See DEV-12. Review added
  `narrowing_refuses_a_listed_item_that_breaks_anew` (the comparison includes the rule) and
  `restricted_reads_hide_disallowed_bindings` (DEV-13).

## 4. Docs and checks (V1)

- [x] 4.1 Document vocabularies, bindings, check and the migration (one-way door, backup, rollback,
  rehearsal on a copy) in `docs/records.md` and a new `docs/vocabularies.md`; add
  `docs/vocabularies/software.json` (design D11) and a docs test in `tests/docs.rs` that applies it
  to a test server. Verify: `cargo test --features test-hooks --test docs` passes.

  Run: `--test docs` 11 passed, 0 failed (`software_vocabulary_documented_example` runs the
  "Defining and binding" block of `docs/vocabularies.md` with `docs/vocabularies/software.json`).
  Also `docs/events.md`, `docs/mcp.md` (18 agent tools), `docs/export-format.md` (schema 2),
  README link.
- [x] 4.2 Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --features test-hooks` and `openspec validate add-memi-vocabularies --strict`. Review
  V1.

  Run (inside `nix develop -c`, bounded): `cargo fmt --check` ok; `cargo clippy --all-targets --
  -D warnings` ok, and with `--features test-hooks` ok; `cargo test --features test-hooks
  --no-fail-fast` 432 passed, 0 failed, 5 ignored; `cargo test --no-default-features --target-dir
  target/no-default-features --test ui_build` 3 passed; `npm --prefix web/ui run test` 119
  passed; `npm --prefix web/ui run test:e2e` 35 passed (the browser fixture's export header is
  now schema 2); `openspec validate add-memi-vocabularies --strict` valid. Review of V1 is the
  reviewer's.

# Milestone V2: Entities as nodes and enforcement on every write path

Usable on its own: every entity written is checked and canonical, things exist as nodes with
aliases, filters match keys and aliases.

## 5. Entities

- [x] 5.1 Entity rows, `memory_entities`, creation on write, alias resolution, removal of
  unreferenced uncurated entities, all inside `write_index` (`src/store/records.rs`) so every
  writer of `entities_json` follows; re-resolution on apply, bind and alias changes; migration
  backfill under core (design D13, D21). Tests in `tests/graph.rs`:
  - `memory-graph / One entity across scopes`
  - `memory-graph / First write creates the entity`
  - `memory-graph / Alias resolves to the canonical key`
  - `memory-graph / Unreferenced entity is removed`

  Extend `memory-server / Schema 1 store is migrated with a backup` in `tests/server.rs` with the
  entity assertion.

  Run: `nix develop -c cargo test --features test-hooks --test graph --test server`: graph 5
  passed (`one_entity_across_scopes`, `first_write_creates_the_entity`,
  `alias_resolves_to_the_canonical_key`, `unreferenced_entity_is_removed`,
  `binding_re_resolves_stored_strings`), server 23 passed (`schema_1_store_is_migrated_with_a_backup`
  with the entity part, `schema_2_store_without_entities_is_backfilled_once`, removed later with
  the open-time backfill, owner decision, DEV-14); 0 failed. Full
  `cargo test --features test-hooks --no-fail-fast` 442 passed, 0 failed, 5 ignored. See DEV-14,
  DEV-15, DEV-16. Review added unit `whole_store_reindex_of_10k_memories_is_bounded` (DEV-15) and
  `removing_an_aliased_unreferenced_entity_deletes_it` in `tests/graph.rs` (fix in `entity remove`).

- [x] 5.2 The `entity` group as one Admin tool `memory_entity` (CLI `memi entity ...`, like
  `memory_embeddings`): changes `entity.add|set|alias|unalias|remove` with `entity.changed` events
  and read-only mode, and reads `entity.list|show` with visibility and counts (design D13, D15,
  D16, D19).
  Tests in `tests/graph.rs`:
  - `memory-graph / Alias makes a short ID findable`
  - `memory-graph / Conflicting alias is refused`
  - `memory-graph / Match finds an entity by alias`
  - `memory-graph / Entity counts honour the policy`
  - `memory-graph / Entity from a disallowed scope stays hidden`

  Tests in `tests/events.rs`:
  - `memory-events / Vocabulary and entity events`

  Test in `tests/records.rs`:
  - `memory-records / Vocabulary and entity changes in read-only mode`

  Verify: the tests and the existing `memory-records / Remember in read-only mode` pass.

  Run: `nix develop -c cargo test --features test-hooks --test graph --test events --test
  records`: graph 15 passed (`alias_makes_a_short_id_findable`, `conflicting_alias_is_refused`,
  `match_finds_an_entity_by_alias` over `/mcp/admin` against `memi entity list --match LOCAL`,
  `entity_counts_honour_the_policy`, `entity_from_a_disallowed_scope_stays_hidden`), events 15
  passed (`vocabulary_and_entity_events`), records 70 passed
  (`vocabulary_and_entity_changes_in_read_only_mode`, `remember_in_read_only_mode`); 0 failed.

## 6. Enforcement

- [x] 6.1 Check entities on remember, update, supersede and consolidate with the resolver, before
  idempotency and duplicate lookups; errors with `details.violations` and
  `recovery.suggestions` (design D5, D8). Tests in `tests/vocab.rs`:
  - `memory-vocabularies / Core works in an unbound scope`
  - `memory-vocabularies / A binding applies to matching scopes only`
  - `memory-vocabularies / The union of bindings applies`
  - `memory-vocabularies / Case is normalized by the type's rule`
  - `memory-vocabularies / Untyped and broken entities are refused`
  - `memory-vocabularies / Every write refuses an unknown type`
  - `memory-vocabularies / Old data does not block other changes`
  - `memory-vocabularies / The closest valid form is suggested`
  - `memory-vocabularies / An untyped key finds its entity`
  - `memory-vocabularies / Suggestions disclose no disallowed scope`

  Test in `tests/protocol.rs`:
  - `memory-vocabularies / CLI and MCP report the same violation`

  Tests in `tests/records.rs`:
  - `memory-records / Entity outside the vocabulary is rejected`
  - `memory-records / Supersede keeps legacy entities`

  Verify: the tests and the existing `memory-records / Importance out of range`,
  `memory-records / Insight kind is reserved` and the remember, update, supersede and consolidate
  tests in `tests/records.rs` pass (fixtures that used free entity strings move to `type:key`).

  Run: `--test vocab` 26 passed (the ten tests named after the scenarios above, from
  `core_works_in_an_unbound_scope` to `suggestions_disclose_no_disallowed_scope`;
  `every_write_refuses_an_unknown_type` covers update, supersede, consolidate and
  `memory_remember`); `--test protocol` 9 passed (`cli_and_mcp_report_the_same_violation`);
  `--test records` 70 passed (`entity_outside_the_vocabulary_is_rejected`,
  `supersede_keeps_legacy_entities`, `importance_out_of_range`, `insight_kind_is_reserved`); all
  0 failed. Fixture moves: DEV-16.

- [x] 6.2 Sources sync: frontmatter entities through the resolver, a violating file skipped with an
  error diagnostic (design D8). Test in `tests/sync.rs`:
  - `memory-sync / Document with an invalid entity`

  Verify: the existing `memory-sync / One broken file`, `memory-sync / Unsupported importance` and
  `memory-sync / Broken file defers removals` tests pass.

  Run: `--test sync` 23 passed, 0 failed (`document_with_an_invalid_entity`, `one_broken_file`,
  `unsupported_importance`, `broken_file_defers_removals`).

## 7. Entity filters

- [x] 7.1 Entity filters through `memory_entities` and aliases, lowercase fallback without stemming,
  `entity_type` on list and recall, recall's structured signal (`src/retrieval.rs`) on the same
  match (design D14). Tests in `tests/graph.rs`:
  - `memory-graph / Short ID filter matches through an alias`
  - `memory-graph / Filters no longer stem keys`
  - `memory-graph / Entity type filter`

  Test in `tests/retrieval.rs`:
  - `memory-retrieval / Entity type filter in recall`

  Verify: the existing `memory-records / Inflected filter matches` and
  `memory-retrieval / Kind filter` pass.

  Since V1 (DEV-10) the entity rows, the `--entity` filter and recall's structured signal already
  compare lowercased values without stemming; this task adds the key and alias matching and
  `entity_type`.

  Run: `--test graph` 15 passed (`short_id_filter_matches_through_an_alias`,
  `filters_no_longer_stem_keys`, `entity_type_filter`); `--test retrieval` 49 passed
  (`entity_type_filter_in_recall`, `kind_filter`); `--test records` 70 passed
  (`inflected_filter_matches`); 0 failed. Fix in `src/retrieval.rs`: the structured signal now
  also runs when an entity filter is given, so `recall --entity session:01abcdef "x"` (a query
  with only stop words or one-letter words) returns the memory with `entity` in `matched_by`;
  before, it ran only on non-stop-word query terms and returned nothing.

- [x] 7.2 Recall reads query tokens as entities (`type:key`, alias, or a key without its type) and
  feeds memories mentioning them to the entity signal, independent of the FTS tokenizer (design
  V0, D14). Tests in `tests/graph.rs`:
  - `memory-graph / Query names an entity with or without its type`
  - `memory-graph / Query names an alias`

  Run: `--test graph` 15 passed, 0 failed (`query_names_an_entity_with_or_without_its_type`,
  `query_names_an_alias`).

## 8. Purge (entities)

- [x] 8.1 Purge removes `memory_entities` rows and unreferenced uncurated entities (design D17).
  Test in `tests/retention.rs`:
  - `memory-retention / Entity of a purged memory is gone`

  Verify: the existing `memory-retention / Vacuumed purge` and
  `memory-retention / Purged memory is gone everywhere` pass.

  Run: `--test retention` 11 passed, 0 failed (`entity_of_a_purged_memory_is_gone`, which also
  searches the `-wal` file, `vacuumed_purge`, `purged_memory_is_gone_everywhere`).

## 9. Docs and checks (V2)

- [x] 9.1 Document entities, aliases, curation, enforcement and the closest valid form in
  `docs/vocabularies.md` and `docs/records.md`. Run the full checks as in 4.2. Review V2.

  Docs: `docs/vocabularies.md` sections "Writing entities" and "Entities" (and the migration's
  entity backfill), `docs/records.md` "Vocabularies and schema 2". New docs test
  `entity_alias_documented_example` runs the "Entities" block.

  Run (inside `nix develop -c`, bounded): `cargo fmt --check` ok; `cargo clippy --all-targets --
  -D warnings` ok, and with `--features test-hooks` ok; `cargo test --features test-hooks
  --no-fail-fast` 471 passed, 0 failed, 5 ignored; `--test docs` 12 passed; `cargo test
  --no-default-features --target-dir target/no-default-features --test ui_build` 3 passed; `npm
  --prefix web/ui run test` 119 passed; `npm --prefix web/ui run test:e2e` 35 passed;
  `openspec validate add-memi-vocabularies --strict` valid. Review of V2 is the reviewer's.

# Milestone V3: Typed relations and the graph read

Usable on its own: relations join memories and things with validity, evidence and roles, and
agents can read a neighbourhood. The graph read is in this milestone because it is the only read
that shows a thing-to-thing relation.

## 10. Relations

- [x] 10.1 `link.add`/`link.remove` with entity ends, `role`, `since`, `until`, `evidence` and
  `scope`; relation scope (design D3); checks of relation, ends and role; identity and `conflict`;
  `link.added`/`link.removed` with entity IDs (design D12, D16). Tests in `tests/vocab.rs`:
  - `memory-vocabularies / Ends must be allowed`
  - `memory-vocabularies / Unknown relations and roles are refused`
  - `memory-vocabularies / A legacy relation can be removed`

  Tests in `tests/graph.rs`:
  - `memory-graph / Role qualifies a relation`
  - `memory-graph / Changed values conflict`
  - `memory-graph / Memory gets its relations to things`
  - `memory-graph / Work history is written and read back`

  Test in `tests/events.rs`:
  - `memory-events / No entity keys in events`

  Verify: the existing `memory-records / Link appears on both ends`,
  `memory-records / Reserved relation is refused`, `memory-records / Batch get reports missing IDs`,
  `memory-records / Single unknown ID is an error`,
  `memory-records / No-touch get works across surfaces`, `memory-events / No content in events`,
  `memory-events / Consolidation event` and `memory-events / Embedding completion` pass.

  Code: `src/ops/relation.rs` (write path, `get` relations), `LinkRequest` in `src/ops/changes.rs`,
  `memi link add|remove --role --since --until --evidence` (`--scope` for two entity ends).
  `docs/vocabularies/software.json` `worked_on` also ends at `memory` (DEV-17).
  Run: `--test vocab` 29 passed (`ends_must_be_allowed`, `unknown_relations_and_roles_are_refused`,
  `a_legacy_relation_can_be_removed`); `--test graph` 26 passed (`role_qualifies_a_relation`,
  `changed_values_conflict`, `memory_gets_its_relations_to_things`,
  `work_history_is_written_and_read_back`); `--test events` 16 passed (`no_entity_keys_in_events`,
  `no_content_in_events`, `consolidation_event`); `--test records` 70 passed; `--test mcp` 54 passed;
  `--test embedding` 33 passed; 0 failed each.

  Review (DEV-19): a relation's identity includes its scope (`UNIQUE` with `scope_id`), and
  `link add|remove` match only the relation in the request's allowed scope, so no result depends
  on a relation in a hidden scope. Tests `hidden_relation_does_not_change_a_write`,
  `equal_relations_in_two_scopes_are_two_edges` in `tests/graph.rs`.

- [x] 10.2 Purge deletes relations and clears evidence (design D17). Test in `tests/retention.rs`:
  - `memory-retention / Purge removes relations and evidence`

  Verify: the existing `memory-retention / Purge needs confirmation`,
  `memory-retention / Live memory cannot be purged` and `memory-retention / Purge by age` pass.

  Run: `--test retention` 12 passed, 0 failed (`purge_removes_relations_and_evidence`,
  `purge_needs_confirmation`, `live_memory_cannot_be_purged`, `purge_by_age`).

## 11. Graph read

- [x] 11.1 `graph` (Agent tool `memory_graph`, CLI `memi graph`): breadth-first, depth 1 to 3,
  relation and scope filters, `mentions` and `near_duplicate` edges, 100-node cap, `truncated`,
  no-touch, the policy (design D14, D15). Tests in `tests/graph.rs`:
  - `memory-graph / Thing-to-thing relation with validity and evidence`
  - `memory-graph / Hidden relation and evidence`
  - `memory-graph / Depth and relation filter`
  - `memory-graph / Graph start node carries the entity`
  - `memory-graph / Graph is capped`
  - `memory-graph / Graph of an invisible node`

  Test in `tests/usage.rs`:
  - `memory-graph / Graph records no usage`

  Code: `src/ops/graph.rs`; default tool count 19 (`tests/mcp.rs`, `tests/lifecycle.rs`
  `restart_keeps_options`), `profile_hides_a_tool` 18, `graph` parity fixture in `tests/protocol.rs`.
  Run: `--test graph` 26 passed (`thing_to_thing_relation_with_validity_and_evidence`,
  `hidden_relation_and_evidence`, `depth_and_relation_filter`, `graph_start_node_carries_the_entity`,
  `graph_is_capped`, `graph_of_an_invisible_node`); `--test usage` 6 passed
  (`graph_records_no_usage`); `--test protocol` 9 passed; `--test lifecycle` 16 passed; 0 failed each.

  Review: ties within a hop are broken by the edge, so the cap is deterministic; typed edges carry
  `scope`. Unit `graph_of_a_10k_hub_is_bounded_and_deterministic` (10 000 memories mentioning one
  entity, depth 3, about 1 s in a debug build).

## 12. Docs and checks (V3)

- [x] 12.1 Document relations, roles, validity, evidence and `memi graph` in
  `docs/vocabularies.md` and `docs/mcp.md`. Run the full checks as in 4.2. Review V3.

  Docs: `docs/vocabularies.md` sections "Relations" and "Graph", `docs/mcp.md` (19 agent tools,
  `relation:` lines of `get` text), `docs/records.md` links paragraph. New docs test
  `work_history_documented_example` runs the "Relations" block.

  Run (inside `nix develop -c`, bounded): `cargo fmt --check` ok; `cargo clippy --all-targets --
  -D warnings` ok, and with `--features test-hooks` ok; `cargo test --features test-hooks
  --no-fail-fast` 490 passed, 0 failed, 5 ignored; `--test docs` 13 passed; `cargo test
  --no-default-features --target-dir target/no-default-features --test ui_build` 3 passed; `npm
  --prefix web/ui run test` 119 passed; `npm --prefix web/ui run test:e2e` 35 passed;
  `openspec validate add-memi-vocabularies --strict` valid. Review of V3 is the reviewer's.

  Review re-run (inside `nix develop -c`, bounded): `cargo fmt --check` ok; clippy with and
  without `--features test-hooks` ok; `cargo test --features test-hooks --no-fail-fast` 493
  passed, 0 failed, 5 ignored; `--test docs` 13 passed; `ui_build` 3 passed; vitest 119 passed;
  Playwright 35 passed; `openspec validate add-memi-vocabularies --strict` valid.

# Milestone V4: Export format 2 and import

Usable on its own: stores move with their vocabularies, entities and relations. Only the current
export format imports; older exports are refused (decision 5).

## 13. Transfer

- [x] 13.1 Export format 2 records and header (design D18); since V1 the header already carries
  `schema` 2 with format `version` 1 (DEV-11), so this task bumps `version` to 2. Test in
  `tests/sync.rs`:
  - `memory-sync / Export holds vocabularies, entities and relations`

  Verify: the existing `memory-sync / Export round-trips through import` and
  `memory-sync / Export to standard output or a file` pass; update `docs/export-format.md` and its
  docs test.

  Run: `cargo test --features test-hooks --test sync` 28 passed (new
  `export_holds_vocabularies_entities_and_relations`, existing `export_round_trips_through_import`
  and `export_to_standard_output_or_a_file`); `--test docs` 13 passed
  (`handwritten_export_format_example` imports a format 2 relation); `--test protocol` 9 passed
  (`export_stream` sees a `relation` record). See DEV-20, DEV-21.

- [x] 13.2 Import of format 2 only (version 1 refused before writing, no format 1 code path),
  vocabulary, binding and entity records, per-record refusal with `rejected` and exit 3 (design D8,
  D18). Tests in `tests/sync.rs`:
  - `memory-sync / Older export format is refused`
  - `memory-sync / Violating records are refused`

  Verify: the existing `memory-sync / Re-import skips existing memories` passes. Run the full
  checks as in 4.2. Review V4.

  Follow-up from the V3 review: import must refuse a vocabulary defining `supersedes`,
  `derived_from`, `mentions` or `near_duplicate`, and relation records named `mentions` or
  `near_duplicate`; relation records keep their scope, which is part of the identity (DEV-19).

  Run (inside `nix develop -c`, bounded): `cargo fmt --check` ok; `cargo clippy --all-targets --
  -D warnings` ok, and with `--features test-hooks` ok; `cargo test --features test-hooks
  --no-fail-fast` 498 passed, 0 failed, 5 ignored (`tests/sync.rs`: `older_export_format_is_refused`,
  `violating_records_are_refused`, `re_import_skips_existing_memories`, plus
  `reserved_relations_are_refused_on_import` and
  `stores_round_trip_with_vocabularies_entities_and_relations`, which compares `get`, `graph`,
  `vocab show`, `vocab list` and `entity show|list` across two stores); `cargo test
  --no-default-features --target-dir target/no-default-features --test ui_build` 3 passed; `npm
  --prefix web/ui run test` 119 passed; `npm --prefix web/ui run test:e2e` 35 passed (browser
  fixture now format 2, DEV-23); `openspec validate add-memi-vocabularies --strict` valid. See
  DEV-22. Review of V4 is the reviewer's.

  Review V4: the last import batch carries `last` and removes unreferenced uncurated entities
  (D13); restricted sessions get `permission_denied` for hidden bindings and entities as for
  absent ones, and for entity records with curated attributes (D15). New tests
  `import_leaves_no_unreferenced_entities` and `restricted_import_discloses_nothing_hidden`.
  `cargo test --features test-hooks --no-fail-fast` 500 passed, 0 failed, 5 ignored; `--test docs`
  13; `ui_build` 3; vitest 119; Playwright 35; fmt, clippy (with and without `test-hooks`) and
  `openspec validate --strict` ok. DEV-20 to DEV-23 accepted.

# Milestone V5: Reads for agents

Usable on its own: recall and list show neighbours, get text shows relations, the skill teaches
vocabularies, and the toolsets are final.

## 14. Neighbour summary

- [x] 14.1 `neighbours` on recall results and list items (`ListItem` wrapper), batched per page
  (design D14, D22). Tests in `tests/graph.rs`:
  - `memory-graph / Neighbour summary on recall and list`
  - `memory-graph / Neighbours honour the policy`

  Test in `tests/retrieval.rs`:
  - `memory-retrieval / Result without relations has empty neighbours`

  Verify: the existing `memory-retrieval / Result shape`, `memory-retrieval / Limit out of range`,
  `memory-mcp / Recall rows carry scope and kind` and the `tests/perf.rs` recall and list budgets
  pass; add a 10 000-memory neighbour and check case to `tests/perf.rs`.

  Code: `Neighbours` and `neighbours()` in `src/ops/graph.rs` (two relation queries per page,
  one per direction, then batched node lookups), `ListItem` in `src/ops/read.rs`, `neighbours` on
  `RecallMatch` in `src/retrieval.rs`; `role` is always present (`null` when unset), as in D14's
  example. `tests/sync.rs` `listed` drops `neighbours` before comparing with a `remember` result.
  Docs: `docs/vocabularies.md` "Graph", `docs/retrieval.md`.
  Run: `--test graph` 30 passed (`neighbour_summary_on_recall_and_list`,
  `neighbours_honour_the_policy`); `--test retrieval` 50 passed
  (`result_without_relations_has_empty_neighbours`, `result_shape`, `limit_out_of_range`); `--test
  mcp` passed (`recall_rows_carry_scope_and_kind`); `--test perf` new
  `neighbours_and_check_on_10k_memories` passed (10 000 memories, a hub with 9 999
  incoming relations: list of 100 about 0.14 s, recall of 100 about 0.08 s, `vocab check` about
  0.5 s in a debug build, each bounded at 5 s); `perf_smoke` stays ignored. 0 failed.
  Review: the new case is `#[ignore]`d with a reason, like every seeding test in `tests/perf.rs`
  (about 23 s, mostly the import); run it with `cargo test --features test-hooks --test perf --
  --ignored neighbours_and_check_on_10k_memories`: passed (list 0.11 s, recall 0.06 s, check
  0.44 s).

## 15. Text, skill and toolsets

- [x] 15.1 `get` text lines for relations (`src/render.rs`). Test in `tests/mcp.rs`:
  - `memory-mcp / Get text shows relations to things`

  Verify: the existing `memory-mcp / Get text shows the whole memory` and
  `memory-mcp / Get text lists missing IDs` pass.

  The `relation:` lines were already rendered since V3 (task 12.1); this task adds the test.
  Run: `--test mcp -- get_text` 3 passed, 0 failed (`get_text_shows_relations_to_things`, with
  `docs/vocabularies/software.json` bound to the scope).

- [x] 15.2 Skill text in `skills/memi/SKILL.md` (design D14). Test in `tests/mcp.rs`:
  - `memory-mcp / Skill explains vocabularies`

  Verify: the existing `memory-mcp / Skill listing` passes.

  Run: `--test mcp` 58 passed, 0 failed (`skill_explains_vocabularies`, `skill_listing`).

- [x] 15.3 Final toolsets and annotations (design D19). Tests in `tests/mcp.rs`:
  - `memory-mcp / Vocabulary and entity changes are admin tools`
  - `memory-mcp / Admin tool annotations`

  Verify: the modified `memory-mcp / Default toolset` (19) and
  `memory-mcp / Read-only tools for plan modes` tests and the existing `memory-mcp / All tools`,
  `memory-mcp / Parity check` and `memory-mcp / Same result as the CLI` pass. Run the full checks
  as in 4.2. Review V5.

  The toolsets and annotations were already final from V1 to V3 (19 default tools); this task
  adds the two tests. Run (inside `nix develop -c`, bounded): `--test mcp` 59 passed
  (`vocabulary_and_entity_changes_are_admin_tools`, `admin_tool_annotations`, `default_toolset`,
  `read_only_tools_for_plan_modes`, `all_tools`, `parity_check`, `same_result_as_the_cli`);
  `cargo fmt --check` ok; `cargo clippy --all-targets -- -D warnings` (`--target-dir
  target/default`) ok, and with `--features test-hooks` ok; `cargo test --features test-hooks
  --no-fail-fast` 509 passed, 0 failed, 5 ignored; `cargo test --no-default-features --target-dir
  target/no-default-features --test ui_build` 3 passed; `--test ui_build_support` 6 passed; `npm
  --prefix web/ui run test` 119 passed; `npm --prefix web/ui run test:e2e` 35 passed; `openspec
  validate add-memi-vocabularies --strict` valid. Review of V5 is the reviewer's.

- [x] 15.4 `memi mcp` reads its profile from `--profile`, then `MEMI_MCP_PROFILE`, then `default`
  (owner addition, DEV-24; `src/config.rs` `mcp_profile`, `docs/mcp.md`). Test in `tests/mcp.rs`:
  - `memory-mcp / Bridge profile from the environment`

  Verify: the existing `memory-mcp / Bridge profile` passes.

  Run: `--test mcp -- bridge` 3 passed, 0 failed (`bridge_profile_from_the_environment`,
  `bridge_profile`, `bridge_with_opt_in_start`).

# Milestone V6: Web UI

Not blocked: `add-memi-graph-view` is archived and its Graph requirements are in the main
memory-ui spec; this change modifies three of them (design D20). Follows that change's conventions: browser
fixture `tests/ui_browser_fixture.rs` (temporary `MEMI_HOME`, fake embedder, ephemeral ports),
Playwright in Chromium, and its screenshot gate (light and dark, 1440 and 1024 px).

## 16. UI reads

- [x] 16.1 Add `graph` to the UI allowlist (`src/ui.rs`). Test in `tests/ui_api.rs`:
  - `memory-ui / UI serves the graph read`

  Verify: the existing `memory-ui / Embedded page and catalog reads`,
  `memory-ui / UI refuses mutations` and `memory-ui / UI honors the existing scope policy` pass.

  Run: `cargo test --features test-hooks --test ui_api` 7 passed, 0 failed
  (`ui_serves_the_graph_read`: equals `memi graph <id> --depth 2`, usage unchanged after a flush,
  `vocab.bind`, `entity.set`, `entity.list` and `link.add` return 404 with `vocab list`, `entity
  list` and `get` unchanged; `embedded_page_and_catalog_reads`, `ui_refuses_mutations`,
  `ui_honors_the_existing_scope_policy`).

## 17. Graph and detail

- [x] 17.1 Thing nodes (circles) and `mentions` edges in the memory-centred Graph
  (`web/ui/src/graph.ts`, `Graph.tsx`), the thing-centred Graph and the detail's things (design
  D20). Extend the browser fixture with entity and relation data. Tests in
  `web/ui/e2e/graph.spec.ts`:
  - `memory-ui / Memory graph shows things`
  - `memory-ui / Thing-centred graph recentres`
  - `memory-ui / Unknown thing`

  Test in `web/ui/e2e/detail.spec.ts`:
  - `memory-ui / Detail opens a thing's graph`

  Verify: the scenarios kept in the modified Graph requirements,
  `memory-ui / Graph shows two hops and caps the rest`,
  `memory-ui / Graph reads leave usage unchanged`, `memory-ui / Graph edges follow the relation`,
  `memory-ui / Graph shows missing targets as unavailable` and
  `memory-ui / Graph kind colours match the Map`, every other existing `web/ui/e2e/graph.spec.ts`
  and `detail.spec.ts` test and the vitest suite pass; screenshots reviewed. Update `docs/ui.md`.
  Review V6.

  Code: `thingsOf`, `thingHref`, `thingModel` and circle ends in `web/ui/src/graph.ts`; thing nodes,
  `ThingGraph` and `ThingInfo` in `Graph.tsx`; `Things` section in `MemoryDetail.tsx`; CSS in
  `web/ui/index.css`. Fixture (`seed_graph`): the `fleet:node5` "Things probe" (entities
  `person:alex`, `host:node1`, `about` Alex, `related` to a memory; Alex named `Alex`) and "Release
  probe" (`pr:demo#1`, incoming `worked_on` operator from a session); `pr`, `session` and
  `worked_on` in the fixture vocabulary. See DEV-25.
  Run (inside `nix develop -c`, bounded): `npm --prefix web/ui run test:e2e` 39 passed
  (`memory_graph_shows_things`, `thing_centred_graph_recentres`, `unknown_thing`,
  `detail_opens_a_things_graph`, and every existing `graph.spec.ts` and `detail.spec.ts` test);
  `npm --prefix web/ui run test` 119 passed; `cargo test --features test-hooks --no-fail-fast` 510
  passed, 0 failed, 5 ignored (`--test docs` 13); `ui_build` 3, `ui_build_support` 6; `cargo fmt
  --check` ok; clippy with and without `test-hooks` ok; `openspec validate add-memi-vocabularies
  --strict` valid. Screenshots (light and dark, 1440 and 1024, `web/ui/artifacts/`):
  `graph-things-*`, `graph-thing-*`, `detail-things-*`, reviewed against D6 (flat surfaces, 1px
  rules, no shadows, gradients, badges or decorative icons; thing circles on `--surface` with a
  `--text` rim; plain-text error). Review of V6 is the reviewer's.
  Review: the thing centre's `Thing` rows now use the shared `Count` (zero counts muted, D6) and
  label/value definition rows with muted labels, like the detail's rows; e2e 39 passed and the
  `graph-thing-*` captures were retaken and reviewed.

# Milestone V7: Rollout verification

## 18. Store-copy rehearsal any user can run

Decided (owner): the rollout check is universal, not specific to one workspace (DEV-26). memi
documents a rehearsal that any user runs on a copy of their own store before restarting on the new
binary, and a test performs exactly those steps on a synthetic schema 1 store. No user's store,
socket, configuration or ports are read by the test; the rehearsal reads the user's store once, to
copy it.

- [x] 18.1 Rehearsal doc. `docs/vocabularies.md`, "Schema 2 migration", subsection "Rehearsal on a
  copy" (block marked `<!-- tested: rehearsal -->`): copy the store with
  `sqlite3 "$store" ".backup '$rehearsal/memi.db'"` into a `mktemp -d` directory; run every `memi`
  command through `rehearse() { env -i PATH="$PATH" MEMI_HOME="$rehearsal" memi "$@"; }`, so no
  `MEMI_*` variable of the user's shell (`MEMI_DB`, `MEMI_SOCKET`, `MEMI_CONFIG`, ports, token,
  scope) applies and, with no configuration file, no TCP listener is opened; `server start`; confirm
  the `memi.db.schema1-*.bak` copy and the `store migrated` log line with its counts in
  `$rehearsal/state/server.log`; apply and bind `docs/vocabularies/software.json` and the user's own
  vocabularies (example `workspace.json` bound to `work:*`); `vocab check --limit 1000` saved to
  `$rehearsal/check.json`, whose `total`, `counts` and items the user reads; `server stop`. The
  text says the new binary runs the rehearsal and how to get it without restarting the live
  server (install it, since the running server keeps the old binary until it restarts, or build it
  to a path put first on `PATH`), and explains why each step is safe and what to read.
  Test: `store_copy_rehearsal_documented_example` (tests/server.rs).
  `sqlite3` added to the devShell and the package's `nativeCheckInputs` (DEV-27).
- [x] 18.2 Rehearsal test. `store_copy_rehearsal_documented_example` builds a schema 1 store with
  `support::schema_v1` (placeholder data: `person:Alex`/`person:alex`, `mr:WebApp!61`/
  `mr:webapp!61`, untyped `Node1`, `host:node1`, `assignment:Demo-1` in `work:acme`, a `related`
  link and an unreachable link), writes the documented `software.json` and a synthetic
  `workspace.json`, and runs the documented block with `bash` (only the `store=` line replaced by
  the synthetic path) from a shell whose `MEMI_HOME`, `MEMI_DB`, `MEMI_SOCKET`, `MEMI_CONFIG` (a
  config enabling MCP and UI), `MEMI_MCP_PORT`, `MEMI_UI_PORT` (a port the test holds),
  `MEMI_MCP_TOKEN`, `MEMI_SCOPE` and `MEMI_START_SERVER` point at a decoy installation. It asserts:
  one backup at schema 1 beside the migrated copy; `relations_moved=1`, `relations_dropped=1`,
  `entities_created=2`, `strings_unresolved=4`; `check` `total` 4 with exactly the items
  `Node1` (`entity_untyped`, suggesting `host:node1` by D5 rule 1, DEV-30), `mr:WebApp!61`,
  `person:Alex` and
  `assignment:Demo-1` (`entity_not_canonical`, suggesting the lowercase key); the source store
  unchanged byte for byte; the decoy files, directory listing and socket untouched; nothing
  connected to the held port; the rehearsal server stopped.
- [x] 18.3 Final checks: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo clippy --all-targets --features test-hooks -- -D warnings`,
  `cargo test --features test-hooks`, the UI vitest and Playwright suites, and
  `openspec validate add-memi-vocabularies --strict`, with every scenario of this change covered by
  its named test.
  Run (inside `nix develop -c`, bounded, separate `--target-dir` per feature set): `cargo fmt
  --check` ok; clippy without and with `test-hooks` ok; `cargo test --features test-hooks
  --no-fail-fast` 510 passed, 0 failed, 6 ignored (`--test docs` 13, `--test server` 24 with
  `store_copy_rehearsal_documented_example`, `ui_build` 4, `ui_build_support` 6); `--test perf --
  --ignored` 2 passed (`perf_smoke`, `neighbours_and_check_on_10k_memories`); the four
  `tests/live.rs` tests stay ignored (they need a local embedding server); `npm --prefix web/ui run
  test` 119 passed; `npm --prefix web/ui run test:e2e` 39 passed; `openspec validate
  add-memi-vocabularies --strict` valid. Scenarios: 166 in the change's specs; 159 are named in
  this file, and the other 7 are kept main scenarios with their existing named tests, which pass
  (`text_rendering_of_a_get`, `configured_profile`, `profile_cannot_widen_the_policy`,
  `profile_hides_a_tool`, `output_schema_is_opt_in`, `recall_result`,
  `write_results_keep_their_one_line_text`).
  Review: `failed_migration_leaves_the_store_unchanged` is gated by `test-hooks` (it needs the
  fault hook; the package's check phase failed on it, DEV-27). Rerun after the review fixes: the
  same counts, plus `cargo test --release` without features (as the package's check phase runs
  it) 0 failed, `--test server` 23 there.
