## 1. Definition model and upgrade

- [x] 1.1 Replace vocabulary administration with package parsing, validation, embedded core and scope union. In `tests/vocab.rs` cover A vocabulary is applied and shown, A duplicate name across vocabularies is refused, An example that breaks its type is refused, Core works in an unbound scope, Core cannot be changed, A binding applies to matching scopes only, The union of bindings applies and Check a definition before use.
  - Until change 2 adds `memi catalog`, the read side is `memi package show|list|check` and the `memory_catalog` tool (DEV-1); the `catalog` spelling of A vocabulary is applied and shown completes with change 2.
- [x] 1.2 Preserve revisions, policy and narrowing checks. Test Agents cannot extend a vocabulary, Additive change bumps the version, Restricted session cannot change vocabularies, Unbind refused while in use, Unused type can be removed and New requirements do not invent facts in `tests/vocab.rs` and `tests/mcp.rs`.
- [x] 1.3 Add schema 4 and backup rehearsal with isolated fixtures. Test An existing domain survives startup, One backup for the full chain, Upgrade failure is recoverable and Fresh and migrated behavior agree in `tests/server.rs` and `src/store/migrate.rs`.
- [x] 1.4 Convert the software example and supply minimal personal, commitments and infrastructure definitions. Exercise Portable starter definitions, A person and an agent can participate and Reject ambiguous ownership in `tests/vocab.rs` and `tests/docs.rs`.
  - The starter scenarios run in `tests/typed.rs` (DEV-8).

## 2. Shared writes and projections

- [x] 2.1 Open the kind registry and preserve untyped validation. Test Kind is stored and filterable, Add meaning without a schema, Fields are present on a fresh memory, State reflects the lifecycle, Importance out of range, Insight kind is reserved, Entity outside the vocabulary is rejected, Duplicate text is folded and Duplicates can be forced in `tests/records.rs`.
  - Fields are present on a fresh memory and kind promotion are also covered in `tests/typed.rs` (DEV-8).
- [x] 2.2 Implement typed writes and issue repair. Cover One promise in one call, Typo is not a new domain, Capture first and clarify later, A bad patch cannot erase good data, Clear an uncertain date and A bookmark is not a synchronized task in `tests/records.rs` and `tests/mcp.rs`.
  - Until change 2 adds `write`/`memory_write`, scenarios run through `remember`/`update` and their tools (DEV-2).
- [x] 2.3 Enforce behavior, key matching and concurrent updates. Test Two identical visits and a retry, Concurrent agents update a promise, Named patch resolves aliases, Safe default and competing writers and Reactivation cannot claim a taken key in `tests/records.rs`, `tests/retention.rs` and `tests/server.rs`.
  - Explicit same-key transfer is `supersede` with a typed replacement (DEV-11).
- [x] 2.4 Generate descriptions and maintain mentions and evidence. Exercise Capacity changes without rewriting prose, A record made only of fields, One changed job cannot erase another claim and Two claims share one conversation in `tests/embedding.rs`, `tests/retrieval.rs`, `tests/graph.rs` and `tests/retention.rs`.
  - `get`, `list`, `recall` and `graph` stand in for `query` until change 2 (DEV-12).
- [x] 2.5 Commit atomic writes and their events, without event payload content. Test One call records an event and its effects and Failure rolls back derived work in `tests/records.rs`, `tests/events.rs` and `tests/protocol.rs`.

## 3. Migration handoff

- [x] 3.1 With change 2, preserve current JSONL and authority boundaries. Test Export round-trips through import, Export to standard output or a file, Export holds vocabularies, entities and relations, Restore does not reassign an identity and A synced document remains authoritative in `tests/sync.rs`.
  - The memory type is exported as `memory_type` (DEV-10).
- [x] 3.2 Write a generic external-agent formalization guide and report example linked from README and the memi skill. Demonstrate Promote a note without rewriting history and Generic agent migration instructions in `tests/docs.rs` and `tests/records.rs` using two unrelated disposable stores. Require approval before applying a proposed mapping, not for each ordinary future write.
  - The guide targets change 2's commands and lists stand-ins for this build; the scenarios run through the stand-ins (DEV-14).
- [x] 3.3 Update records, package, export and recovery docs. Rehearse One backup for the full chain and Upgrade failure is recoverable with `tests/server.rs` and the repository Rust checks before releasing with change 2. Record deviations; never test against a real store.
