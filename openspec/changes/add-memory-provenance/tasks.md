## 1. Upgrade safely

- [x] 1.1 Add fresh schema and ordered migration, fixtures and backup/failure checks. Exercise Upgrade a populated store once, One transaction from schema 1 and A failed upgrade is recoverable in `tests/server.rs`; check schema parity for Fresh and migrated stores agree in `src/store/migrate.rs`, with end-to-end coverage in 3.3 (DEV-1).
- [x] 1.2 Document isolated rehearsal, backup verification and stopped-server recovery; check A failed upgrade is recoverable in `tests/server.rs` and examples in `tests/docs.rs`. No tests on an operator's home.

## 2. Capture and preserve evidence

- [x] 2.1 Extend the shared record model, CLI and MCP schemas and text. Cover An agent records a user's statement, Invalid provenance writes nothing, A correction does not invent an author and A move is not a correction in `tests/records.rs` and `tests/mcp.rs`.
- [x] 2.2 Implement attachment writes, snapshots, exact lookup and cleanup. Test Bookmark without another object type, Edits retain historical evidence, Invalid attachment rejects a whole batch of attachments, Shared and relative references, Ignored fields are reported and A second agent offers new evidence in `tests/records.rs`, `tests/retention.rs` and `tests/mcp.rs`.
- [x] 2.3 Implement description management and events. Test Discover what a scope contains, Scope description is not a scope creator and Activity identifies the change without copying evidence in `tests/records.rs`, `tests/mcp.rs` and `tests/events.rs`.

## 3. Detect stale conclusions and verify transfer

- [x] 3.1 Capture source versions atomically. Exercise Superseding one premise changes the conclusion's support, Evidence revisions propagate through insights and Unavailable and legacy evidence in `tests/retrieval.rs` and `tests/retention.rs`.
- [x] 3.2 Implement passive review filtering, warnings and briefing exclusions. Cover A stale summary does not lead a briefing, Text-only clients can investigate and Review is actionable without modifying evidence in `tests/retrieval.rs`, `tests/records.rs` and `tests/mcp.rs`.
- [x] 3.3 Update only the current JSONL contract and docs. Until this milestone, keep the single existing transfer format on the intermediate branch; then switch to format 3 / schema 3 only (DEV-2). Test Export round-trips through import, Export to standard output or a file and Export holds vocabularies, entities and relations in `tests/sync.rs`. Verify Fresh and migrated stores agree end to end on fresh, schema 1 and schema 2 fixtures in `tests/server.rs` (DEV-1), and run repository Rust checks before releasing separately.
